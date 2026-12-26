//! Sincronização entre dispositivos (ADR 0026, docs/SYNC_PROTOCOL.md).
//!
//! Cada dispositivo só acrescenta arquivos próprios num lugar comum (pasta de
//! rede, pasta espelhada por outro programa ou Google Drive) e lê os dos
//! outros. Tudo é criptografado com a chave da sincronização. Não é backup:
//! uma pasta apagada aqui some nos outros.
//!
//! ```text
//! <destino>/<sync-id>/
//!   sync.json                               marcador em claro
//!   key-check.age                           confere a chave ao entrar
//!   events/<dispositivo>_<de>_<até>.age     lotes de eventos, imutáveis
//!   packs/<sha256>.tar.zst.age              mensagens de POP3 e importadas
//! ```

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use mailflow_backup::container::{PackWriter, Sealed, Sent, Source, pack_name, read_pack, unseal};
use mailflow_backup::{BackupError, BackupKey, Destination, dest_err, local_err};
use mailflow_core::CoreError;
use mailflow_engine::{Engine, EngineError};
use mailflow_storage::sync::{EVENT_SCHEMA, Event, Unpublished, Wanted};
use mailflow_storage::{Store, eml};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Pasta criada dentro da que o usuário escolhe.
pub const FOLDER: &str = "MailFlow-sync";
pub const FORMAT: u32 = 1;

const MARKER: &str = "sync.json";
const KEY_CHECK: &str = "key-check.age";
const EVENTS: &str = "events";
/// Tetos de um lote.
const BATCH_EVENTS: u32 = 1000;
const BATCH_BYTES: usize = 8 * 1024 * 1024;
const MAX_BATCH: u64 = 256 * 1024 * 1024;
const PACK_BYTES: u64 = 32 * 1024 * 1024;
/// Lotes próprios antes de trocar todos por um.
const CONSOLIDATE: usize = 64;

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error(transparent)]
    Place(#[from] BackupError),
    #[error(transparent)]
    Engine(#[from] EngineError),
    #[error("este dispositivo foi retirado da sincronização")]
    Revoked,
}

impl From<CoreError> for SyncError {
    fn from(e: CoreError) -> Self {
        SyncError::Engine(e.into())
    }
}

impl SyncError {
    pub fn code(&self) -> &'static str {
        match self {
            SyncError::Place(e) => e.code(),
            SyncError::Engine(e) => e.code(),
            SyncError::Revoked => "revoked",
        }
    }
}

type Res<T> = Result<T, SyncError>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marker {
    pub format: u32,
    pub sync_id: String,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize)]
struct Batch {
    format: u32,
    sync_id: String,
    device: String,
    from: i64,
    to: i64,
    events: Vec<Event>,
}

/// Nome de um lote, já decomposto.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Name {
    file: String,
    device: String,
    from: i64,
    to: i64,
}

fn batch_name(device: &str, from: i64, to: i64) -> String {
    format!("{device}_{from:012}_{to:012}.age")
}

impl Name {
    fn parse(file: &str) -> Option<Name> {
        let mut p = file.strip_suffix(".age")?.split('_');
        let (device, from, to) = (p.next()?, p.next()?, p.next()?);
        let n = Name {
            device: uuid::Uuid::parse_str(device).ok()?.hyphenated().to_string(),
            from: from.parse().ok()?,
            to: to.parse().ok()?,
            file: file.to_string(),
        };
        // Só o nome que o próprio MailFlow daria.
        (n.from >= 1 && n.to >= n.from && batch_name(&n.device, n.from, n.to) == file).then_some(n)
    }
}

