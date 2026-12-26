//! Parte do backup que mora no banco (ADR 0017): destinos, pacotes já
//! publicados, cópia consistente do banco e preparo do banco restaurado.
//!
//! Criptografia, formato e arquivos do destino ficam em `mailflow-backup`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use mailflow_core::CoreError;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::mail::now;
use crate::{Store, db_err, migrations};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    Off,
    Daily,
    Weekly,
}

impl Frequency {
    fn as_str(self) -> &'static str {
        match self {
            Frequency::Off => "off",
            Frequency::Daily => "daily",
            Frequency::Weekly => "weekly",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "daily" => Frequency::Daily,
            "weekly" => Frequency::Weekly,
            _ => Frequency::Off,
        }
    }

    /// Intervalo em segundos; `None` = só manual.
    pub fn interval(self) -> Option<i64> {
        match self {
            Frequency::Off => None,
            Frequency::Daily => Some(86_400),
            Frequency::Weekly => Some(7 * 86_400),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    Local,
    GoogleDrive,
}

impl TargetKind {
    fn as_str(self) -> &'static str {
        match self {
            TargetKind::Local => "local",
            TargetKind::GoogleDrive => "google_drive",
        }
    }
    fn parse(s: &str) -> Self {
        if s == "google_drive" {
            TargetKind::GoogleDrive
        } else {
            TargetKind::Local
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackupTarget {
    pub id: String,
    pub kind: TargetKind,
    /// Pasta local ou, no Google Drive, o endereço da conta.
    pub path: String,
    pub frequency: Frequency,
    pub created_at: i64,
    pub key_confirmed_at: Option<i64>,
    pub last_ok_at: Option<i64>,
    pub last_attempt_at: Option<i64>,
    pub last_error: Option<String>,
    pub last_problems: u32,
    pub last_verified_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackRow {
    pub name: String,
    pub size: u64,
    pub raw_size: u64,
}

/// Um `.eml` registrado na cópia do banco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectRow {
    pub rel_path: String,
    pub sha256: String,
    pub size: u64,
}

impl Store {
    /// Destino em uso (no máximo um nesta versão).
    pub fn backup_target(&self) -> Result<Option<BackupTarget>, CoreError> {
        self.conn
            .query_row(
                "SELECT id, kind, path, frequency, created_at, key_confirmed_at, last_ok_at,
                        last_attempt_at, last_error, last_problems, last_verified_at
                   FROM backup_targets WHERE removed_at IS NULL
                  ORDER BY created_at DESC LIMIT 1",
                [],
                |r| {
                    Ok(BackupTarget {
                        id: r.get(0)?,
                        kind: TargetKind::parse(&r.get::<_, String>(1)?),
                        path: r.get(2)?,
                        frequency: Frequency::parse(&r.get::<_, String>(3)?),
                        created_at: r.get(4)?,
                        key_confirmed_at: r.get(5)?,
                        last_ok_at: r.get(6)?,
                        last_attempt_at: r.get(7)?,
                        last_error: r.get(8)?,
                        last_problems: r.get(9)?,
                        last_verified_at: r.get(10)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)
    }

    /// Passa a usar este destino; o anterior é só desligado.
    pub fn backup_target_set(
        &mut self,
        id: &str,
        kind: TargetKind,
        path: &str,
    ) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        tx.execute(
            "UPDATE backup_targets SET removed_at = ?1 WHERE removed_at IS NULL",
            [now()],
        )
        .map_err(db_err)?;
        tx.execute(
            "INSERT INTO backup_targets(id, kind, path, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id, kind.as_str(), path, now()],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)
    }

    /// Para de usar o destino. Nada é apagado lá.
    pub fn backup_target_forget(&self, id: &str) -> Result<(), CoreError> {
        self.backup_touch(id, "removed_at = ?2", now())
    }

    pub fn backup_set_frequency(&self, id: &str, f: Frequency) -> Result<(), CoreError> {
        let n = self
            .conn
            .execute(
                "UPDATE backup_targets SET frequency = ?2 WHERE id = ?1",
                params![id, f.as_str()],
            )
            .map_err(db_err)?;
        if n == 0 {
            return Err(CoreError::NotFound);
        }
        Ok(())
    }

    pub fn backup_key_confirmed(&self, id: &str) -> Result<(), CoreError> {
        self.backup_touch(id, "key_confirmed_at = ?2", now())
    }

    pub fn backup_verified(&self, id: &str) -> Result<(), CoreError> {
        self.backup_touch(id, "last_verified_at = ?2", now())
    }

    fn backup_touch(&self, id: &str, set: &str, at: i64) -> Result<(), CoreError> {
        let n = self
            .conn
            .execute(
                &format!("UPDATE backup_targets SET {set} WHERE id = ?1"),
                params![id, at],
            )
            .map_err(db_err)?;
        if n == 0 {
            return Err(CoreError::NotFound);
        }
        Ok(())
    }

    /// Guarda o resultado de uma execução. `problems` = mensagens sem cópia.
    pub fn backup_finish(
        &self,
        id: &str,
        error: Option<&str>,
        problems: u32,
    ) -> Result<(), CoreError> {
        let at = now();
        let sql = if error.is_some() {
            "UPDATE backup_targets SET last_attempt_at = ?2, last_error = ?3 WHERE id = ?1"
        } else {
            "UPDATE backup_targets SET last_attempt_at = ?2, last_error = ?3, last_ok_at = ?2,
                    last_problems = ?4 WHERE id = ?1"
        };
        if error.is_some() {
            self.conn.execute(sql, params![id, at, error])
        } else {
            self.conn.execute(sql, params![id, at, error, problems])
        }
        .map_err(db_err)?;
        Ok(())
    }

    pub fn backup_packs(&self, target: &str) -> Result<Vec<PackRow>, CoreError> {
        let mut st = self
            .conn
            .prepare("SELECT name, size, raw_size FROM backup_packs WHERE target_id = ?1")
            .map_err(db_err)?;
        st.query_map([target], |r| {
            Ok(PackRow {
                name: r.get(0)?,
                size: r.get::<_, i64>(1)? as u64,
                raw_size: r.get::<_, i64>(2)? as u64,
            })
        })
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)
    }

    /// Conteúdo (SHA-256) → pacote onde ele está.
    pub fn backup_objects(&self, target: &str) -> Result<HashMap<String, String>, CoreError> {
        let mut st = self
            .conn
            .prepare("SELECT sha256, pack FROM backup_objects WHERE target_id = ?1")
            .map_err(db_err)?;
        st.query_map([target], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)
    }

    pub fn eml_size_by_hash(&self, sha: &str) -> Result<u64, CoreError> {
        self.conn
            .query_row(
                "SELECT size FROM eml_objects WHERE sha256 = ?1 LIMIT 1",
                [sha],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n as u64)
            .map_err(db_err)
    }

    /// Registra um pacote já publicado e verificado.
    pub fn backup_pack_add(
        &mut self,
        target: &str,
        pack: &PackRow,
        objects: &[String],
    ) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        pack_insert(&tx, target, pack, objects.iter().map(String::as_str)).map_err(db_err)?;
        tx.commit().map_err(db_err)
    }

    /// Esquece pacotes que sumiram ou estragaram no destino: o próximo backup
    /// envia de novo o conteúdo deles.
    pub fn backup_packs_forget(&mut self, target: &str, names: &[String]) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        for n in names {
            tx.execute(
                "DELETE FROM backup_packs WHERE target_id = ?1 AND name = ?2",
                [target, n],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)
    }

    pub fn backup_snapshot_add(
        &self,
        target: &str,
        name: &str,
        created_at: i64,
        objects: u64,
    ) -> Result<(), CoreError> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO backup_snapshots(target_id, name, created_at, objects)
                 VALUES (?1, ?2, ?3, ?4)",
                params![target, name, created_at, objects as i64],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// Pontos de restauração criados por este perfil, do mais novo ao mais antigo.
    pub fn backup_snapshots(&self, target: &str) -> Result<Vec<(String, i64)>, CoreError> {
        let mut st = self
            .conn
            .prepare(
                "SELECT name, created_at FROM backup_snapshots WHERE target_id = ?1
                  ORDER BY created_at DESC, name DESC",
            )
            .map_err(db_err)?;
        st.query_map([target], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)
    }

    pub fn backup_snapshot_forget(&self, target: &str, name: &str) -> Result<(), CoreError> {
        self.conn
            .execute(
                "DELETE FROM backup_snapshots WHERE target_id = ?1 AND name = ?2",
                [target, name],
            )
            .map_err(db_err)?;
        Ok(())
    }
}

fn pack_insert<'a>(
    conn: &Connection,
    target: &str,
    pack: &PackRow,
    objects: impl Iterator<Item = &'a str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO backup_packs(target_id, name, size, raw_size, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            target,
            pack.name,
            pack.size as i64,
            pack.raw_size as i64,
            now()
        ],
    )?;
    let mut st = conn.prepare(
        "INSERT OR REPLACE INTO backup_objects(target_id, sha256, pack) VALUES (?1, ?2, ?3)",
    )?;
    for sha in objects {
        st.execute(params![target, sha, pack.name])?;
    }
    Ok(())
}

/// Conteúdo da cópia do banco que o manifesto precisa.
#[derive(Debug)]
pub struct DatabaseCopy {
    pub schema_version: i64,
    /// Todos os `.eml` registrados, inclusive os que sumiram do disco (podem
    /// estar em pacotes antigos).
    pub objects: Vec<ObjectRow>,
}

/// Copia o banco em uso para `dest` pela SQLite Backup API, numa conexão
/// própria: o app continua lendo e gravando. O índice de busca não vai junto
/// (é refeito a partir dos `.eml`), nem o controle de pacotes (vem do manifesto).
pub fn copy_database(src: &Path, dest: &Path) -> Result<DatabaseCopy, CoreError> {
    let from = Connection::open_with_flags(
        src,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(db_err)?;
    from.busy_timeout(Duration::from_secs(10)).map_err(db_err)?;
    let mut to = Connection::open(dest).map_err(db_err)?;
    {
        // Um passo só: em WAL a leitura não bloqueia quem grava.
        let b = rusqlite::backup::Backup::new(&from, &mut to).map_err(db_err)?;
        b.run_to_completion(i32::MAX, Duration::from_millis(50), None)
            .map_err(db_err)?;
    }
    drop(from);
    to.execute_batch(
        "PRAGMA journal_mode = DELETE;
         PRAGMA foreign_keys = OFF;
         BEGIN;
         DELETE FROM messages_fts WHERE rowid IN (SELECT id FROM messages WHERE eml_id IS NOT NULL);
         UPDATE messages SET indexed = 0 WHERE eml_id IS NOT NULL;
         DELETE FROM backup_objects;
         DELETE FROM backup_packs;
         DELETE FROM backup_snapshots;
         COMMIT;
         INSERT INTO messages_fts(messages_fts) VALUES ('optimize');
         VACUUM;",
    )
    .map_err(db_err)?;
    let schema_version = migrations::current_version(&to)?;
    let objects = {
        let mut st = to
            .prepare("SELECT rel_path, sha256, size FROM eml_objects ORDER BY rel_path")
            .map_err(db_err)?;
        st.query_map([], |r| {
            Ok(ObjectRow {
                rel_path: r.get(0)?,
                sha256: r.get(1)?,
                size: r.get::<_, i64>(2)? as u64,
            })
        })
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)?
    };
    to.close().map_err(|(_, e)| db_err(e))?;
    Ok(DatabaseCopy {
        schema_version,
        objects,
    })
}

/// Versão do esquema que este programa sabe abrir.
pub fn latest_schema() -> i64 {
    migrations::LATEST
}

/// O que a restauração sabe sobre o destino, para o controle do banco.
pub struct RestoredState<'a> {
    pub target_id: &'a str,
    pub snapshot: &'a str,
    pub created_at: i64,
    pub packs: &'a [PackRow],
    /// Conteúdo → pacote.
    pub objects: &'a HashMap<String, String>,
    /// Caminhos que foram mesmo gravados; o resto fica como ausente.
    pub restored_paths: &'a HashSet<String>,
}

