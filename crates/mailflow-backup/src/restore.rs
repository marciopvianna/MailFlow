//! Leitura do backup: pontos de restauração, conferência e restauração.
//!
//! A restauração monta um perfil novo numa pasta à parte e só o entrega
//! pronto; o perfil em uso nunca é tocado.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use mailflow_storage::backup::{PackRow, RestoredState, finish_restored_database};
use mailflow_storage::profile;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::Progress;
use crate::destination::Destination;
use crate::error::{BackupError, Res, dest_err, local_err};
use crate::key::BackupKey;
use crate::manifest::{FORMAT, Manifest, Marker};
use crate::pack::{Hashing, Source, copy_out, explain, read_pack, unseal};
use crate::run::MARKER;

const MAX_MANIFEST: u64 = 512 * 1024 * 1024;
const MANIFEST_EXT: &str = ".json.zst.age";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Preview {
    pub snapshot: String,
    pub created_at: i64,
    pub messages: u64,
    /// Espaço que a restauração ocupa.
    pub bytes: u64,
    pub problems: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct VerifyReport {
    pub messages: u64,
    pub packs: u64,
    /// Mensagens que não puderam ser lidas da cópia.
    pub damaged_messages: u64,
    #[serde(skip)]
    pub damaged_packs: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RestoreReport {
    pub messages: u64,
    /// Mensagens da lista que a cópia não conseguiu devolver.
    pub missing: u64,
}

fn small(dest: &dyn Destination, name: &str, max: u64) -> Res<Vec<u8>> {
    let mut v = Vec::new();
    let f = dest.open(name).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            BackupError::NotFound
        } else {
            dest_err(e)
        }
    })?;
    f.take(max + 1).read_to_end(&mut v).map_err(dest_err)?;
    if v.len() as u64 > max {
        return Err(BackupError::Damaged);
    }
    Ok(v)
}

fn marker(bytes: &[u8]) -> Res<Marker> {
    let m: Marker = serde_json::from_slice(bytes).map_err(|_| BackupError::Damaged)?;
    if m.format > FORMAT {
        return Err(BackupError::Newer);
    }
    uuid::Uuid::parse_str(&m.backup_id).map_err(|_| BackupError::Damaged)?;
    Ok(m)
}

/// Identificação do backup que está neste destino.
pub fn read_marker(dest: &dyn Destination) -> Res<Marker> {
    marker(&small(dest, MARKER, 64 * 1024)?)
}

/// Backups dentro de uma pasta escolhida pelo usuário, ou a própria pasta.
/// Devolve (pasta do backup, identificação), do mais novo ao mais antigo.
pub fn find_backups(folder: &Path) -> Res<Vec<(std::path::PathBuf, Marker)>> {
    let read = |p: &Path| -> Option<Res<Marker>> {
        let f = File::open(p.join(MARKER)).ok()?;
        let mut v = Vec::new();
        f.take(64 * 1024).read_to_end(&mut v).ok()?;
        Some(marker(&v))
    };
    let mut dirs = vec![folder.to_path_buf()];
    // O usuário pode escolher a pasta que contém "MailFlow-backup", ela mesma
    // ou a do identificador.
    for d in [folder.to_path_buf(), folder.join(crate::FOLDER)] {
        if let Ok(rd) = fs::read_dir(d) {
            dirs.extend(rd.filter_map(Result::ok).map(|e| e.path()).take(1000));
        }
    }
    let mut found = Vec::new();
    let mut err = None;
    for d in dirs {
        match read(&d) {
            Some(Ok(m)) => found.push((d, m)),
            Some(Err(e)) => err = Some(e),
            None => {}
        }
    }
    if found.is_empty() {
        return Err(err.unwrap_or(BackupError::NotFound));
    }
    found.sort_by_key(|(_, m)| std::cmp::Reverse(m.created_at));
    Ok(found)
}

/// Pontos de restauração publicados, do mais novo ao mais antigo.
pub fn snapshots(dest: &dyn Destination) -> Res<Vec<Snapshot>> {
    let mut v: Vec<String> = dest
        .list("snapshots")
        .map_err(dest_err)?
        .into_iter()
        .filter_map(|(n, _)| n.strip_suffix(MANIFEST_EXT).map(str::to_string))
        .collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    Ok(v.into_iter().map(|name| Snapshot { name }).collect())
}