pub struct Job<'a> {
    pub engine: &'a Engine,
    pub store: &'a Mutex<Store>,
    /// Raiz do perfil.
    pub root: &'a Path,
    /// Pasta temporária local, só da sincronização.
    pub work: &'a Path,
    pub now: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    /// Pastas, marcas ou rascunhos mudaram aqui.
    pub changed: bool,
    /// Eventos daqui publicados agora.
    pub sent: u32,
    /// Mensagens recebidas e publicadas agora.
    pub messages_in: u32,
    pub messages_out: u32,
    /// Mensagens que esperam a conta delas ser conectada aqui.
    pub waiting: u32,
    /// Lotes ou pacotes que ainda não puderam ser lidos.
    pub unread: u32,
    /// Contas com mensagens novas, a organizar em conversas.
    pub accounts: BTreeSet<String>,
}

fn lock(m: &Mutex<Store>) -> Res<MutexGuard<'_, Store>> {
    m.lock().map_err(|_| EngineError::Poisoned.into())
}

fn stop(c: &AtomicBool) -> Res<()> {
    if c.load(Ordering::Relaxed) {
        Err(BackupError::Cancelled.into())
    } else {
        Ok(())
    }
}

fn fresh_dir(dir: &Path) -> Res<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(local_err(e).into()),
        _ => {}
    }
    fs::create_dir_all(dir).map_err(|e| local_err(e).into())
}

fn put_sealed(
    dest: &dyn Destination,
    work: &Path,
    key: &BackupKey,
    name: &str,
    bytes: &[u8],
) -> Res<()> {
    let mut out = Sealed::create(work.join("lote.tmp"), key)?;
    out.write_all(bytes).map_err(local_err)?;
    let (tmp, _, _) = out.close()?;
    dest.put(name, &tmp).map_err(dest_err)?;
    let _ = fs::remove_file(tmp);
    Ok(())
}

/// Lê um arquivo criptografado inteiro. Queda do destino não é dano.
fn read_sealed(dest: &dyn Destination, key: &BackupKey, name: &str, max: u64) -> Res<Vec<u8>> {
    let file = dest.open(name).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            BackupError::NotFound
        } else {
            dest_err(e)
        }
    })?;
    let failed = |e: BackupError| match (&e, dest.take_read_failure()) {
        (BackupError::Damaged, Some(f)) => dest_err(f),
        _ => e,
    };
    let mut out = Vec::new();
    unseal(key, file, max)
        .and_then(|mut r| {
            r.read_to_end(&mut out)
                .map_err(|_| BackupError::Damaged)
                .map(|_| ())
        })
        .map_err(failed)?;
    Ok(out)
}

/// Prepara um lugar novo.
pub fn create(dest: &dyn Destination, work: &Path, key: &BackupKey, id: &str, now: i64) -> Res<()> {
    fresh_dir(work)?;
    put_sealed(dest, work, key, KEY_CHECK, id.as_bytes())?;
    let m = Marker {
        format: FORMAT,
        sync_id: id.to_string(),
        created_at: now,
    };
    let tmp = work.join("marcador.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(&m).unwrap_or_default()).map_err(local_err)?;
    // Por último: sem ele o lugar não existe para ninguém.
    dest.put(MARKER, &tmp).map_err(dest_err)?;
    let _ = fs::remove_dir_all(work);
    Ok(())
}

pub fn read_marker(dest: &dyn Destination) -> Res<Marker> {
    let mut text = String::new();
    dest.open(MARKER)
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                BackupError::NotFound
            } else {
                dest_err(e)
            }
        })?
        .take(4096)
        .read_to_string(&mut text)
        .map_err(dest_err)?;
    let m: Marker = serde_json::from_str(&text).map_err(|_| BackupError::Damaged)?;
    if m.format > FORMAT {
        return Err(BackupError::Newer.into());
    }
    if uuid::Uuid::parse_str(&m.sync_id).is_err() {
        return Err(BackupError::Damaged.into());
    }
    Ok(m)
}

/// A chave é a desta sincronização?
pub fn check_key(dest: &dyn Destination, key: &BackupKey, id: &str) -> Res<()> {
    let text = read_sealed(dest, key, KEY_CHECK, 1024)?;
    if text == id.as_bytes() {
        Ok(())
    } else {
        Err(BackupError::Damaged.into())
    }
}

