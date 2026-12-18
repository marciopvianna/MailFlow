//! Armazenamento durável de `.eml` (spec §7, docs/STORAGE.md, ADR 0007).
//!
//! Não existe transação atômica entre arquivo e SQLite. A durabilidade vem
//! de um journal no banco e de uma recuperação idempotente:
//!
//! 1. linha em `storage_journal` (`writing`)            → [`FaultPoint::JournalWritten`]
//! 2. bytes em `<conta>/messages/.tmp/<uuid>.part`, SHA-256 e tamanho
//!    calculados por blocos                              → [`FaultPoint::PartialWrite`]
//! 3. `fsync` do temporário; journal vira `synced`       → [`FaultPoint::TempSynced`]
//! 4. `rename` sem sobrescrever para `AAAA/MM/<uuid>.eml` (+ `fsync` da pasta
//!    no Unix; `MOVEFILE_WRITE_THROUGH` no Windows)       → [`FaultPoint::Renamed`]
//! 5. transação: insere `eml_objects` e apaga o journal  → [`FaultPoint::BeforeCommit`]
//!
//! Um `.eml` publicado nunca é reescrito nem renomeado.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mailflow_core::CoreError;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::profile::io_err;
use crate::{Store, db_err};

/// Maior `.eml` aceito (256 MiB). Mensagens maiores são recusadas, nunca truncadas.
pub const MAX_EML_BYTES: u64 = 256 * 1024 * 1024;
const BLOCK: usize = 64 * 1024;

/// Pontos de interrupção possíveis durante uma escrita (injeção de falhas).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultPoint {
    JournalWritten,
    PartialWrite,
    TempSynced,
    Renamed,
    BeforeCommit,
}

impl FaultPoint {
    pub const ALL: [FaultPoint; 5] = [
        FaultPoint::JournalWritten,
        FaultPoint::PartialWrite,
        FaultPoint::TempSynced,
        FaultPoint::Renamed,
        FaultPoint::BeforeCommit,
    ];

    pub fn name(self) -> &'static str {
        match self {
            FaultPoint::JournalWritten => "journal_written",
            FaultPoint::PartialWrite => "partial_write",
            FaultPoint::TempSynced => "temp_synced",
            FaultPoint::Renamed => "renamed",
            FaultPoint::BeforeCommit => "before_commit",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == s)
    }
}

/// Gancho chamado em cada ponto. Em produção não faz nada; nos testes pode
/// abortar o processo ou devolver erro.
pub type FaultHook<'a> = &'a dyn Fn(FaultPoint) -> io::Result<()>;

