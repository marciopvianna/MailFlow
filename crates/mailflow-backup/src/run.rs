//! Execução do backup: envia só o que falta, confere lendo de volta e
//! publica o manifesto por último. Interromper em qualquer ponto não estraga
//! nada: pacotes prontos são aproveitados na próxima vez.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use mailflow_core::CoreError;
use mailflow_storage::backup::{ObjectRow, PackRow, copy_database};
use mailflow_storage::{Store, eml};
use serde::Serialize;

use crate::destination::{Destination, Sent};
use crate::error::{BackupError, Res, dest_err, local_err};
use crate::key::BackupKey;
use crate::manifest::{Blob, FORMAT, Manifest, Marker, ObjectEntry, PackEntry};
use crate::pack::{PackWriter, Sealed, Source, explain, pack_name, read_pack, unseal};
use crate::{Progress, stamp};

/// Alvo de cada pacote, em bytes de mensagem. Uma mensagem maior vai sozinha.
const PACK_BYTES: u64 = 32 * 1024 * 1024;
/// Pontos de restauração mantidos: os mais novos e um por mês.
const KEEP_RECENT: usize = 10;
const KEEP_MONTHS: usize = 12;

pub(crate) const MARKER: &str = "backup.json";
/// Nome e texto do leia-me, no idioma em uso ao criar o backup.
fn readme() -> (&'static str, &'static str) {
    mailflow_core::lang::tr(
        ("LEIA-ME.txt", include_str!("leia-me.txt")),
        ("README.txt", include_str!("readme-en.txt")),
        ("LEEME.txt", include_str!("leeme.txt")),
    )
}

pub struct Job<'a> {
    pub store: &'a Mutex<Store>,
    /// Raiz do perfil e banco em uso.
    pub root: &'a Path,
    pub database: &'a Path,
    /// Pasta temporária local, só deste módulo.
    pub work: &'a Path,
    pub target_id: &'a str,
    pub app_version: &'a str,
    pub now: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RunReport {
    /// Mensagens neste ponto de restauração.
    pub messages: u64,
    /// Mensagens enviadas agora.
    pub added: u64,
    /// Bytes gravados no destino agora.
    pub written: u64,
    /// Mensagens sem cópia: arquivo ausente ou alterado fora do app.
    pub problems: u32,
    /// Pacotes que sumiram do destino e foram refeitos.
    pub rebuilt: u32,
    pub snapshot: String,
}

fn lock(m: &Mutex<Store>) -> Res<std::sync::MutexGuard<'_, Store>> {
    m.lock()
        .map_err(|_| CoreError::Storage("banco indisponível".into()).into())
}

fn stop(cancel: &AtomicBool) -> Res<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(BackupError::Cancelled)
    } else {
        Ok(())
    }
}

fn put_bytes(dest: &dyn Destination, work: &Path, name: &str, bytes: &[u8]) -> Res<()> {
    let tmp = work.join("pequeno.tmp");
    fs::write(&tmp, bytes).map_err(local_err)?;
    let r = dest.put(name, &tmp).map_err(dest_err);
    let _ = fs::remove_file(&tmp);
    r
}

fn fresh_dir(dir: &Path) -> Res<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(local_err(e)),
        _ => {}
    }
    fs::create_dir_all(dir).map_err(local_err)
}

/// Prepara um destino novo. Recusa uma pasta que já seja um backup.
pub fn create(dest: &dyn Destination, work: &Path, target_id: &str, now: i64) -> Res<()> {
    fresh_dir(work)?;
    let m = Marker {
        format: FORMAT,
        backup_id: target_id.to_string(),
        created_at: now,
    };
    let (name, text) = readme();
    put_bytes(dest, work, name, text.as_bytes())?;
    let json = serde_json::to_vec_pretty(&m).map_err(|_| BackupError::Local)?;
    put_bytes(dest, work, MARKER, &json)
}