/// Sincronizações dentro da pasta escolhida, da mais nova à mais antiga.
pub fn find(dir: &Path) -> Vec<(PathBuf, Marker)> {
    let children = |d: &Path| -> Vec<PathBuf> {
        fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .take(1000)
            .collect()
    };
    let mut places = vec![dir.to_path_buf()];
    places.extend(children(dir));
    places.extend(children(&dir.join(FOLDER)));
    let mut out: Vec<(PathBuf, Marker)> = places
        .into_iter()
        .filter_map(|p| {
            let m = read_marker(&mailflow_backup::LocalFolder::new(p.clone())).ok()?;
            Some((p, m))
        })
        .collect();
    out.sort_by_key(|(_, m)| std::cmp::Reverse(m.created_at));
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// Uma rodada: ler os outros, trazer mensagens, publicar o que é daqui.
/// Interromper em qualquer ponto não perde nem repete nada.
pub fn run(
    job: &Job<'_>,
    dest: &dyn Destination,
    key: &BackupKey,
    cancel: &AtomicBool,
) -> Res<Report> {
    let state = lock(job.store)?
        .sync_state()?
        .ok_or(EngineError::Core(CoreError::NotFound))?;
    // Lugar vazio ou trocado (disco desligado): nunca recomeçar em silêncio.
    if read_marker(dest)?.sync_id != state.sync_id {
        return Err(BackupError::NotFound.into());
    }
    fresh_dir(job.work)?;
    let r = Round {
        job,
        dest,
        key,
        cancel,
        sync_id: state.sync_id,
    }
    .run();
    let _ = fs::remove_dir_all(job.work);
    r
}

struct Round<'a> {
    job: &'a Job<'a>,
    dest: &'a dyn Destination,
    key: &'a BackupKey,
    cancel: &'a AtomicBool,
    sync_id: String,
}