pub fn no_faults(_: FaultPoint) -> io::Result<()> {
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StoredEml {
    pub id: String,
    pub rel_path: String,
    pub sha256: String,
    pub size: u64,
    /// Verdadeiro quando o conteúdo já existia na conta e nada foi gravado.
    pub deduplicated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryMode {
    /// Só journal e temporários (início após encerramento limpo).
    Quick,
    /// Também varre todos os `.eml` (início após falha).
    Full,
}

/// Contagens da recuperação; nunca contém conteúdo nem nomes de arquivo.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RecoveryReport {
    pub full_scan: bool,
    /// Escritas do journal concluídas (arquivo publicado, registro faltando).
    pub completed: u32,
    /// Escritas do journal descartadas antes da publicação.
    pub discarded: u32,
    /// Temporários `.part` sem journal, apagados.
    pub stray_temps: u32,
    /// `.eml` sem registro no banco, reindexados.
    pub adopted: u32,
    /// `.eml` sem registro, idênticos a um já registrado, removidos.
    pub duplicates_removed: u32,
    /// Registros cujo arquivo sumiu (marcados `missing`).
    pub missing: u32,
    /// Registros `missing` cujo arquivo voltou íntegro.
    pub restored: u32,
    /// Arquivos com hash diferente do registrado (mantidos, nunca apagados).
    pub hash_mismatch: u32,
}

impl RecoveryReport {
    pub fn changed(&self) -> bool {
        self.completed
            + self.discarded
            + self.stray_temps
            + self.adopted
            + self.duplicates_removed
            + self.missing
            + self.restored
            + self.hash_mismatch
            > 0
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct EmlStats {
    pub complete: u64,
    pub missing: u64,
    pub bytes: u64,
    pub pending_writes: u64,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// (ano, mês) UTC de um timestamp Unix (algoritmo de Howard Hinnant).
fn year_month(ts: i64) -> (i64, u32) {
    let z = ts.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m)
}

fn validate_account(key: &str) -> Result<String, CoreError> {
    let id = Uuid::parse_str(key).map_err(|_| CoreError::InvalidInput("conta".into()))?;
    Ok(id.hyphenated().to_string())
}

fn abs(root: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(root.to_path_buf(), |p, part| p.join(part))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 e tamanho de um arquivo, lidos por blocos.
pub fn hash_file(path: &Path) -> io::Result<(String, u64)> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; BLOCK];
    let mut size = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        size += n as u64;
    }
    Ok((hex(&h.finalize()), size))
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        File::open(dir)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

/// Publica `from` como `to` sem nunca sobrescrever um arquivo existente.
fn publish(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};
        let w = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() };
        let (a, b) = (w(from), w(to));
        // Sem MOVEFILE_REPLACE_EXISTING: falha se o destino existir.
        // SAFETY: ambos os buffers são UTF-16 terminados em zero e vivem durante a chamada.
        let ok = unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), MOVEFILE_WRITE_THROUGH) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        // O bloqueio de perfil garante um único escritor e o nome é um UUID novo.
        if to.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "destino existe",
            ));
        }
        fs::rename(from, to)?;
        if let Some(dir) = to.parent() {
            sync_dir(dir)?;
        }
        Ok(())
    }
}