/// Lê e autentica um manifesto.
pub fn load_manifest(
    dest: &dyn Destination,
    key: &BackupKey,
    backup_id: &str,
    snapshot: &str,
) -> Res<Manifest> {
    let sealed = small(
        dest,
        &format!("snapshots/{snapshot}{MANIFEST_EXT}"),
        MAX_MANIFEST,
    )?;
    // Antes do HMAC, para distinguir "chave errada" de "arquivo alterado".
    key.decrypt(sealed.as_slice())?;
    let mac = small(dest, &format!("snapshots/{snapshot}.mac"), 256).map_err(|e| match e {
        BackupError::NotFound => BackupError::Damaged,
        e => e,
    })?;
    let mac = String::from_utf8(mac).map_err(|_| BackupError::Damaged)?;
    if !key.check(snapshot, &sealed, &mac) {
        return Err(BackupError::Damaged);
    }
    let plain = unseal(key, sealed.as_slice(), MAX_MANIFEST)?;
    let m: Manifest =
        serde_json::from_reader(io::BufReader::new(plain)).map_err(|_| BackupError::Damaged)?;
    m.validate(backup_id)?;
    Ok(m)
}

pub fn preview(
    dest: &dyn Destination,
    key: &BackupKey,
    backup_id: &str,
    snapshot: &str,
) -> Res<Preview> {
    let m = load_manifest(dest, key, backup_id, snapshot)?;
    Ok(Preview {
        snapshot: snapshot.to_string(),
        created_at: m.created_at,
        messages: m.objects.len() as u64,
        bytes: m.message_bytes() + m.database.size,
        problems: m.problems,
    })
}

/// Abre e confere tudo o que um ponto de restauração usa.
pub fn verify(
    dest: &dyn Destination,
    key: &BackupKey,
    backup_id: &str,
    snapshot: &str,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Res<VerifyReport> {
    let m = load_manifest(dest, key, backup_id, snapshot)?;
    let total = m.packs.iter().map(|p| p.size).sum();
    let mut rep = VerifyReport {
        messages: m.objects.len() as u64,
        packs: m.packs.len() as u64,
        ..Default::default()
    };
    read_database(dest, key, &m, &mut io::sink())?;
    let source = Source { dest, key, cancel };
    let mut done = 0;
    for (p, objs) in m.packs.iter().zip(m.by_pack()) {
        progress(Progress { done, total });
        let expected: HashMap<&str, u64> = objs.iter().map(|(s, (n, _))| (*s, *n)).collect();
        let mut good = Vec::new();
        let r = read_pack(
            &source,
            &p.name,
            p.raw_size,
            &expected,
            &mut good,
            &mut |_, _| Ok(()),
        );
        let r = r.map_err(|e| source.explain(e));
        // Só cópia ilegível conta como dano; queda da rede interrompe tudo.
        if let Err(e) = &r
            && !matches!(e, BackupError::Damaged | BackupError::WrongKey)
        {
            return r.map(|()| rep);
        }
        let good: HashSet<&str> = good.iter().map(String::as_str).collect();
        let bad: usize = objs
            .iter()
            .filter(|(s, _)| !good.contains(*s))
            .map(|(_, (_, paths))| paths.len())
            .sum();
        if r.is_err() || bad > 0 {
            rep.damaged_messages += bad as u64;
            rep.damaged_packs.push(p.name.clone());
        }
        done += p.size;
    }
    progress(Progress { done, total });
    Ok(rep)
}

/// Resultado de uma leitura parcial.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extracted {
    /// Conteúdos lidos inteiros, com o hash conferido.
    pub good: HashSet<String>,
    pub damaged_packs: Vec<String>,
}