impl Round<'_> {
    fn db(&self) -> Res<MutexGuard<'_, Store>> {
        lock(self.job.store)
    }

    fn names(&self) -> Res<Vec<Name>> {
        let mut v: Vec<Name> = self
            .dest
            .list(EVENTS)
            .map_err(dest_err)?
            .iter()
            .filter_map(|(n, _)| Name::parse(n))
            .collect();
        v.sort_by(|a, b| (&a.device, a.from, a.to).cmp(&(&b.device, b.from, b.to)));
        Ok(v)
    }

    fn state(&self) -> Res<mailflow_storage::sync::SyncState> {
        self.db()?
            .sync_state()?
            .ok_or(EngineError::Core(CoreError::NotFound).into())
    }

    fn run(&self) -> Res<Report> {
        let mut rep = Report::default();
        let names = self.names()?;
        let me = self.state()?;
        let published = names
            .iter()
            .filter(|n| n.device == me.device_id)
            .map(|n| n.to)
            .max()
            .unwrap_or(0);
        // Este banco voltou no tempo, ou há outra cópia dele em uso.
        if me.renew || published > me.seq {
            self.db()?.sync_renew_identity()?;
        }
        let me = self.state()?.device_id;

        let first_error = self.read_others(&names, &me, &mut rep)?;
        if self
            .db()?
            .sync_devices()?
            .iter()
            .any(|d| d.this && d.revoked)
        {
            return Err(SyncError::Revoked);
        }

        self.fetch_messages(&mut rep)?;
        rep.changed |= self.db()?.sync_reconcile(rep.unread == 0)?;
        self.publish_events(&mut rep)?;
        let state = self.state()?;
        if state.joined && state.content {
            self.publish_messages(&mut rep)?;
            self.publish_events(&mut rep)?;
        }
        if state.joined {
            self.consolidate(&me)?;
        }
        match first_error {
            Some(e) => Err(e),
            None => Ok(rep),
        }
    }

    /// Lê o que falta de cada dispositivo, na ordem. Um lote ilegível segura
    /// só o dispositivo dele; o erro volta no fim da rodada.
    fn read_others(&self, names: &[Name], me: &str, rep: &mut Report) -> Res<Option<SyncError>> {
        let cursors = self.db()?.sync_cursors()?;
        let devices: BTreeSet<&str> = names
            .iter()
            .map(|n| n.device.as_str())
            .filter(|d| *d != me)
            .collect();
        let mut first_error = None;
        for device in devices {
            let mut at = cursors.get(device).copied().unwrap_or(0);
            let mine: Vec<&Name> = names.iter().filter(|n| n.device == device).collect();
            let end = mine.iter().map(|n| n.to).max().unwrap_or(0);
            while at < end {
                stop(self.cancel)?;
                // O maior lote que continua de onde parou. Buraco: espera.
                let Some(next) = mine
                    .iter()
                    .filter(|n| n.from <= at + 1 && n.to > at)
                    .max_by_key(|n| n.to)
                else {
                    rep.unread += 1;
                    break;
                };
                match self.read_batch(next) {
                    Ok(events) => {
                        rep.changed |=
                            self.db()?
                                .sync_merge(device, &events, next.to, self.job.now)?;
                        at = next.to;
                    }
                    // Trocado por um lote maior enquanto lia: fica para a próxima.
                    Err(SyncError::Place(BackupError::NotFound)) => {
                        rep.unread += 1;
                        break;
                    }
                    Err(SyncError::Place(e @ (BackupError::Damaged | BackupError::Newer))) => {
                        rep.unread += 1;
                        first_error.get_or_insert(e.into());
                        break;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(first_error)
    }

    fn read_batch(&self, n: &Name) -> Res<Vec<Event>> {
        let raw = read_sealed(
            self.dest,
            self.key,
            &format!("{EVENTS}/{}", n.file),
            MAX_BATCH,
        )
        .map_err(|e| match e {
            // A chave foi conferida ao entrar: o que não abre está estragado.
            SyncError::Place(BackupError::WrongKey) => BackupError::Damaged.into(),
            e => e,
        })?;
        let version = serde_json::from_slice::<serde_json::Value>(&raw)
            .ok()
            .and_then(|v| v["format"].as_u64())
            .ok_or(BackupError::Damaged)?;
        if version > u64::from(FORMAT) {
            return Err(BackupError::Newer.into());
        }
        let b: Batch = serde_json::from_slice(&raw).map_err(|_| BackupError::Damaged)?;
        // Um lote não passa por outro, nem de outra sincronização.
        let same = b.sync_id == self.sync_id
            && b.device == n.device
            && b.from == n.from
            && b.to == n.to
            && b.events
                .windows(2)
                .all(|w| w[0].device_sequence < w[1].device_sequence)
            && b.events
                .iter()
                .all(|e| e.device_id == n.device && (n.from..=n.to).contains(&e.device_sequence));
        if !same {
            return Err(BackupError::Damaged.into());
        }
        if b.events.iter().any(|e| e.schema_version > EVENT_SCHEMA) {
            return Err(BackupError::Newer.into());
        }
        Ok(b.events)
    }

    fn fetch_messages(&self, rep: &mut Report) -> Res<()> {
        let (wanted, waiting) = self.db()?.sync_wanted()?;
        rep.waiting = waiting;
        let mut packs: HashMap<&str, Vec<&Wanted>> = HashMap::new();
        for w in &wanted {
            stop(self.cancel)?;
            if self.job.engine.have_synced(w)? {
                rep.accounts.insert(w.account_id.clone());
            } else {
                packs.entry(w.meta.pack.as_str()).or_default().push(w);
            }
        }
        for (pack, items) in packs {
            stop(self.cancel)?;
            if pack.len() != 64 || !pack.bytes().all(|b| b.is_ascii_hexdigit()) {
                rep.unread += 1;
                continue;
            }
            let expected: HashMap<&str, u64> = items
                .iter()
                .map(|w| (w.sha256.as_str(), w.meta.size))
                .collect();
            let source = Source {
                dest: self.dest,
                key: self.key,
                cancel: self.cancel,
            };
            let mut failed = None;
            let r = read_pack(
                &source,
                pack,
                items[0].meta.raw,
                &expected,
                &mut Vec::new(),
                &mut |sha, src| {
                    let mut raw = Vec::new();
                    src.read_to_end(&mut raw)
                        .map_err(|_| BackupError::Damaged)?;
                    let got: String = Sha256::digest(&raw)
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect();
                    if got != sha {
                        return Err(BackupError::Damaged);
                    }
                    for w in items.iter().filter(|w| w.sha256 == sha) {
                        if let Err(e) = self.job.engine.receive_synced(w, &raw) {
                            failed = Some(e);
                            return Err(BackupError::Local);
                        }
                        rep.messages_in += 1;
                        rep.accounts.insert(w.account_id.clone());
                    }
                    Ok(())
                },
            );
            if let Some(e) = failed {
                return Err(e.into());
            }
            match r {
                Ok(()) => {}
                // Pacote que ainda não apareceu ou estragado: tenta depois.
                Err(BackupError::Damaged | BackupError::WrongKey) => {
                    match self.dest.take_read_failure() {
                        Some(f) => return Err(dest_err(f).into()),
                        None => rep.unread += 1,
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    fn publish_events(&self, rep: &mut Report) -> Res<()> {
        loop {
            stop(self.cancel)?;
            let mut events = self.db()?.sync_outbox(BATCH_EVENTS)?;
            let mut bytes = 0;
            let fit = events
                .iter()
                .take_while(|e| {
                    bytes += e.payload.to_string().len() + 512;
                    bytes <= BATCH_BYTES
                })
                .count()
                .max(1);
            events.truncate(fit);
            let (Some(first), Some(last)) = (events.first(), events.last()) else {
                return Ok(());
            };
            let (device, from, to) = (
                first.device_id.clone(),
                first.device_sequence,
                last.device_sequence,
            );
            rep.sent += events.len() as u32;
            self.put_batch(&device, from, to, events)?;
            self.db()?.sync_outbox_sent(to)?;
        }
    }

    fn put_batch(&self, device: &str, from: i64, to: i64, events: Vec<Event>) -> Res<()> {
        let b = Batch {
            format: FORMAT,
            sync_id: self.sync_id.clone(),
            device: device.to_string(),
            from,
            to,
            events,
        };
        let bytes = serde_json::to_vec(&b).map_err(|_| BackupError::Local)?;
        let name = format!("{EVENTS}/{}", batch_name(device, from, to));
        put_sealed(self.dest, self.job.work, self.key, &name, &bytes)
    }

    /// Troca muitos lotes próprios por um com o que ainda vale. O novo entra
    /// inteiro antes de os antigos saírem.
    fn consolidate(&self, me: &str) -> Res<()> {
        let mine: Vec<Name> = self
            .names()?
            .into_iter()
            .filter(|n| n.device == me)
            .collect();
        if mine.len() < CONSOLIDATE {
            return Ok(());
        }
        let (to, events) = {
            let db = self.db()?;
            if !db.sync_outbox(1)?.is_empty() {
                return Ok(());
            }
            let seq = db.sync_state()?.map_or(0, |s| s.seq);
            (seq, db.sync_own_state()?)
        };
        if mine.iter().any(|n| n.to > to) {
            return Ok(());
        }
        self.put_batch(me, 1, to, events)?;
        let keep = batch_name(me, 1, to);
        for n in mine.iter().filter(|n| n.file != keep) {
            stop(self.cancel)?;
            self.dest
                .remove(&format!("{EVENTS}/{}", n.file))
                .map_err(dest_err)?;
        }
        Ok(())
    }

    /// Mensagens que os outros não têm de onde baixar. O pacote é conferido
    /// no destino antes de ser anunciado.
    fn publish_messages(&self, rep: &mut Report) -> Res<()> {
        let items = self.db()?.sync_unpublished(u32::MAX)?;
        let mut pack: Option<PackWriter> = None;
        let mut inside: Vec<Unpublished> = Vec::new();
        for i in items {
            stop(self.cancel)?;
            let Ok(r) = self.db()?.eml_ref(&i.eml_id) else {
                continue;
            };
            let path = r
                .rel_path
                .split('/')
                .fold(self.job.root.to_path_buf(), |p, s| p.join(s));
            if !eml::hash_file(&path).is_ok_and(|(h, n)| h == i.sha256 && n == i.size) {
                continue;
            }
            if pack
                .as_ref()
                .is_some_and(|p| p.bytes > 0 && p.bytes + i.size > PACK_BYTES)
                && let Some(p) = pack.take()
            {
                self.publish_pack(p, std::mem::take(&mut inside), rep)?;
            }
            if pack.is_none() {
                pack = Some(PackWriter::create(
                    self.job.work.join("pacote.tmp"),
                    self.key,
                )?);
            }
            // O mesmo conteúdo em duas contas entra uma vez no pacote.
            if let Some(p) = pack.as_mut()
                && !inside.iter().any(|x| x.sha256 == i.sha256)
            {
                p.add(&i.sha256, i.size, File::open(&path).map_err(local_err)?)?;
            }
            inside.push(i);
        }
        if let Some(p) = pack {
            self.publish_pack(p, inside, rep)?;
        }
        Ok(())
    }

    fn publish_pack(&self, pack: PackWriter, items: Vec<Unpublished>, rep: &mut Report) -> Res<()> {
        let (tmp, row, objects) = pack.close()?;
        let file = pack_name(&row.name);
        self.dest.put(&file, &tmp).map_err(dest_err)?;
        let expected: HashMap<&str, u64> =
            items.iter().map(|i| (i.sha256.as_str(), i.size)).collect();
        let sent = Sent {
            dest: self.dest,
            name: &file,
            local: &tmp,
        };
        let source = Source {
            dest: if self.dest.confirms_content() {
                &sent
            } else {
                self.dest
            },
            key: self.key,
            cancel: self.cancel,
        };
        let mut good = Vec::new();
        read_pack(
            &source,
            &row.name,
            row.raw_size,
            &expected,
            &mut good,
            &mut |_, _| Ok(()),
        )?;
        let good: HashSet<String> = good.into_iter().collect();
        if !objects.iter().all(|o| good.contains(o)) {
            return Err(BackupError::Damaged.into());
        }
        let _ = fs::remove_file(&tmp);
        self.db()?.sync_published(&items, &row.name, row.raw_size)?;
        rep.messages_out += items.len() as u32;
        // Anuncia já: uma queda no próximo pacote não esconde este.
        self.publish_events(rep)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_names_are_exact() {
        let d = "0a1b2c3d-3333-4333-8333-333333333333";
        let n = Name::parse(&batch_name(d, 1, 42)).unwrap();
        assert_eq!((n.from, n.to, n.device.as_str()), (1, 42, d));
        for bad in [
            "x.age",
            "0a1b2c3d-3333-4333-8333-333333333333_1_42.age",
            "0a1b2c3d-3333-4333-8333-333333333333_000000000005_000000000004.age",
            "0a1b2c3d-3333-4333-8333-333333333333_000000000000_000000000004.age",
            "0a1b2c3d-3333-4333-8333-333333333333_000000000001_000000000004_x.age",
            "0a1b2c3d-3333-4333-8333-333333333333_000000000001_000000000004.age.parcial",
        ] {
            assert_eq!(Name::parse(bad), None, "{bad}");
        }
    }
}
