//! A pasta de um backup no Drive.
//!
//! As pastas visíveis servem para o usuário se achar; o MailFlow encontra
//! cada arquivo por duas propriedades privadas: o backup e a subpasta.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, Mutex};

use mailflow_backup::{Destination, FOLDER, Fault, Marker, Res, dest_err, read_marker};
use serde::Deserialize;
use serde_json::json as js;
use sha2::{Digest, Sha256};
use ureq::SendBody;

use crate::api::{Session, Verdict, json, judge};

/// Múltiplo de 256 KiB, como a API exige. Lido do disco aos poucos.
const CHUNK: u64 = 8 * 1024 * 1024;
const P_BACKUP: &str = "mailflow_backup";
const P_DIR: &str = "mailflow_dir";
/// Valor de `mailflow_dir` do que fica na raiz do backup.
const ROOT: &str = "raiz";
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const FIELDS: &str = "id,name,size,sha256Checksum,createdTime";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Remote {
    id: String,
    #[serde(default)]
    name: String,
    /// A API manda números grandes como texto.
    #[serde(default)]
    size: Option<String>,
    #[serde(default)]
    sha256_checksum: Option<String>,
    #[serde(default)]
    created_time: String,
    #[serde(default)]
    app_properties: HashMap<String, String>,
}