/// Lê do ponto de restauração só os conteúdos pedidos. `each` recebe cada
/// mensagem já conferida. Um pacote danificado não impede os outros.
#[allow(clippy::too_many_arguments)]
pub fn extract(
    dest: &dyn Destination,
    key: &BackupKey,
    backup_id: &str,
    snapshot: &str,
    want: &HashSet<String>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
    each: &mut dyn FnMut(&str, &[u8]) -> Res<()>,
) -> Res<Extracted> {
    let m = load_manifest(dest, key, backup_id, snapshot)?;
    let packs: Vec<_> = m
        .packs
        .iter()
        .zip(m.by_pack())
        .map(|(p, mut objs)| {
            objs.retain(|sha, _| want.contains(*sha));
            (p, objs)
        })
        .filter(|(_, objs)| !objs.is_empty())
        .collect();
    let total = packs.iter().map(|(p, _)| p.size).sum();
    let source = Source { dest, key, cancel };
    let mut out = Extracted::default();
    let mut done = 0;
    for (p, objs) in packs {
        progress(Progress { done, total });
        let expected: HashMap<&str, u64> = objs.iter().map(|(s, (n, _))| (*s, *n)).collect();
        let mut good = Vec::new();
        let r = read_pack(
            &source,
            &p.name,
            p.raw_size,
            &expected,
            &mut good,
            &mut |sha, src| {
                let mut raw = Vec::new();
                src.read_to_end(&mut raw)
                    .map_err(|_| BackupError::Damaged)?;
                if crate::hex(&Sha256::digest(&raw)) != sha {
                    return Err(BackupError::Damaged);
                }
                each(sha, &raw)
            },
        );
        match r.map_err(|e| source.explain(e)) {
            Ok(()) if good.len() == expected.len() => {}
            Ok(()) | Err(BackupError::Damaged | BackupError::WrongKey) => {
                out.damaged_packs.push(p.name.clone());
            }
            Err(e) => return Err(e),
        }
        out.good.extend(good);
        done += p.size;
    }
    progress(Progress { done, total });
    Ok(out)
}

/// Copia o banco de um ponto de restauração para `to`, que não pode existir.
pub fn extract_database(
    dest: &dyn Destination,
    key: &BackupKey,
    backup_id: &str,
    snapshot: &str,
    to: &Path,
) -> Res<()> {
    let m = load_manifest(dest, key, backup_id, snapshot)?;
    let mut f = File::create_new(to).map_err(local_err)?;
    read_database(dest, key, &m, &mut f)?;
    f.sync_all().map_err(local_err)
}

fn read_database(
    dest: &dyn Destination,
    key: &BackupKey,
    m: &Manifest,
    out: &mut dyn io::Write,
) -> Res<()> {
    copy_database_out(dest, key, m, out).map_err(|e| explain(dest, e))
}

fn copy_database_out(
    dest: &dyn Destination,
    key: &BackupKey,
    m: &Manifest,
    out: &mut dyn io::Write,
) -> Res<()> {
    let file = dest.open(&m.database.name).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            BackupError::Damaged
        } else {
            dest_err(e)
        }
    })?;
    let mut src = Hashing::new(unseal(key, file, m.database.size + 1)?);
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = src.read(&mut buf).map_err(|_| BackupError::Damaged)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(local_err)?;
    }
    if src.finish().1 != m.database.sha256 {
        return Err(BackupError::Damaged);
    }
    Ok(())
}