/// Faz um backup. `cancel` é consultado entre mensagens.
pub fn run(
    job: &Job<'_>,
    dest: &dyn Destination,
    key: &BackupKey,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Res<RunReport> {
    // Sem o marcador, o disco externo está desligado ou a pasta foi movida:
    // nunca recomeçar em silêncio num lugar vazio.
    dest.open(MARKER).map_err(dest_err)?;
    fresh_dir(job.work)?;
    let result = run_steps(job, dest, key, cancel, progress);
    let _ = fs::remove_dir_all(job.work);
    result
}

fn run_steps(
    job: &Job<'_>,
    dest: &dyn Destination,
    key: &BackupKey,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Res<RunReport> {
    let mut report = RunReport::default();

    // Pacotes que o destino perdeu voltam para a fila.
    let on_dest: HashMap<String, u64> = dest.list("packs").map_err(dest_err)?.into_iter().collect();
    let lost: Vec<String> = lock(job.store)?
        .backup_packs(job.target_id)?
        .into_iter()
        .filter(|p| on_dest.get(pack_name(&p.name).trim_start_matches("packs/")) != Some(&p.size))
        .map(|p| p.name)
        .collect();
    if !lost.is_empty() {
        report.rebuilt = lost.len() as u32;
        lock(job.store)?.backup_packs_forget(job.target_id, &lost)?;
    }

    // Banco e lista de mensagens saem da mesma cópia: são coerentes entre si.
    let db_tmp = job.work.join("banco.sqlite3");
    let copy = copy_database(job.database, &db_tmp)?;
    stop(cancel)?;

    let known = lock(job.store)?.backup_objects(job.target_id)?;
    let mut seen = HashSet::new();
    let pending: Vec<&ObjectRow> = copy
        .objects
        .iter()
        .filter(|o| !known.contains_key(&o.sha256) && seen.insert(o.sha256.as_str()))
        .collect();
    let total: u64 = pending.iter().map(|o| o.size).sum();
    // Estimativa prudente: sem contar com a compactação.
    if dest.free_space().is_some_and(|f| f < total) {
        return Err(BackupError::NoSpace);
    }
    let mut done = 0;
    progress(Progress { done, total });

    let mut pack: Option<PackWriter> = None;
    for o in pending {
        stop(cancel)?;
        let path = o
            .rel_path
            .split('/')
            .fold(job.root.to_path_buf(), |p, s| p.join(s));
        // Só entra no backup o que confere com o hash de quando chegou.
        let intact = eml::hash_file(&path).is_ok_and(|(h, n)| h == o.sha256 && n == o.size);
        if !intact {
            done += o.size;
            continue;
        }
        if pack
            .as_ref()
            .is_some_and(|p| p.bytes > 0 && p.bytes + o.size > PACK_BYTES)
            && let Some(p) = pack.take()
        {
            publish_pack(job, dest, key, cancel, p, &mut report)?;
        }
        if pack.is_none() {
            pack = Some(PackWriter::create(job.work.join("pacote.tmp"), key)?);
        }
        if let Some(p) = pack.as_mut() {
            p.add(&o.sha256, o.size, File::open(&path).map_err(local_err)?)?;
        }
        done += o.size;
        progress(Progress { done, total });
    }
    if let Some(p) = pack.take() {
        publish_pack(job, dest, key, cancel, p, &mut report)?;
    }
    stop(cancel)?;

    write_snapshot(
        job,
        dest,
        key,
        &copy.objects,
        copy.schema_version,
        &db_tmp,
        &mut report,
    )?;
    prune(job, dest)?;
    Ok(report)
}

/// Publica, lê de volta (ou, se o destino confirma o hash do que guardou, relê
/// o arquivo enviado), abre com a chave e confere cada mensagem.
/// Só então o pacote passa a contar.
fn publish_pack(
    job: &Job<'_>,
    dest: &dyn Destination,
    key: &BackupKey,
    cancel: &AtomicBool,
    pack: PackWriter,
    report: &mut RunReport,
) -> Res<()> {
    let (tmp, row, objects) = pack.close()?;
    let sizes = sizes_in(job, &objects)?;
    dest.put(&pack_name(&row.name), &tmp).map_err(dest_err)?;
    let expected: HashMap<&str, u64> = sizes.iter().map(|(s, n)| (s.as_str(), *n)).collect();
    let file = pack_name(&row.name);
    let sent = Sent {
        dest,
        name: &file,
        local: &tmp,
    };
    let source = Source {
        dest: if dest.confirms_content() { &sent } else { dest },
        key,
        cancel,
    };
    let mut good = Vec::new();
    let mut checked = read_pack(
        &source,
        &row.name,
        row.raw_size,
        &expected,
        &mut good,
        &mut |_, _| Ok(()),
    );
    if checked.is_ok() && good.len() != objects.len() {
        checked = Err(BackupError::Damaged);
    }
    if let Err(e) = checked {
        // Nome novo e ainda sem registro: só pode ser este arquivo.
        let _ = dest.remove(&pack_name(&row.name));
        return Err(source.explain(e));
    }
    let _ = fs::remove_file(&tmp);
    lock(job.store)?.backup_pack_add(job.target_id, &row, &objects)?;
    report.added += objects.len() as u64;
    report.written += row.size;
    Ok(())
}

fn sizes_in(job: &Job<'_>, objects: &[String]) -> Res<Vec<(String, u64)>> {
    let s = lock(job.store)?;
    objects
        .iter()
        .map(|sha| Ok((sha.clone(), s.eml_size_by_hash(sha)?)))
        .collect()
}

fn write_snapshot(
    job: &Job<'_>,
    dest: &dyn Destination,
    key: &BackupKey,
    rows: &[ObjectRow],
    schema_version: i64,
    db: &Path,
    report: &mut RunReport,
) -> Res<()> {
    let id = &uuid::Uuid::new_v4().simple().to_string()[..8];
    let name = format!("{}-{id}", stamp(job.now));

    let (known, packs) = {
        let s = lock(job.store)?;
        (
            s.backup_objects(job.target_id)?,
            s.backup_packs(job.target_id)?,
        )
    };
    let mut index: HashMap<&str, u32> = HashMap::new();
    let mut used: Vec<&PackRow> = Vec::new();
    let by_name: HashMap<&str, &PackRow> = packs.iter().map(|p| (p.name.as_str(), p)).collect();
    let mut objects = Vec::with_capacity(rows.len());
    for o in rows {
        let Some(p) = known.get(&o.sha256).and_then(|p| by_name.get(p.as_str())) else {
            report.problems += 1;
            continue;
        };
        let pack = *index.entry(p.name.as_str()).or_insert_with(|| {
            used.push(p);
            (used.len() - 1) as u32
        });
        objects.push(ObjectEntry {
            path: o.rel_path.clone(),
            sha256: o.sha256.clone(),
            size: o.size,
            pack,
        });
    }

    // Banco.
    let (sha256, size) = eml::hash_file(db).map_err(local_err)?;
    let mut out = Sealed::create(job.work.join("banco.tmp"), key)?;
    io::copy(&mut File::open(db).map_err(local_err)?, &mut out).map_err(local_err)?;
    let (tmp, _, written) = out.close()?;
    let db_name = format!("snapshots/{name}.sqlite3.zst.age");
    dest.put(&db_name, &tmp).map_err(dest_err)?;
    let mut back = crate::pack::Hashing::new(unseal(
        key,
        dest.open(&db_name).map_err(dest_err)?,
        size + 1,
    )?);
    io::copy(&mut back, &mut io::sink()).map_err(|_| explain(dest, BackupError::Damaged))?;
    if back.finish().1 != sha256 {
        return Err(BackupError::Damaged);
    }
    report.written += written;

    // Manifesto: o ponto de restauração só existe depois dele.
    let manifest = Manifest {
        format: FORMAT,
        backup_id: job.target_id.to_string(),
        created_at: job.now,
        app_version: job.app_version.to_string(),
        schema_version,
        database: Blob {
            name: db_name,
            size,
            sha256,
        },
        packs: used
            .iter()
            .map(|p| PackEntry {
                name: p.name.clone(),
                size: p.size,
                raw_size: p.raw_size,
            })
            .collect(),
        objects,
        problems: report.problems,
    };
    let mut out = Sealed::create(job.work.join("manifesto.tmp"), key)?;
    serde_json::to_writer(&mut out, &manifest).map_err(|_| BackupError::Local)?;
    let (tmp, _, written) = out.close()?;
    let sealed = fs::read(&tmp).map_err(local_err)?;
    put_bytes(
        dest,
        job.work,
        &format!("snapshots/{name}.mac"),
        key.sign(&name, &sealed).as_bytes(),
    )?;
    dest.put(&format!("snapshots/{name}.json.zst.age"), &tmp)
        .map_err(dest_err)?;
    crate::load_manifest(dest, key, job.target_id, &name)?;
    report.written += written;
    report.messages = manifest.objects.len() as u64;
    lock(job.store)?.backup_snapshot_add(job.target_id, &name, job.now, report.messages)?;
    report.snapshot = name;
    Ok(())
}

/// Mantém os mais novos e o último de cada mês. Só remove bancos e manifestos
/// antigos criados por este perfil; pacotes de mensagens nunca são apagados.
fn prune(job: &Job<'_>, dest: &dyn Destination) -> Res<()> {
    let all = lock(job.store)?.backup_snapshots(job.target_id)?;
    for name in expired(&all) {
        // O manifesto sai primeiro: sem ele o ponto deixa de existir por inteiro.
        for ext in ["json.zst.age", "mac", "sqlite3.zst.age"] {
            dest.remove(&format!("snapshots/{name}.{ext}"))
                .map_err(dest_err)?;
        }
        lock(job.store)?.backup_snapshot_forget(job.target_id, name)?;
    }
    Ok(())
}

/// `all` vem do mais novo ao mais antigo.
fn expired(all: &[(String, i64)]) -> Vec<&str> {
    let mut months = HashSet::new();
    all.iter()
        .enumerate()
        .filter(|(i, (_, at))| {
            let month = stamp(*at)[..6].to_string();
            let monthly = months.len() < KEEP_MONTHS && months.insert(month);
            *i >= KEEP_RECENT && !monthly
        })
        .map(|(_, (n, _))| n.as_str())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_recent_and_one_per_month() {
        let day = 86_400;
        let start = 1_800_000_000;
        // 100 dias seguidos, do mais novo ao mais antigo.
        let all: Vec<(String, i64)> = (0..100)
            .map(|i| (format!("s{i}"), start - i * day))
            .collect();
        let gone: HashSet<&str> = expired(&all).into_iter().collect();
        let kept: Vec<&(String, i64)> = all
            .iter()
            .filter(|(n, _)| !gone.contains(n.as_str()))
            .collect();
        assert!(all[..10].iter().all(|(n, _)| !gone.contains(n.as_str())));
        let months: HashSet<String> = all.iter().map(|(_, t)| stamp(*t)[..6].into()).collect();
        let kept_months: HashSet<String> =
            kept.iter().map(|(_, t)| stamp(*t)[..6].into()).collect();
        assert_eq!(months, kept_months);
        assert!(kept.len() <= 10 + months.len());
    }
}