impl Remote {
    fn bytes(&self) -> u64 {
        self.size
            .as_deref()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listing {
    #[serde(default)]
    files: Vec<Remote>,
    next_page_token: Option<String>,
}

fn search(s: &Session, q: &str, extra: &str) -> io::Result<Vec<Remote>> {
    let url = format!("{}/drive/v3/files", s.urls.api);
    let fields = format!("nextPageToken,files({FIELDS}{extra})");
    let mut out = Vec::new();
    let mut page: Option<String> = None;
    loop {
        let r = s.call(&mut |agent, bearer| {
            let mut req = agent
                .get(&url)
                .query("q", q)
                .query("pageSize", "1000")
                .query("fields", &fields);
            if let Some(p) = &page {
                req = req.query("pageToken", p);
            }
            req.header("Authorization", bearer).call()
        })?;
        if !r.status().is_success() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let l: Listing = json(r)?;
        out.extend(l.files);
        match l.next_page_token {
            Some(p) if !p.is_empty() => page = Some(p),
            _ => break,
        }
    }
    // Do mais novo ao mais antigo: com nome repetido, vale o primeiro.
    out.sort_by(|a, b| b.created_time.cmp(&a.created_time));
    Ok(out)
}

fn has(key: &str, value: &str) -> String {
    format!("appProperties has {{ key='{key}' and value='{value}' }}")
}

struct Inner {
    s: Session,
    backup_id: String,
    /// Começo do nome da pasta visível.
    label: &'static str,
    /// Arquivos já vistos, por subpasta e nome.
    seen: Mutex<HashMap<String, HashMap<String, Vec<Remote>>>>,
    /// Identificadores das pastas visíveis.
    folders: Mutex<HashMap<String, String>>,
    failure: Mutex<Option<io::Error>>,
}

pub struct DriveFolder(Arc<Inner>);

/// Pastas do MailFlow nesta conta: backups e sincronizações.
pub fn find_ids(s: &Session) -> Res<Vec<String>> {
    let q = format!(
        "trashed = false and mimeType = '{FOLDER_MIME}' and {}",
        has(P_DIR, ROOT)
    );
    let mut ids: Vec<String> = search(s, &q, ",appProperties")
        .map_err(dest_err)?
        .into_iter()
        .filter_map(|f| f.app_properties.get(P_BACKUP).cloned())
        .filter(|id| uuid::Uuid::parse_str(id).is_ok())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

/// Backups do MailFlow nesta conta, do mais novo ao mais antigo.
pub fn find_backups(make: &dyn Fn() -> Session) -> Res<Vec<Marker>> {
    let ids = find_ids(&make())?;
    let mut found = Vec::new();
    let mut failed = None;
    for id in ids {
        match DriveFolder::new(make(), &id).and_then(|d| read_marker(&d)) {
            Ok(m) if m.backup_id == id => found.push(m),
            // Pasta de um backup que nem começou.
            Ok(_) | Err(mailflow_backup::BackupError::NotFound) => {}
            Err(e) => failed = Some(e),
        }
    }
    if found.is_empty() {
        return Err(failed.unwrap_or(mailflow_backup::BackupError::NotFound));
    }
    found.sort_by_key(|m| std::cmp::Reverse(m.created_at));
    Ok(found)
}

/// `packs/nome` → (`packs`, `nome`); `nome` → (raiz, `nome`).
fn split(name: &str) -> io::Result<(&str, &str)> {
    let (dir, base) = name.split_once('/').unwrap_or((ROOT, name));
    let ok = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    };
    if ok(dir) && ok(base) {
        Ok((dir, base))
    } else {
        Err(io::ErrorKind::InvalidInput.into())
    }
}

fn hash(r: &mut dyn Read) -> io::Result<(String, u64)> {
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut n = 0u64;
    loop {
        let k = r.read(&mut buf)?;
        if k == 0 {
            break;
        }
        h.update(&buf[..k]);
        n += k as u64;
    }
    let hex = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok((hex, n))
}

impl DriveFolder {
    pub fn new(s: Session, backup_id: &str) -> Res<Self> {
        Self::named(s, backup_id, FOLDER)
    }

    /// Outra finalidade, com nome próprio na pasta visível.
    pub fn named(s: Session, backup_id: &str, label: &'static str) -> Res<Self> {
        if uuid::Uuid::parse_str(backup_id).is_err() {
            return Err(mailflow_backup::BackupError::Damaged);
        }
        Ok(DriveFolder(Arc::new(Inner {
            s,
            backup_id: backup_id.to_string(),
            label,
            seen: Mutex::default(),
            folders: Mutex::default(),
            failure: Mutex::default(),
        })))
    }
}

impl Inner {
    fn files_url(&self, id: &str) -> String {
        format!("{}/drive/v3/files/{id}", self.s.urls.api)
    }

    fn refresh(&self, dir: &str) -> io::Result<()> {
        let q = format!(
            "trashed = false and mimeType != '{FOLDER_MIME}' and {} and {}",
            has(P_BACKUP, &self.backup_id),
            has(P_DIR, dir)
        );
        let mut by_name: HashMap<String, Vec<Remote>> = HashMap::new();
        for f in search(&self.s, &q, "")? {
            by_name.entry(f.name.clone()).or_default().push(f);
        }
        self.seen
            .lock()
            .map_err(|_| io::ErrorKind::Other)?
            .insert(dir.to_string(), by_name);
        Ok(())
    }

    fn known(&self, dir: &str, base: &str) -> io::Result<Vec<Remote>> {
        let g = self.seen.lock().map_err(|_| io::ErrorKind::Other)?;
        Ok(g.get(dir)
            .and_then(|m| m.get(base))
            .cloned()
            .unwrap_or_default())
    }

    fn find(&self, name: &str) -> io::Result<Remote> {
        let (dir, base) = split(name)?;
        // A busca do Drive pode demorar a mostrar um arquivo recém-criado. O
        // marcador da raiz é o único lido logo depois de outro processo gravar.
        for attempt in 0..if dir == ROOT { 3 } else { 1 } {
            if let Some(f) = self.known(dir, base)?.into_iter().next() {
                return Ok(f);
            }
            if attempt > 0 {
                self.s.check()?;
                std::thread::sleep(self.s.wait * 2);
            }
            self.refresh(dir)?;
        }
        self.known(dir, base)?
            .into_iter()
            .next()
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    /// Pasta visível, criada se faltar. Uma repetida não atrapalha: os
    /// arquivos são achados pelas propriedades, não pela pasta.
    fn folder(&self, dir: &str) -> io::Result<String> {
        if let Some(id) = self
            .folders
            .lock()
            .map_err(|_| io::ErrorKind::Other)?
            .get(dir)
        {
            return Ok(id.clone());
        }
        let q = format!(
            "trashed = false and mimeType = '{FOLDER_MIME}' and {} and {}",
            has(P_BACKUP, &self.backup_id),
            has(P_DIR, dir)
        );
        let id = match search(&self.s, &q, "")?.into_iter().next() {
            Some(f) => f.id,
            None => {
                let (name, parent) = if dir == ROOT {
                    (format!("{}-{}", self.label, &self.backup_id[..8]), None)
                } else {
                    (dir.to_string(), Some(self.folder(ROOT)?))
                };
                let mut meta = js!({
                    "name": name,
                    "mimeType": FOLDER_MIME,
                    "appProperties": { P_BACKUP: self.backup_id, P_DIR: dir },
                });
                if let Some(p) = parent {
                    meta["parents"] = js!([p]);
                }
                let body = meta.to_string();
                let url = format!("{}/drive/v3/files", self.s.urls.api);
                let r = self.s.call(&mut |agent, bearer| {
                    agent
                        .post(&url)
                        .query("fields", FIELDS)
                        .header("Authorization", bearer)
                        .header("Content-Type", "application/json; charset=UTF-8")
                        .send(&body)
                })?;
                json::<Remote>(r)?.id
            }
        };
        self.folders
            .lock()
            .map_err(|_| io::ErrorKind::Other)?
            .insert(dir.to_string(), id.clone());
        Ok(id)
    }

    fn delete(&self, id: &str) -> io::Result<()> {
        let url = self.files_url(id);
        // 404 = já não estava lá.
        self.s
            .call(&mut |agent, bearer| agent.delete(&url).header("Authorization", bearer).call())
            .map(|_| ())
    }

    /// Endereço de uma sessão de envio.
    fn start_upload(&self, meta: &str, size: u64) -> io::Result<String> {
        let url = format!("{}/upload/drive/v3/files", self.s.urls.api);
        let r = self.s.call(&mut |agent, bearer| {
            agent
                .post(&url)
                .query("uploadType", "resumable")
                .query("fields", FIELDS)
                .header("Authorization", bearer)
                .header("Content-Type", "application/json; charset=UTF-8")
                .header("X-Upload-Content-Type", "application/octet-stream")
                .header("X-Upload-Content-Length", size.to_string())
                .send(meta)
        })?;
        let to = r
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        // O endereço já autoriza o envio: só vale na origem do Google.
        if !r.status().is_success() || !to.starts_with(&format!("{}/", self.s.urls.api)) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(to.to_string())
    }

    /// Envia em partes, retomando de onde o Google parou de receber.
    fn upload(&self, meta: &str, from: &Path, size: u64) -> io::Result<Remote> {
        let mut file = File::open(from)?;
        for _session in 0..3 {
            let to = self.start_upload(meta, size)?;
            let mut patience = self.s.patience();
            let mut pos = 0u64;
            // Depois de uma falha, pergunta quanto chegou antes de continuar.
            let mut ask = false;
            loop {
                self.s.check()?;
                let r = if ask {
                    self.s
                        .agent
                        .put(&to)
                        .header("Content-Range", format!("bytes */{size}"))
                        .header("Content-Length", "0")
                        .send_empty()
                } else {
                    let len = CHUNK.min(size - pos);
                    file.seek(SeekFrom::Start(pos))?;
                    let mut part = (&mut file).take(len);
                    self.s
                        .agent
                        .put(&to)
                        .header(
                            "Content-Range",
                            format!("bytes {pos}-{}/{size}", pos + len - 1),
                        )
                        .header("Content-Length", len.to_string())
                        .send(SendBody::from_reader(&mut part))
                };
                let r = match judge(r) {
                    Verdict::Use(r) => r,
                    Verdict::Stop(e) => return Err(e),
                    Verdict::Again(e) => {
                        patience.wait(e)?;
                        ask = true;
                        continue;
                    }
                    // A sessão perdeu a validade.
                    Verdict::Renew => break,
                };
                match r.status().as_u16() {
                    200 | 201 => return json(r),
                    308 => {
                        let got = r
                            .headers()
                            .get("range")
                            .and_then(|v| v.to_str().ok())
                            .and_then(|v| v.strip_prefix("bytes=0-"))
                            .and_then(|v| v.parse::<u64>().ok())
                            .map_or(0, |last| last + 1);
                        if got >= size {
                            // Chegou tudo, mas falta a confirmação final.
                            patience.wait(io::ErrorKind::ResourceBusy.into())?;
                            ask = true;
                            continue;
                        }
                        if got > pos {
                            patience.reset();
                        } else if !ask {
                            patience.wait(io::ErrorKind::ResourceBusy.into())?;
                        }
                        pos = got;
                        ask = false;
                    }
                    _ => break,
                }
            }
        }
        Err(Fault::Offline.into())
    }
}

/// Leitura que continua de onde parou quando a conexão cai.
struct Download {
    d: Arc<Inner>,
    id: String,
    pos: u64,
    size: u64,
    body: Option<Box<dyn Read>>,
    /// Quedas seguidas sem nenhum byte novo.
    failures: u32,
}

impl Download {
    fn connect(&mut self) -> io::Result<()> {
        let url = self.d.files_url(&self.id);
        let pos = self.pos;
        let r = self.d.s.call(&mut |agent, bearer| {
            let mut req = agent.get(&url).query("alt", "media");
            if pos > 0 {
                req = req.header("Range", format!("bytes={pos}-"));
            }
            req.header("Authorization", bearer).call()
        })?;
        match (r.status().as_u16(), pos) {
            (200, 0) | (206, _) => {}
            (404, _) => return Err(io::ErrorKind::NotFound.into()),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
        self.body = Some(Box::new(r.into_body().into_reader()));
        Ok(())
    }

    fn step(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.pos < self.size {
            self.d.s.check()?;
            if self.body.is_none() {
                self.connect()?;
            }
            let left = usize::try_from(self.size - self.pos).unwrap_or(usize::MAX);
            let max = buf.len().min(left);
            match self.body.as_mut().map(|b| b.read(&mut buf[..max])) {
                Some(Ok(n)) if n > 0 => {
                    self.pos += n as u64;
                    self.failures = 0;
                    return Ok(n);
                }
                // Queda, ou fim antes da hora.
                _ => {
                    self.body = None;
                    self.failures += 1;
                    if self.failures > 5 {
                        return Err(Fault::Offline.into());
                    }
                    std::thread::sleep(self.d.s.wait * self.failures);
                }
            }
        }
        Ok(0)
    }
}

impl Read for Download {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.step(buf).inspect_err(|e| {
            let copy = match Fault::of(e) {
                Some(f) => f.into(),
                None => e.kind().into(),
            };
            if let Ok(mut g) = self.d.failure.lock() {
                *g = Some(copy);
            }
        })
    }
}

impl Destination for DriveFolder {
    fn put(&self, name: &str, from: &Path) -> io::Result<()> {
        let (dir, base) = split(name)?;
        let (sha, size) = hash(&mut File::open(from)?)?;
        if size == 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let meta = js!({
            "name": base,
            "parents": [self.0.folder(dir)?],
            "appProperties": { P_BACKUP: self.0.backup_id, P_DIR: dir },
        })
        .to_string();
        let sent = self.0.upload(&meta, from, size)?;
        let got = match &sent.sha256_checksum {
            Some(h) => h.to_ascii_lowercase(),
            // O Google só informa o hash "se disponível": sem ele, relê tudo.
            None => {
                let mut d = Download {
                    d: self.0.clone(),
                    id: sent.id.clone(),
                    pos: 0,
                    size,
                    body: None,
                    failures: 0,
                };
                hash(&mut d)?.0
            }
        };
        if got != sha || sent.size.is_some() && sent.bytes() != size {
            // Identificador que acabou de nascer aqui: só pode ser este envio.
            let _ = self.0.delete(&sent.id);
            return Err(io::ErrorKind::InvalidData.into());
        }
        let old = {
            let mut g = self.0.seen.lock().map_err(|_| io::ErrorKind::Other)?;
            let sent = Remote {
                name: base.to_string(),
                size: Some(size.to_string()),
                ..sent
            };
            g.entry(dir.to_string())
                .or_default()
                .insert(base.to_string(), vec![sent])
        };
        // Substituído só depois que o novo está inteiro e conferido.
        for f in old.unwrap_or_default() {
            self.0.delete(&f.id)?;
        }
        Ok(())
    }

    fn open(&self, name: &str) -> io::Result<Box<dyn Read>> {
        let f = self.0.find(name)?;
        let mut d = Download {
            size: f.bytes(),
            d: self.0.clone(),
            id: f.id,
            pos: 0,
            body: None,
            failures: 0,
        };
        // Quem chama conta com o erro na abertura, como numa pasta.
        d.connect()?;
        Ok(Box::new(d))
    }

    fn list(&self, dir: &str) -> io::Result<Vec<(String, u64)>> {
        split(dir)?;
        self.0.refresh(dir)?;
        let g = self.0.seen.lock().map_err(|_| io::ErrorKind::Other)?;
        Ok(g.get(dir)
            .into_iter()
            .flatten()
            .filter_map(|(n, v)| Some((n.clone(), v.first()?.bytes())))
            .collect())
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        let (dir, base) = split(name)?;
        if self.0.known(dir, base)?.is_empty() {
            self.0.refresh(dir)?;
        }
        for f in self.0.known(dir, base)? {
            self.0.delete(&f.id)?;
        }
        if let Ok(mut g) = self.0.seen.lock()
            && let Some(m) = g.get_mut(dir)
        {
            m.remove(base);
        }
        Ok(())
    }

    fn free_space(&self) -> Option<u64> {
        self.0.s.about().ok()?.1
    }

    fn confirms_content(&self) -> bool {
        true
    }

    fn take_read_failure(&self) -> Option<io::Error> {
        self.0.failure.lock().ok()?.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_ours_only() {
        assert_eq!(split("backup.json").unwrap(), (ROOT, "backup.json"));
        assert_eq!(split("packs/ab.age").unwrap(), ("packs", "ab.age"));
        for bad in ["", "/a", "a/", "a/b/c", "a'b", "packs/.x", "a b"] {
            assert!(split(bad).is_err(), "{bad}");
        }
    }
}
