//! Armazenamento local do MailFlow: SQLite + FTS5.
//!
//! O banco indexa; os `.eml` em disco são a fonte original ([`eml`]).
//! [`profile`] decide a pasta de dados e impede duas instâncias.
//! Conversas reais são uma projeção das mensagens guardadas ([`threads`]);
//! sem contas, o gerador sintético ([`synthetic::seed`]) preenche a interface.

pub mod actions;
pub mod backup;
pub mod calendar;
pub mod contacts;
pub mod drafts;
pub mod eml;
pub mod export;
pub mod import;
pub mod mail;
mod migrations;
pub mod profile;
mod queries;
pub mod retention;
pub mod search;
pub mod stored;
pub mod sync;
pub mod synthetic;
pub mod threads;

use std::path::Path;
use std::time::Duration;

use mailflow_core::CoreError;
use rusqlite::Connection;

pub use synthetic::{SeedConfig, SeedReport};

/// Única porta de acesso ao banco (um writer).
pub struct Store {
    conn: Connection,
}

pub(crate) fn db_err(e: rusqlite::Error) -> CoreError {
    CoreError::Storage(e.to_string())
}

impl Store {
    /// Abre (ou cria) o banco em disco, com WAL, e aplica as migrations.
    pub fn open(path: &Path) -> Result<Self, CoreError> {
        let conn = Connection::open(path).map_err(db_err)?;
        let mode: String = conn
            .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
            .map_err(db_err)?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(CoreError::Storage(format!(
                "WAL indisponível neste disco (modo {mode})"
            )));
        }
        Self::init(conn)
    }

    /// Banco em memória, para testes e benchmarks.
    pub fn open_in_memory() -> Result<Self, CoreError> {
        Self::init(Connection::open_in_memory().map_err(db_err)?)
    }

    fn init(conn: Connection) -> Result<Self, CoreError> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA synchronous = NORMAL;
             PRAGMA cache_size = -8000;",
        )
        .map_err(db_err)?;
        conn.busy_timeout(Duration::from_secs(5)).map_err(db_err)?;
        migrations::apply(&conn)?;
        Ok(Store { conn })
    }

    pub fn schema_version(&self) -> Result<i64, CoreError> {
        migrations::current_version(&self.conn)
    }

    /// Verdadeiro quando ainda não há nenhuma conta (banco recém-criado).
    pub fn is_empty(&self) -> Result<bool, CoreError> {
        let n: i64 = self
            .conn
            .query_row("SELECT count(*) FROM accounts", [], |r| r.get(0))
            .map_err(db_err)?;
        Ok(n == 0)
    }

    /// Acesso de leitura ao plano de consulta (benchmarks e diagnósticos).
    pub fn explain(&self, sql: &str) -> Result<Vec<String>, CoreError> {
        let mut stmt = self
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(3))
            .map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }
}
