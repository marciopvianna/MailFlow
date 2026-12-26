use mailflow_core::CoreError;
use rusqlite::Connection;

use crate::db_err;

/// Migrations em ordem. Nunca editar uma já publicada: criar a próxima.
const MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("../migrations/0001_init.sql")),
    (2, include_str!("../migrations/0002_eml_storage.sql")),
    (3, include_str!("../migrations/0003_mail_core.sql")),
    (4, include_str!("../migrations/0004_gmail_ids.sql")),
    (5, include_str!("../migrations/0005_real_conversations.sql")),
    (6, include_str!("../migrations/0006_image_senders.sql")),
    (
        7,
        include_str!("../migrations/0007_hidden_conversations.sql"),
    ),
    (8, include_str!("../migrations/0008_search.sql")),
    (9, include_str!("../migrations/0009_calendar.sql")),
    (10, include_str!("../migrations/0010_drafts_contacts.sql")),
    (11, include_str!("../migrations/0011_backup.sql")),
    (12, include_str!("../migrations/0012_import.sql")),
    (13, include_str!("../migrations/0013_server_actions.sql")),
    (14, include_str!("../migrations/0014_archive_flags.sql")),
    (15, include_str!("../migrations/0015_retention.sql")),
    (16, include_str!("../migrations/0016_folder_roles.sql")),
    (
        17,
        include_str!("../migrations/0017_stars_pop3_counter.sql"),
    ),
    (18, include_str!("../migrations/0018_sync.sql")),
];

/// Versão mais nova que este programa conhece.
pub const LATEST: i64 = 18;

pub fn apply(conn: &Connection) -> Result<(), CoreError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
             version    INTEGER PRIMARY KEY,
             applied_at INTEGER NOT NULL
         )",
    )
    .map_err(db_err)?;
    for (version, sql) in MIGRATIONS {
        let done: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = ?1)",
                [version],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        if done {
            continue;
        }
        let tx = conn.unchecked_transaction().map_err(db_err)?;
        tx.execute_batch(sql).map_err(db_err)?;
        tx.execute(
            "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, unixepoch())",
            [version],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
    }
    Ok(())
}

pub fn current_version(conn: &Connection) -> Result<i64, CoreError> {
    conn.query_row(
        "SELECT coalesce(max(version), 0) FROM schema_migrations",
        [],
        |r| r.get(0),
    )
    .map_err(db_err)
}
