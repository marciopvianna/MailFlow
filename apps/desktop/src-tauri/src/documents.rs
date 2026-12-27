//! Pastas que o Android só entrega como `content://` (ADR 0030).
//!
//! Aqui fica o que não depende do Android, para ser testado em qualquer
//! sistema; quem fala com ele é `android::Saf`.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use mailflow_backup::{self as bk, BackupError, Destination, Marker};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doc {
    /// Endereço do documento, que só o provedor entende.
    pub uri: String,
    pub name: String,
    pub size: u64,
    pub folder: bool,
}

/// O que um provedor de documentos sabe fazer. Ele pode dar ao arquivo um nome
/// diferente do pedido ("nota (1).pdf"): vale o que volta em [`Doc`].
pub trait Documents: Send + Sync {
    fn children(&self, folder: &str) -> io::Result<Vec<Doc>>;
    fn create(&self, folder: &str, name: &str, is_folder: bool) -> io::Result<Doc>;
    fn open(&self, uri: &str, write: bool) -> io::Result<File>;
    fn rename(&self, uri: &str, name: &str) -> io::Result<Doc>;
    fn delete(&self, uri: &str) -> io::Result<()>;
    fn free_space(&self, folder: &str) -> Option<u64>;
}

type Dir = HashMap<String, Doc>;

/// Pasta de um provedor usada como destino de backup.
#[derive(Clone)]
pub struct DocFolder {
    docs: Arc<dyn Documents>,
    root: String,
    /// Subpastas já lidas. Cada busca por nome custaria uma listagem.
    seen: Arc<Mutex<HashMap<String, (String, Dir)>>>,
}

fn by_name(docs: Vec<Doc>) -> Dir {
    docs.into_iter().map(|d| (d.name.clone(), d)).collect()
}

fn missing() -> io::Error {
    io::ErrorKind::NotFound.into()
}

/// Separa "packs/x.age" em pasta e arquivo. Só nomes gerados pelo MailFlow.
fn split(name: &str) -> io::Result<(&str, &str)> {
    let ok = |p: &str| {
        !p.is_empty()
            && !p.starts_with('.')
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    };
    let (dir, file) = name.split_once('/').unwrap_or(("", name));
    if (dir.is_empty() && name.contains('/')) || !(dir.is_empty() || ok(dir)) || !ok(file) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok((dir, file))
}

impl DocFolder {
    pub fn new(docs: Arc<dyn Documents>, root: String) -> Self {
        DocFolder {
            docs,
            root,
            seen: Arc::default(),
        }
    }

    pub fn uri(&self) -> &str {
        &self.root
    }

    /// Subpasta com exatamente este nome, criada se faltar.
    pub fn sub(&self, name: &str) -> io::Result<DocFolder> {
        let found = self
            .docs
            .children(&self.root)?
            .into_iter()
            .find(|d| d.folder && d.name == name);
        let d = match found {
            Some(d) => d,
            None => self.make_folder(name)?,
        };
        Ok(DocFolder::new(self.docs.clone(), d.uri))
    }

    fn make_folder(&self, name: &str) -> io::Result<Doc> {
        let d = self.docs.create(&self.root, name, true)?;
        if d.name != name {
            let _ = self.docs.delete(&d.uri);
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        Ok(d)
    }

    fn seen(&self) -> MutexGuard<'_, HashMap<String, (String, Dir)>> {
        self.seen.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Endereço e conteúdo de uma subpasta ("" = a raiz). `None` = não existe.
    fn load(&self, dir: &str) -> io::Result<Option<(String, Dir)>> {
        let uri = if dir.is_empty() {
            self.root.clone()
        } else {
            match self
                .docs
                .children(&self.root)?
                .into_iter()
                .find(|d| d.folder && d.name == dir)
            {
                Some(d) => d.uri,
                None => return Ok(None),
            }
        };
        let got = (uri.clone(), by_name(self.docs.children(&uri)?));
        self.seen().insert(dir.to_string(), got.clone());
        Ok(Some(got))
    }

    fn find(&self, dir: &str, file: &str) -> io::Result<Option<Doc>> {
        if let Some((_, d)) = self.seen().get(dir)
            && let Some(doc) = d.get(file)
        {
            return Ok(Some(doc.clone()));
        }
        Ok(self.load(dir)?.and_then(|(_, mut d)| d.remove(file)))
    }

    fn forget(&self, dir: &str) {
        self.seen().remove(dir);
    }
}

/// Grava até o disco. Um provedor que entrega um cano, e não um arquivo, não
/// aceita `fsync`; quem publica relê o que gravou.
fn settle(f: &File) -> io::Result<()> {
    match f.sync_all() {
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
            ) =>
        {
            Ok(())
        }
        r => r,
    }
}