/// Restaura um ponto num perfil novo em `target`, que não pode existir.
///
/// Um pacote danificado não impede o resto: as mensagens perdidas são
/// contadas em `missing`. Banco ou manifesto danificado interrompe tudo.
pub fn restore(
    dest: &dyn Destination,
    key: &BackupKey,
    backup_id: &str,
    snapshot: &str,
    target: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Res<RestoreReport> {
    let m = load_manifest(dest, key, backup_id, snapshot)?;
    if target.exists() {
        return Err(BackupError::Local);
    }
    let parent = target.parent().ok_or(BackupError::Local)?;
    fs::create_dir_all(parent).map_err(local_err)?;
    let need = m.message_bytes() + m.database.size;
    // Folga para o índice de busca, refeito na primeira abertura.
    let margin = need / 20 + 200 * 1024 * 1024;
    if profile::free_space(parent).is_some_and(|f| f < need + margin) {
        return Err(BackupError::NoSpace);
    }
    let staging = parent.join(format!(
        ".mailflow-restauracao-{}",
        uuid::Uuid::new_v4().simple()
    ));
    fs::create_dir(&staging).map_err(local_err)?;
    let r = fill(dest, key, &m, snapshot, &staging, cancel, progress).and_then(|rep| {
        fs::rename(&staging, target).map_err(local_err)?;
        Ok(rep)
    });
    if r.is_err() {
        // Pasta criada aqui, com nome único: nada do usuário está nela.
        let _ = fs::remove_dir_all(&staging);
    }
    r
}

fn fill(
    dest: &dyn Destination,
    key: &BackupKey,
    m: &Manifest,
    snapshot: &str,
    root: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Res<RestoreReport> {
    for d in ["database", "accounts", "config"] {
        fs::create_dir(root.join(d)).map_err(local_err)?;
    }
    let db = root.join("database").join("mailflow.sqlite3");
    {
        let mut f = File::create_new(&db).map_err(local_err)?;
        read_database(dest, key, m, &mut f)?;
        f.sync_all().map_err(local_err)?;
    }

    let abs = |rel: &str| rel.split('/').fold(root.to_path_buf(), |p, s| p.join(s));
    let total = m.message_bytes();
    let mut done = 0;
    let source = Source { dest, key, cancel };
    let mut restored: HashSet<String> = HashSet::with_capacity(m.objects.len());
    for (p, objs) in m.packs.iter().zip(m.by_pack()) {
        if cancel.load(Ordering::Relaxed) {
            return Err(BackupError::Cancelled);
        }
        let expected: HashMap<&str, u64> = objs.iter().map(|(s, (n, _))| (*s, *n)).collect();
        let mut good = Vec::new();
        let mut written: Option<String> = None;
        let r = read_pack(
            &source,
            &p.name,
            p.raw_size,
            &expected,
            &mut good,
            &mut |sha, src| {
                let Some((size, paths)) = objs.get(sha) else {
                    return Ok(());
                };
                let first = abs(paths[0]);
                if first.exists() {
                    return Ok(());
                }
                if let Some(d) = first.parent() {
                    fs::create_dir_all(d).map_err(local_err)?;
                }
                written = Some(sha.to_string());
                copy_out(src, &first)?;
                done += size * paths.len() as u64;
                progress(Progress { done, total });
                Ok(())
            },
        );
        match r.map_err(|e| source.explain(e)) {
            Ok(()) | Err(BackupError::Damaged | BackupError::WrongKey) => {}
            Err(e) => return Err(e),
        }
        let good: HashSet<String> = good.into_iter().collect();
        // O último gravado pode ter ficado pela metade ou com hash errado.
        if let Some(sha) = written.filter(|s| !good.contains(s))
            && let Some((_, paths)) = objs.get(sha.as_str())
        {
            fs::remove_file(abs(paths[0])).map_err(local_err)?;
        }
        for sha in &good {
            let Some((_, paths)) = objs.get(sha.as_str()) else {
                continue;
            };
            for extra in &paths[1..] {
                let to = abs(extra);
                if let Some(d) = to.parent() {
                    fs::create_dir_all(d).map_err(local_err)?;
                }
                fs::copy(abs(paths[0]), &to).map_err(local_err)?;
            }
            restored.extend(paths.iter().map(|p| p.to_string()));
        }
    }

    let packs: Vec<PackRow> = m
        .packs
        .iter()
        .map(|p| PackRow {
            name: p.name.clone(),
            size: p.size,
            raw_size: p.raw_size,
        })
        .collect();
    let objects: HashMap<String, String> = m
        .objects
        .iter()
        .map(|o| (o.sha256.clone(), m.packs[o.pack as usize].name.clone()))
        .collect();
    finish_restored_database(
        &db,
        &RestoredState {
            target_id: &m.backup_id,
            snapshot,
            created_at: m.created_at,
            packs: &packs,
            objects: &objects,
            restored_paths: &restored,
        },
    )?;
    Ok(RestoreReport {
        messages: restored.len() as u64,
        missing: m.objects.len() as u64 - restored.len() as u64 + u64::from(m.problems),
    })
}