/// Ajusta o banco recém-restaurado antes de ele ser aberto pelo app.
///
/// Envios que estavam na fila viram "incertos": podem ter saído depois do
/// backup, e reenviar sozinho duplicaria a mensagem.
pub fn finish_restored_database(path: &Path, st: &RestoredState<'_>) -> Result<(), CoreError> {
    let check = Connection::open(path).map_err(db_err)?;
    let ok: String = check
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(db_err)?;
    if ok != "ok" {
        return Err(CoreError::Storage("banco restaurado inconsistente".into()));
    }
    if migrations::current_version(&check)? > migrations::LATEST {
        return Err(CoreError::InvalidInput(
            "backup de uma versão mais nova".into(),
        ));
    }
    drop(check);

    let mut store = Store::open(path)?;
    let tx = store.conn.transaction().map_err(db_err)?;
    let run = || -> rusqlite::Result<()> {
        tx.execute_batch(
            "UPDATE outgoing_queue
                SET state = 'uncertain', last_error = 'restored', next_attempt_at = NULL
              WHERE state IN ('queued', 'sending');
             -- Ações antigas não podem voltar a agir no servidor.
             UPDATE server_actions SET state = 'cancelled', last_error = 'restored'
              WHERE state IN ('pending', 'running');
             -- Nem a remoção automática: o usuário liga de novo, se quiser.
             UPDATE mail_accounts SET retention_days = NULL, retention_since = NULL;
             UPDATE retention_removals SET state = 'uncertain', reason = 'restored'
              WHERE state = 'running';
             DELETE FROM storage_journal;
             -- A numeração dos eventos voltou no tempo: identidade nova.
             UPDATE sync_state SET renew = 1;
             UPDATE eml_objects SET availability = 'missing';",
        )?;
        {
            let mut up =
                tx.prepare("UPDATE eml_objects SET availability = 'complete' WHERE rel_path = ?1")?;
            for p in st.restored_paths {
                up.execute([p])?;
            }
        }
        let known: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM backup_targets WHERE id = ?1)",
            [st.target_id],
            |r| r.get(0),
        )?;
        if known {
            let mut by_pack: HashMap<&str, Vec<&str>> = HashMap::new();
            for (sha, pack) in st.objects {
                by_pack.entry(pack).or_default().push(sha);
            }
            for p in st.packs {
                let objs = by_pack.remove(p.name.as_str()).unwrap_or_default();
                pack_insert(&tx, st.target_id, p, objs.into_iter())?;
            }
            tx.execute(
                "INSERT OR REPLACE INTO backup_snapshots(target_id, name, created_at, objects)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    st.target_id,
                    st.snapshot,
                    st.created_at,
                    st.restored_paths.len() as i64
                ],
            )?;
            tx.execute(
                "UPDATE backup_targets SET last_ok_at = ?2, last_error = NULL WHERE id = ?1",
                params![st.target_id, st.created_at],
            )?;
        }
        Ok(())
    };
    run().map_err(db_err)?;
    tx.commit().map_err(db_err)?;
    // Fecha sem deixar WAL para trás.
    store
        .conn
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .map_err(db_err)
}