impl Destination for DocFolder {
    fn put(&self, name: &str, from: &Path) -> io::Result<()> {
        let (dir, file) = split(name)?;
        let folder = match self.load(dir)? {
            Some((uri, _)) => uri,
            None => self.make_folder(dir)?.uri,
        };
        let part = format!(".{}.parcial", uuid::Uuid::new_v4().simple());
        let tmp = self.docs.create(&folder, &part, false)?;
        let publish = || -> io::Result<Option<String>> {
            let mut out = self.docs.open(&tmp.uri, true)?;
            io::copy(&mut File::open(from)?, &mut out)?;
            settle(&out)?;
            drop(out);
            // O Android não troca um arquivo por outro ao renomear.
            if let Some(old) = self.find(dir, file)? {
                self.docs.delete(&old.uri)?;
            }
            let done = self.docs.rename(&tmp.uri, file)?;
            Ok((done.name != file).then_some(done.uri))
        };
        let r = publish();
        self.forget(dir);
        match r {
            Ok(None) => Ok(()),
            Ok(Some(other)) => {
                let _ = self.docs.delete(&other);
                Err(io::ErrorKind::AlreadyExists.into())
            }
            Err(e) => {
                let _ = self.docs.delete(&tmp.uri);
                Err(e)
            }
        }
    }

    fn open(&self, name: &str) -> io::Result<Box<dyn Read>> {
        let (dir, file) = split(name)?;
        let d = self.find(dir, file)?.ok_or_else(missing)?;
        Ok(Box::new(self.docs.open(&d.uri, false)?))
    }

    fn list(&self, dir: &str) -> io::Result<Vec<(String, u64)>> {
        split(dir)?;
        Ok(self
            .load(dir)?
            .map(|(_, d)| d)
            .unwrap_or_default()
            .into_values()
            .filter(|d| !d.folder && !d.name.starts_with('.'))
            .map(|d| (d.name, d.size))
            .collect())
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        let (dir, file) = split(name)?;
        self.forget(dir);
        let Some(d) = self.find(dir, file)? else {
            return Ok(());
        };
        let r = self.docs.delete(&d.uri);
        self.forget(dir);
        match r {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            r => r,
        }
    }

    fn free_space(&self) -> Option<u64> {
        self.docs.free_space(&self.root)
    }
}

/// Como `mailflow_backup::find_backups`: a pasta escolhida pode ser a que
/// contém "MailFlow-backup", ela mesma ou a do identificador.
pub fn find_backups(
    docs: &Arc<dyn Documents>,
    folder: &str,
) -> Result<Vec<(String, Marker)>, BackupError> {
    let kids = |uri: &str| -> io::Result<Vec<Doc>> {
        let all = docs.children(uri)?;
        Ok(all.into_iter().filter(|d| d.folder).take(1000).collect())
    };
    let top = kids(folder).map_err(bk::dest_err)?;
    let mut places = vec![folder.to_string()];
    for d in top {
        if d.name == bk::FOLDER {
            places.extend(
                kids(&d.uri)
                    .map_err(bk::dest_err)?
                    .into_iter()
                    .map(|d| d.uri),
            );
        }
        places.push(d.uri);
    }
    let (mut found, mut err) = (Vec::new(), None);
    for uri in places {
        match bk::read_marker(&DocFolder::new(docs.clone(), uri.clone())) {
            Ok(m) => found.push((uri, m)),
            Err(BackupError::NotFound | BackupError::Destination) => {}
            Err(e) => err = Some(e),
        }
    }
    if found.is_empty() {
        return Err(err.unwrap_or(BackupError::NotFound));
    }
    found.sort_by_key(|(_, m)| std::cmp::Reverse(m.created_at));
    Ok(found)
}