/// Grava um arquivo pequeno de forma atômica e durável (temporário + fsync +
/// rename). Usado para configuração; pode substituir o destino.
pub fn write_durable(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let tmp = dir.join(format!(".{}.tmp", Uuid::new_v4()));
    {
        let mut f = File::create_new(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    sync_dir(dir)
}

impl Store {
    /// Persiste um `.eml` completo lido de `src`. Os bytes são gravados como
    /// vieram; nada é reescrito depois.
    pub fn eml_persist(
        &mut self,
        root: &Path,
        account_key: &str,
        src: &mut dyn Read,
        fault: FaultHook<'_>,
    ) -> Result<StoredEml, CoreError> {
        let account = validate_account(account_key)?;
        let id = Uuid::new_v4().hyphenated().to_string();
        let stored_at = now();
        let (y, m) = year_month(stored_at);
        let tmp_rel = format!("accounts/{account}/messages/.tmp/{id}.part");
        let final_rel = format!("accounts/{account}/messages/{y:04}/{m:02}/{id}.eml");

        self.conn
            .execute(
                "INSERT INTO storage_journal(id, account_key, tmp_path, final_path, state, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'writing', ?5)",
                params![id, account, tmp_rel, final_rel, stored_at],
            )
            .map_err(db_err)?;

        let result = self.eml_write_steps(root, &id, &account, &tmp_rel, &final_rel, src, fault);
        if result.is_err() {
            // Falha comum (não um crash): desfaz o que for seguro desfazer.
            // Um arquivo já publicado é preservado e reindexado.
            let _ = self.recover_journal_entry(root, &id);
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn eml_write_steps(
        &mut self,
        root: &Path,
        id: &str,
        account: &str,
        tmp_rel: &str,
        final_rel: &str,
        src: &mut dyn Read,
        fault: FaultHook<'_>,
    ) -> Result<StoredEml, CoreError> {
        fault(FaultPoint::JournalWritten).map_err(io_err)?;
        let tmp = abs(root, tmp_rel);
        let fin = abs(root, final_rel);
        fs::create_dir_all(tmp.parent().expect("tmp tem pasta")).map_err(io_err)?;

        let mut hasher = Sha256::new();
        let mut size = 0u64;
        {
            let mut out = File::create_new(&tmp).map_err(io_err)?;
            let mut buf = vec![0u8; BLOCK];
            let mut first = true;
            loop {
                let n = src.read(&mut buf).map_err(io_err)?;
                if n == 0 {
                    break;
                }
                size += n as u64;
                if size > MAX_EML_BYTES {
                    return Err(CoreError::InvalidInput("mensagem grande demais".into()));
                }
                hasher.update(&buf[..n]);
                out.write_all(&buf[..n]).map_err(io_err)?;
                if first {
                    first = false;
                    out.flush().map_err(io_err)?;
                    fault(FaultPoint::PartialWrite).map_err(io_err)?;
                }
            }
            if size == 0 {
                return Err(CoreError::InvalidInput("mensagem vazia".into()));
            }
            out.sync_all().map_err(io_err)?;
        }
        let sha = hex(&hasher.finalize());
        self.conn
            .execute(
                "UPDATE storage_journal SET state = 'synced', sha256 = ?2, size = ?3 WHERE id = ?1",
                params![id, sha, size as i64],
            )
            .map_err(db_err)?;
        fault(FaultPoint::TempSynced).map_err(io_err)?;

        let existing: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT id, rel_path FROM eml_objects WHERE account_key = ?1 AND sha256 = ?2",
                params![account, sha],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_err)?;
        // Só é duplicata se o gêmeo registrado continua íntegro no disco. Se
        // sumiu ou foi alterado, este arquivo é publicado e passa a ser o original.
        let existing = existing.filter(|(_, erel)| {
            hash_file(&abs(root, erel))
                .map(|(h, _)| h == sha)
                .unwrap_or(false)
        });
        let replaces_broken_twin = existing.is_none()
            && self
                .conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM eml_objects WHERE account_key = ?1 AND sha256 = ?2)",
                    params![account, sha],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(db_err)?;
        if let Some((eid, erel)) = existing {
            fs::remove_file(&tmp).map_err(io_err)?;
            self.conn
                .execute("DELETE FROM storage_journal WHERE id = ?1", [id])
                .map_err(db_err)?;
            return Ok(StoredEml {
                id: eid,
                rel_path: erel,
                sha256: sha,
                size,
                deduplicated: true,
            });
        }

        fs::create_dir_all(fin.parent().expect("final tem pasta")).map_err(io_err)?;
        publish(&tmp, &fin).map_err(io_err)?;
        fault(FaultPoint::Renamed).map_err(io_err)?;

        let tx = self.conn.transaction().map_err(db_err)?;
        if replaces_broken_twin {
            // Mantém a identidade lógica: referências seguem por ON UPDATE CASCADE.
            tx.execute(
                "UPDATE eml_objects SET id = ?3, rel_path = ?4, availability = 'complete'
                 WHERE account_key = ?1 AND sha256 = ?2",
                params![account, sha, id, final_rel],
            )
            .map_err(db_err)?;
        } else {
            tx.execute(
                "INSERT INTO eml_objects(id, account_key, rel_path, sha256, size, availability, stored_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'complete', ?6)",
                params![id, account, final_rel, sha, size as i64, now()],
            )
            .map_err(db_err)?;
        }
        tx.execute("DELETE FROM storage_journal WHERE id = ?1", [id])
            .map_err(db_err)?;
        fault(FaultPoint::BeforeCommit).map_err(io_err)?;
        tx.commit().map_err(db_err)?;

        Ok(StoredEml {
            id: id.to_string(),
            rel_path: final_rel.to_string(),
            sha256: sha,
            size,
            deduplicated: false,
        })
    }

    /// Resolve uma entrada do journal. Devolve (concluída, descartada).
    fn recover_journal_entry(&mut self, root: &Path, id: &str) -> Result<(bool, bool), CoreError> {
        let row: Option<(String, String, String)> = self
            .conn
            .query_row(
                "SELECT account_key, tmp_path, final_path FROM storage_journal WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(db_err)?;
        let Some((account, tmp_rel, final_rel)) = row else {
            return Ok((false, false));
        };
        let fin = abs(root, &final_rel);
        if fin.is_file() {
            // Publicado: o arquivo é a verdade. Registra (ou reconhece duplicata).
            let (sha, size) = hash_file(&fin).map_err(io_err)?;
            self.register_or_dedupe(root, id, &account, &final_rel, &sha, size)?;
            self.conn
                .execute("DELETE FROM storage_journal WHERE id = ?1", [id])
                .map_err(db_err)?;
            return Ok((true, false));
        }
        match fs::remove_file(abs(root, &tmp_rel)) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(io_err(e)),
        }
        self.conn
            .execute("DELETE FROM storage_journal WHERE id = ?1", [id])
            .map_err(db_err)?;
        Ok((false, true))
    }

    /// Registra um arquivo publicado. Se o mesmo conteúdo já está registrado
    /// na conta e o arquivo registrado está íntegro, remove a cópia extra.
    /// Devolve verdadeiro se registrou, falso se removeu duplicata.
    fn register_or_dedupe(
        &mut self,
        root: &Path,
        id: &str,
        account: &str,
        rel: &str,
        sha: &str,
        size: u64,
    ) -> Result<bool, CoreError> {
        let already: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM eml_objects WHERE id = ?1)",
                [id],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        if already {
            return Ok(true);
        }
        let twin: Option<String> = self
            .conn
            .query_row(
                "SELECT rel_path FROM eml_objects WHERE account_key = ?1 AND sha256 = ?2",
                params![account, sha],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        if let Some(twin_rel) = twin {
            let twin_ok = hash_file(&abs(root, &twin_rel))
                .map(|(h, _)| h == sha)
                .unwrap_or(false);
            if twin_ok {
                fs::remove_file(abs(root, rel)).map_err(io_err)?;
                return Ok(false);
            }
            // O gêmeo registrado sumiu ou está corrompido: este arquivo passa a ser o original.
            self.conn
                .execute(
                    "UPDATE eml_objects SET rel_path = ?2, id = ?3, availability = 'complete'
                     WHERE account_key = ?1 AND sha256 = ?4",
                    params![account, rel, id, sha],
                )
                .map_err(db_err)?;
            return Ok(true);
        }
        self.conn
            .execute(
                "INSERT INTO eml_objects(id, account_key, rel_path, sha256, size, availability, stored_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'complete', ?6)",
                params![id, account, rel, sha, size as i64, now()],
            )
            .map_err(db_err)?;
        Ok(true)
    }

    /// Recuperação após início. Idempotente; seguro rodar a qualquer momento
    /// com o perfil bloqueado (nenhuma escrita em andamento).
    pub fn eml_recover(
        &mut self,
        root: &Path,
        mode: RecoveryMode,
    ) -> Result<RecoveryReport, CoreError> {
        let mut rep = RecoveryReport {
            full_scan: mode == RecoveryMode::Full,
            ..Default::default()
        };

        let ids: Vec<String> = {
            let mut st = self
                .conn
                .prepare("SELECT id FROM storage_journal ORDER BY created_at")
                .map_err(db_err)?;
            st.query_map([], |r| r.get(0))
                .map_err(db_err)?
                .collect::<Result<_, _>>()
                .map_err(db_err)?
        };
        for id in &ids {
            match self.recover_journal_entry(root, id)? {
                (true, _) => rep.completed += 1,
                (_, true) => rep.discarded += 1,
                _ => {}
            }
        }

        let accounts_dir = root.join("accounts");
        let accounts: Vec<(String, PathBuf)> = match fs::read_dir(&accounts_dir) {
            Ok(rd) => rd
                .filter_map(Result::ok)
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let key = validate_account(&name).ok().filter(|k| *k == name)?;
                    Some((key, e.path().join("messages")))
                })
                .collect(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(io_err(e)),
        };

        // Temporários sem journal (o journal já foi esvaziado acima).
        for (_, messages) in &accounts {
            if let Ok(rd) = fs::read_dir(messages.join(".tmp")) {
                for e in rd.filter_map(Result::ok) {
                    if e.file_name().to_string_lossy().ends_with(".part") {
                        fs::remove_file(e.path()).map_err(io_err)?;
                        rep.stray_temps += 1;
                    }
                }
            }
        }

        if mode == RecoveryMode::Full {
            self.full_scan(root, &accounts, &mut rep)?;
        }
        Ok(rep)
    }

    fn full_scan(
        &mut self,
        root: &Path,
        accounts: &[(String, PathBuf)],
        rep: &mut RecoveryReport,
    ) -> Result<(), CoreError> {
        let known: HashSet<String> = {
            let mut st = self
                .conn
                .prepare("SELECT rel_path FROM eml_objects")
                .map_err(db_err)?;
            st.query_map([], |r| r.get(0))
                .map_err(db_err)?
                .collect::<Result<_, _>>()
                .map_err(db_err)?
        };
        for (account, messages) in accounts {
            for (rel, id) in list_eml(account, messages)? {
                if known.contains(&rel) {
                    continue;
                }
                let (sha, size) = hash_file(&abs(root, &rel)).map_err(io_err)?;
                if self.register_or_dedupe(root, &id, account, &rel, &sha, size)? {
                    rep.adopted += 1;
                } else {
                    rep.duplicates_removed += 1;
                }
            }
        }

        let rows: Vec<(String, String, String, String)> = {
            let mut st = self
                .conn
                .prepare("SELECT id, rel_path, sha256, availability FROM eml_objects")
                .map_err(db_err)?;
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .map_err(db_err)?
                .collect::<Result<_, _>>()
                .map_err(db_err)?
        };
        for (id, rel, sha, availability) in rows {
            let path = abs(root, &rel);
            let present = path.is_file();
            if !present && availability == "complete" {
                self.set_availability(&id, "missing")?;
                rep.missing += 1;
            } else if present && availability == "missing" {
                let (h, _) = hash_file(&path).map_err(io_err)?;
                if h == sha {
                    self.set_availability(&id, "complete")?;
                    rep.restored += 1;
                } else {
                    rep.hash_mismatch += 1;
                }
            }
        }
        Ok(())
    }

    fn set_availability(&self, id: &str, v: &str) -> Result<(), CoreError> {
        self.conn
            .execute(
                "UPDATE eml_objects SET availability = ?2 WHERE id = ?1",
                params![id, v],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Confere o arquivo com o hash registrado.
    pub fn eml_verify(&self, root: &Path, id: &str) -> Result<bool, CoreError> {
        let (rel, sha): (String, String) = self
            .conn
            .query_row(
                "SELECT rel_path, sha256 FROM eml_objects WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_err)?
            .ok_or(CoreError::NotFound)?;
        match hash_file(&abs(root, &rel)) {
            Ok((h, _)) => Ok(h == sha),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(io_err(e)),
        }
    }

    /// Lê um `.eml` inteiro e confere o SHA-256 registrado. Arquivo alterado
    /// ou ausente é erro: nunca enviar bytes diferentes dos guardados.
    pub fn eml_read(&self, root: &Path, id: &str) -> Result<Vec<u8>, CoreError> {
        self.eml_ref(id)?.read(root)
    }

    /// Onde está o `.eml` e qual hash esperar. Permite ler o arquivo sem
    /// segurar o banco ([`EmlRef::read`]).
    pub fn eml_ref(&self, id: &str) -> Result<EmlRef, CoreError> {
        self.conn
            .query_row(
                "SELECT rel_path, sha256 FROM eml_objects WHERE id = ?1 AND availability = 'complete'",
                [id],
                |r| {
                    Ok(EmlRef {
                        rel_path: r.get(0)?,
                        sha256: r.get(1)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)?
            .ok_or(CoreError::NotFound)
    }

    pub fn eml_stats(&self) -> Result<EmlStats, CoreError> {
        self.conn
            .query_row(
                "SELECT
                   (SELECT count(*) FROM eml_objects WHERE availability = 'complete'),
                   (SELECT count(*) FROM eml_objects WHERE availability = 'missing'),
                   (SELECT coalesce(sum(size), 0) FROM eml_objects WHERE availability = 'complete'),
                   (SELECT count(*) FROM storage_journal)",
                [],
                |r| {
                    Ok(EmlStats {
                        complete: r.get::<_, i64>(0)? as u64,
                        missing: r.get::<_, i64>(1)? as u64,
                        bytes: r.get::<_, i64>(2)? as u64,
                        pending_writes: r.get::<_, i64>(3)? as u64,
                    })
                },
            )
            .map_err(db_err)
    }
}

/// `.eml` publicados de uma conta: (caminho relativo, id). Só aceita a forma
/// `AAAA/MM/<uuid>.eml`; o resto é ignorado (nunca apagado).
fn list_eml(account: &str, messages: &Path) -> Result<Vec<(String, String)>, CoreError> {
    let mut out = Vec::new();
    let years = match fs::read_dir(messages) {
        Ok(rd) => rd,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(io_err(e)),
    };
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    for y in years.filter_map(Result::ok) {
        let yn = y.file_name().to_string_lossy().into_owned();
        if !digits(&yn, 4) || !y.path().is_dir() {
            continue;
        }
        for m in fs::read_dir(y.path())
            .map_err(io_err)?
            .filter_map(Result::ok)
        {
            let mn = m.file_name().to_string_lossy().into_owned();
            if !digits(&mn, 2) || !m.path().is_dir() {
                continue;
            }
            for f in fs::read_dir(m.path())
                .map_err(io_err)?
                .filter_map(Result::ok)
            {
                let fname = f.file_name().to_string_lossy().into_owned();
                let Some(stem) = fname.strip_suffix(".eml") else {
                    continue;
                };
                let Ok(u) = Uuid::parse_str(stem) else {
                    continue;
                };
                if u.hyphenated().to_string() != stem || !f.path().is_file() {
                    continue;
                }
                out.push((
                    format!("accounts/{account}/messages/{yn}/{mn}/{fname}"),
                    stem.to_string(),
                ));
            }
        }
    }
    Ok(out)
}

/// Referência a um `.eml` guardado: caminho relativo e SHA-256 registrado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmlRef {
    pub rel_path: String,
    pub sha256: String,
}

impl EmlRef {
    /// Lê o arquivo inteiro e confere o SHA-256. Arquivo alterado ou ausente
    /// é erro: nunca usar bytes diferentes dos guardados.
    pub fn read(&self, root: &Path) -> Result<Vec<u8>, CoreError> {
        let bytes = fs::read(abs(root, &self.rel_path)).map_err(io_err)?;
        if hex(&Sha256::digest(&bytes)) != self.sha256 {
            return Err(CoreError::Storage(
                "arquivo .eml diferente do registrado".into(),
            ));
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn year_month_known_dates() {
        assert_eq!(year_month(0), (1970, 1));
        assert_eq!(year_month(951_782_400), (2000, 2)); // 2000-02-29
        assert_eq!(year_month(1_798_675_200), (2026, 12)); // 2026-12-31
        assert_eq!(year_month(1_798_761_600), (2027, 1));
    }

    #[test]
    fn publish_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("mailflow-publish-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.eml"), dir.join("b.part"));
        fs::write(&a, b"original").unwrap();
        fs::write(&b, b"outro").unwrap();
        assert!(publish(&b, &a).is_err());
        assert_eq!(fs::read(&a).unwrap(), b"original");
        assert!(b.exists());
        let c = dir.join("c.eml");
        publish(&b, &c).unwrap();
        assert!(!b.exists() && c.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fault_point_names_roundtrip() {
        for p in FaultPoint::ALL {
            assert_eq!(FaultPoint::parse(p.name()), Some(p));
        }
    }
}