/// Provedor e identificador do documento, decodificado: `primary:Documents/x`.
fn parts(uri: &str) -> Option<(&str, String)> {
    let (authority, path) = uri.strip_prefix("content://")?.split_once('/')?;
    let raw = path.rsplit('/').next()?.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let hex = (raw[i] == b'%')
            .then(|| raw.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(raw[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    Some((authority, String::from_utf8(out).ok()?))
}

const VOLUMES: &str = "com.android.externalstorage.documents";

/// Falso só para um cartão ou pendrive. De outro provedor não dá para saber,
/// e a dúvida não pode liberar a remoção no servidor (ADR 0022).
pub fn on_this_phone(uri: &str) -> bool {
    !parts(uri).is_some_and(|(a, id)| {
        a == VOLUMES
            && id.split_once(':').is_some_and(|(volume, _)| {
                !volume.is_empty() && !matches!(volume, "primary" | "home")
            })
    })
}

/// O arquivo está na pasta que contém o backup `target`?
pub fn beside(file: &str, target: &str) -> bool {
    let (Some((a, file)), Some((b, target))) = (parts(file), parts(target)) else {
        return false;
    };
    let folder = target.rsplit_once('/').map_or(target.as_str(), |(f, _)| f);
    a == b
        && file
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Limites iguais aos da busca em `mailflow_engine::import`.
const MAX_DEPTH: usize = 16;
const MAX_FILES: usize = 500_000;

#[derive(Debug)]
struct Wanted {
    doc: Doc,
    /// Pasta de destino, relativa à cópia.
    dir: PathBuf,
    /// `.eml` e Maildir entram sem olhar o conteúdo; o resto, só se for MBOX.
    sure: bool,
}

/// O nome vem do provedor: não pode sair da pasta da cópia.
fn plain(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c == '/' || c == '\0' { '_' } else { c })
        .collect();
    if matches!(s.as_str(), "" | "." | "..") {
        "_".into()
    } else {
        s
    }
}

fn walk(
    docs: &dyn Documents,
    uri: &str,
    dir: &Path,
    depth: usize,
    cancel: &AtomicBool,
    out: &mut Vec<Wanted>,
) -> io::Result<()> {
    let kids = docs.children(uri)?;
    let maildir = dir.ends_with("cur") || dir.ends_with("new");
    for d in kids {
        if cancel.load(Ordering::Relaxed) || out.len() >= MAX_FILES {
            return Ok(());
        }
        if d.folder {
            if depth < MAX_DEPTH {
                let sub = dir.join(plain(&d.name));
                // Uma pasta que não abre não impede as outras.
                let _ = walk(docs, &d.uri, &sub, depth + 1, cancel, out);
            }
        } else {
            out.push(Wanted {
                sure: maildir || is_eml(&d.name),
                doc: d,
                dir: dir.to_path_buf(),
            });
        }
    }
    Ok(())
}

fn is_eml(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("eml"))
}

/// Copia para `into` o que pode ser e-mail: a importação lê os arquivos mais
/// de uma vez e em pedaços, o que `content://` não garante. Devolve as raízes
/// da busca, ou `None` se foi cancelado. `room` = espaço livre em `into`.
pub fn bring_in(
    docs: &dyn Documents,
    picked: Vec<Doc>,
    into: &Path,
    room: Option<u64>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> io::Result<Option<Vec<PathBuf>>> {
    let mut wanted = Vec::new();
    let mut roots = Vec::new();
    for (i, d) in picked.into_iter().enumerate() {
        // Uma pasta para cada: dois arquivos escolhidos podem ter o mesmo nome.
        let own = into.join(i.to_string());
        let root = own.join(plain(&d.name));
        if d.folder {
            walk(docs, &d.uri, &root, 0, cancel, &mut wanted)?;
        } else {
            wanted.push(Wanted {
                sure: is_eml(&d.name),
                doc: d,
                dir: own,
            });
        }
        roots.push(root);
    }
    let total: u64 = wanted.iter().map(|w| w.doc.size).sum();
    // A cópia e, depois, as mensagens importadas.
    let sure: u64 = wanted.iter().filter(|w| w.sure).map(|w| w.doc.size).sum();
    if room.is_some_and(|r| r < sure.saturating_mul(2)) {
        return Err(io::ErrorKind::StorageFull.into());
    }
    let mut done = 0;
    let mut left = room;
    for w in wanted {
        let expected = w.doc.size;
        let copied = copy_one(docs, &w, left, cancel, &mut |n| progress(done + n, total))?;
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        left = left.map(|l| l.saturating_sub(copied.saturating_mul(2)));
        done += expected;
        progress(done, total);
    }
    Ok(Some(roots))
}

/// Bytes copiados; 0 se não é e-mail.
fn copy_one(
    docs: &dyn Documents,
    w: &Wanted,
    room: Option<u64>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> io::Result<u64> {
    let mut src = docs.open(&w.doc.uri, false)?;
    let mut head = Vec::new();
    (&mut src).take(5).read_to_end(&mut head)?;
    if head.is_empty() || !(w.sure || head.starts_with(b"From")) {
        return Ok(0);
    }
    if room.is_some_and(|r| r < w.doc.size.saturating_mul(2)) {
        return Err(io::ErrorKind::StorageFull.into());
    }
    fs::create_dir_all(&w.dir)?;
    let name = plain(&w.doc.name);
    let mut to = w.dir.join(&name);
    let mut n = 2;
    while to.exists() {
        to = w.dir.join(format!("{n}-{name}"));
        n += 1;
    }
    let mut out = File::create_new(&to)?;
    out.write_all(&head)?;
    let mut copied = head.len() as u64;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(copied);
        }
        let n = src.read(&mut buf)?;
        if n == 0 {
            return Ok(copied);
        }
        out.write_all(&buf[..n])?;
        copied += n as u64;
        progress(copied);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Provedor sobre uma pasta de verdade, com as manias do Android: nome
    /// ocupado vira "nome (1)" e renomear nunca substitui.
    struct Fake;

    fn doc(p: PathBuf) -> io::Result<Doc> {
        let m = fs::metadata(&p)?;
        Ok(Doc {
            name: p.file_name().unwrap().to_string_lossy().into_owned(),
            uri: p.to_string_lossy().into_owned(),
            size: if m.is_dir() { 0 } else { m.len() },
            folder: m.is_dir(),
        })
    }

    fn unique(dir: &Path, name: &str) -> PathBuf {
        let first = dir.join(name);
        if !first.exists() {
            return first;
        }
        (1..)
            .map(|i| dir.join(format!("{name} ({i})")))
            .find(|p| !p.exists())
            .unwrap()
    }

    impl Documents for Fake {
        fn children(&self, folder: &str) -> io::Result<Vec<Doc>> {
            fs::read_dir(folder)?.map(|e| doc(e?.path())).collect()
        }
        fn create(&self, folder: &str, name: &str, is_folder: bool) -> io::Result<Doc> {
            let p = unique(Path::new(folder), name);
            if is_folder {
                fs::create_dir(&p)?;
            } else {
                File::create_new(&p)?;
            }
            doc(p)
        }
        fn open(&self, uri: &str, write: bool) -> io::Result<File> {
            File::options().read(!write).write(write).open(uri)
        }
        fn rename(&self, uri: &str, name: &str) -> io::Result<Doc> {
            let to = unique(Path::new(uri).parent().unwrap(), name);
            fs::rename(uri, &to)?;
            doc(to)
        }
        fn delete(&self, uri: &str) -> io::Result<()> {
            if Path::new(uri).is_dir() {
                fs::remove_dir_all(uri)
            } else {
                fs::remove_file(uri)
            }
        }
        fn free_space(&self, _: &str) -> Option<u64> {
            None
        }
    }

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("mailflow-docs-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn folder(p: &Path) -> DocFolder {
        DocFolder::new(Arc::new(Fake), p.to_string_lossy().into_owned())
    }

    fn text(d: &DocFolder, name: &str) -> String {
        let mut s = String::new();
        Destination::open(d, name)
            .unwrap()
            .read_to_string(&mut s)
            .unwrap();
        s
    }

    #[test]
    fn publishes_whole_files_and_leaves_nothing_behind() {
        let base = tmp();
        let (from, root) = (base.join("origem"), base.join("destino"));
        fs::create_dir(&root).unwrap();
        let d = folder(&root);
        assert!(d.list("packs").unwrap().is_empty());
        fs::write(&from, "um").unwrap();
        d.put("packs/a.age", &from).unwrap();
        assert_eq!(text(&d, "packs/a.age"), "um");
        // De novo, com outro conteúdo: substitui, sem virar "a.age (1)".
        fs::write(&from, "dois").unwrap();
        d.put("packs/a.age", &from).unwrap();
        assert_eq!(text(&d, "packs/a.age"), "dois");
        assert_eq!(d.list("packs").unwrap(), [("a.age".to_string(), 4)]);
        assert_eq!(fs::read_dir(root.join("packs")).unwrap().count(), 1);
        // Falha no meio não deixa pedaço.
        assert!(d.put("packs/b.age", &base.join("nao-existe")).is_err());
        assert_eq!(fs::read_dir(root.join("packs")).unwrap().count(), 1);
        d.remove("packs/a.age").unwrap();
        d.remove("packs/a.age").unwrap();
        let gone = Destination::open(&d, "packs/a.age").err().unwrap();
        assert_eq!(gone.kind(), io::ErrorKind::NotFound);
        for bad in ["", "..", "a/../b", "/a", "a/b/c", ".x", "a/.b", "a\\b"] {
            assert!(d.put(bad, &from).is_err(), "{bad}");
        }
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_backup_is_found_from_any_of_its_folders() {
        const ID: &str = "5f0c4a52-9d3e-4a57-9b1f-0d6a3c2b1e00";
        let base = tmp();
        let docs: Arc<dyn Documents> = Arc::new(Fake);
        let at = folder(&base).sub(bk::FOLDER).unwrap().sub(ID).unwrap();
        // A segunda vez encontra a mesma pasta.
        assert_eq!(
            folder(&base)
                .sub(bk::FOLDER)
                .unwrap()
                .sub(ID)
                .unwrap()
                .uri(),
            at.uri()
        );
        bk::create(&at, &tmp(), ID, 7).unwrap();
        for from in [
            base.clone(),
            base.join(bk::FOLDER),
            base.join(bk::FOLDER).join(ID),
        ] {
            let got = find_backups(&docs, &from.to_string_lossy()).unwrap();
            assert_eq!(got.len(), 1);
            assert_eq!(got[0].1.backup_id, ID);
        }
        assert!(matches!(
            find_backups(&docs, &tmp().to_string_lossy()),
            Err(BackupError::NotFound)
        ));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn only_a_card_counts_as_another_disk() {
        let at = |id: &str| format!("content://{VOLUMES}/tree/x/document/{id}");
        assert!(on_this_phone(&at("primary%3ADocuments")));
        assert!(on_this_phone(&at("home%3Abackup")));
        assert!(!on_this_phone(&at("1A2B-3C4D%3Abackup")));
        assert!(on_this_phone(
            "content://outro.app/tree/x/document/1A2B%3Ay"
        ));
        assert!(on_this_phone("lixo"));
    }

    #[test]
    fn the_key_is_not_kept_next_to_the_backup() {
        let target = format!(
            "content://{VOLUMES}/tree/primary%3ADocs/document/primary%3ADocs%2FMailFlow-backup%2Fid"
        );
        let file = |id: &str| format!("content://{VOLUMES}/document/{id}");
        assert!(beside(
            &file("primary%3ADocs%2FMailFlow-backup%2Fchave.txt"),
            &target
        ));
        assert!(beside(
            &file("primary%3ADocs%2FMailFlow-backup%2Fid%2Fchave.txt"),
            &target
        ));
        assert!(!beside(&file("primary%3ADocs%2Fchave.txt"), &target));
        assert!(!beside(
            &file("primary%3ADocs%2FMailFlow-backup2%2Fchave.txt"),
            &target
        ));
    }

    #[test]
    fn brings_only_what_may_be_mail() {
        let base = tmp();
        let src = base.join("Correio");
        fs::create_dir_all(src.join("Caixa/cur")).unwrap();
        fs::write(src.join("a.eml"), "Subject: a\r\n\r\noi").unwrap();
        fs::write(
            src.join("Sent"),
            "From x@example.org Thu Jan  1 00:00:00 2026\nSubject: b\n\noi\n",
        )
        .unwrap();
        fs::write(src.join("foto.jpg"), "JFIF").unwrap();
        fs::write(src.join("vazio"), "").unwrap();
        fs::write(
            src.join("Caixa/cur/1:2,S".replace(':', "_")),
            "Subject: c\n\noi",
        )
        .unwrap();
        let picked = vec![doc(src.clone()).unwrap(), doc(src.join("a.eml")).unwrap()];
        let into = base.join("copia");
        let go = |room, cancel| {
            bring_in(
                &Fake,
                picked.clone(),
                &into,
                room,
                &AtomicBool::new(cancel),
                &mut |_, _| {},
            )
        };
        assert_eq!(
            go(Some(10), false).unwrap_err().kind(),
            io::ErrorKind::StorageFull
        );
        let roots = go(None, false).unwrap().unwrap();
        assert_eq!(roots, [into.join("0/Correio"), into.join("1/a.eml")]);
        assert!(roots[0].join("Caixa/cur/1_2,S").is_file());
        assert!(!roots[0].join("foto.jpg").exists() && !roots[0].join("vazio").exists());
        assert_eq!(
            fs::read(roots[0].join("Sent")).unwrap(),
            fs::read(src.join("Sent")).unwrap()
        );
        let found = mailflow_engine::import::scan(&roots, &AtomicBool::new(false), &mut |_, _| {});
        let names: Vec<String> = found.unwrap().into_iter().map(|g| g.name).collect();
        assert_eq!(names, ["Arquivos .eml", "Caixa", "Correio", "Sent"]);
        fs::remove_dir_all(&into).unwrap();
        assert!(go(None, true).unwrap().is_none());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_hostile_name_stays_in_the_copy() {
        for (raw, want) in [
            ("..", "_"),
            ("a/../b", "a_.._b"),
            ("", "_"),
            ("x.eml", "x.eml"),
        ] {
            assert_eq!(plain(raw), want);
        }
    }
}
