//! Repositório das contas reais (Fase 2): contas, pastas remotas, localização
//! IMAP/POP3, resumo de cabeçalhos e fila de envio. Ver migrations/0003.
//!
//! Nada aqui remove `.eml` nem localizações: o que sumiu do servidor vira
//! `remote_state = 'gone'`.

use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use mailflow_core::CoreError;
use mailflow_core::account::{AccountSettings, MailAccount};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{Store, db_err};

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// O SQLite só tem inteiro com sinal: o u64 do Gmail é guardado bit a bit.
fn gm_to_sql(v: u64) -> i64 {
    v as i64
}

fn json_err(_: serde_json::Error) -> CoreError {
    CoreError::Storage("configuração de conta ilegível".into())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccountRow {
    pub account: MailAccount,
    pub last_sync_at: Option<i64>,
    pub last_error: Option<String>,
    pub pop3_uidl_reliable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MailboxRow {
    pub id: i64,
    pub name: String,
    pub delimiter: Option<String>,
    pub role: Option<String>,
    /// Papel indicado pelo usuário (ADR 0025).
    pub user_role: Option<String>,
    pub selectable: bool,
    pub sync_enabled: bool,
    pub uid_validity: Option<u32>,
    pub uid_next: Option<u32>,
    /// Versão das marcas já trazida (CONDSTORE).
    pub modseq: Option<u64>,
    pub present: bool,
    pub last_sync_at: Option<i64>,
}

/// Pasta como o servidor listou (independente do crate de protocolo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailboxListing {
    pub name: String,
    pub delimiter: Option<String>,
    pub role: Option<String>,
    pub selectable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SummaryRow {
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub subject: Option<String>,
    pub from_addr: Option<String>,
    pub from_name: Option<String>,
    pub sent_date: Option<i64>,
    pub has_attachments: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredEnvelope {
    pub from: String,
    pub to: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutgoingState {
    Queued,
    Sending,
    Accepted,
    Failed,
    Uncertain,
    Cancelled,
}

impl OutgoingState {
    pub fn as_str(self) -> &'static str {
        match self {
            OutgoingState::Queued => "queued",
            OutgoingState::Sending => "sending",
            OutgoingState::Accepted => "accepted",
            OutgoingState::Failed => "failed",
            OutgoingState::Uncertain => "uncertain",
            OutgoingState::Cancelled => "cancelled",
        }
    }

    fn parse(s: &str) -> OutgoingState {
        match s {
            "queued" => OutgoingState::Queued,
            "sending" => OutgoingState::Sending,
            "accepted" => OutgoingState::Accepted,
            "failed" => OutgoingState::Failed,
            "cancelled" => OutgoingState::Cancelled,
            // Valor desconhecido nunca volta a ser enviado sozinho.
            _ => OutgoingState::Uncertain,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SentCopyState {
    Pending,
    Done,
    Skipped,
    Failed,
}

impl SentCopyState {
    pub fn as_str(self) -> &'static str {
        match self {
            SentCopyState::Pending => "pending",
            SentCopyState::Done => "done",
            SentCopyState::Skipped => "skipped",
            SentCopyState::Failed => "failed",
        }
    }

    fn parse(s: &str) -> Option<SentCopyState> {
        Some(match s {
            "pending" => SentCopyState::Pending,
            "done" => SentCopyState::Done,
            "skipped" => SentCopyState::Skipped,
            "failed" => SentCopyState::Failed,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutgoingRow {
    pub id: String,
    pub account_id: String,
    pub eml_id: String,
    #[serde(skip)]
    pub envelope: StoredEnvelope,
    pub recipients: usize,
    pub state: OutgoingState,
    pub attempts: u32,
    pub next_attempt_at: Option<i64>,
    pub last_error: Option<String>,
    pub last_code: Option<u16>,
    pub sent_copy: Option<SentCopyState>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct AccountCounts {
    pub messages: u64,
    pub mailboxes: u64,
    pub queued: u64,
    pub uncertain: u64,
    pub failed: u64,
}

/// Linha crua de `mail_accounts`: id, settings_json, enabled, created_at,
/// last_sync_at, last_error, pop3_uidl_reliable.
type RawAccount = (String, String, bool, i64, Option<i64>, Option<String>, bool);

const OUTGOING_COLS: &str =
    "id, account_id, eml_id, envelope_json, state, attempts, next_attempt_at,
     last_error, last_code, sent_copy, created_at, updated_at";

fn outgoing_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(OutgoingRow, String)> {
    let env_json: String = r.get(3)?;
    let state: String = r.get(4)?;
    let copy: Option<String> = r.get(9)?;
    Ok((
        OutgoingRow {
            id: r.get(0)?,
            account_id: r.get(1)?,
            eml_id: r.get(2)?,
            envelope: StoredEnvelope {
                from: String::new(),
                to: Vec::new(),
            },
            recipients: 0,
            state: OutgoingState::parse(&state),
            attempts: r.get(5)?,
            next_attempt_at: r.get(6)?,
            last_error: r.get(7)?,
            last_code: r.get(8)?,
            sent_copy: copy.as_deref().and_then(SentCopyState::parse),
            created_at: r.get(10)?,
            updated_at: r.get(11)?,
        },
        env_json,
    ))
}

fn finish_outgoing((mut row, env): (OutgoingRow, String)) -> Result<OutgoingRow, CoreError> {
    row.envelope = serde_json::from_str(&env).map_err(json_err)?;
    row.recipients = row.envelope.to.len();
    Ok(row)
}

impl Store {
    // ---------- contas ----------

    pub fn mail_account_insert(&self, a: &MailAccount) -> Result<(), CoreError> {
        let json = serde_json::to_string(&a.settings).map_err(json_err)?;
        self.conn
            .execute(
                "INSERT INTO mail_accounts(id, settings_json, enabled, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![a.id, json, a.enabled, a.created_at],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn mail_account_update(&self, id: &str, s: &AccountSettings) -> Result<(), CoreError> {
        let json = serde_json::to_string(s).map_err(json_err)?;
        let n = self
            .conn
            .execute(
                "UPDATE mail_accounts SET settings_json = ?2 WHERE id = ?1 AND removed_at IS NULL",
                params![id, json],
            )
            .map_err(db_err)?;
        if n == 0 {
            return Err(CoreError::NotFound);
        }
        Ok(())
    }

    /// Desconecta a conta. Mensagens locais e índice continuam guardados.
    pub fn mail_account_remove(&self, id: &str) -> Result<(), CoreError> {
        let n = self
            .conn
            .execute(
                "UPDATE mail_accounts SET removed_at = ?2, enabled = 0, retention_days = NULL WHERE id = ?1 AND removed_at IS NULL",
                params![id, now()],
            )
            .map_err(db_err)?;
        if n == 0 {
            return Err(CoreError::NotFound);
        }
        Ok(())
    }

    fn account_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawAccount> {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
            r.get(6)?,
        ))
    }

    fn to_account_row(
        (id, json, enabled, created_at, last_sync_at, last_error, reliable): RawAccount,
    ) -> Result<AccountRow, CoreError> {
        Ok(AccountRow {
            account: MailAccount {
                id,
                settings: serde_json::from_str(&json).map_err(json_err)?,
                enabled,
                created_at,
            },
            last_sync_at,
            last_error,
            pop3_uidl_reliable: reliable,
        })
    }

    pub fn mail_accounts(&self) -> Result<Vec<AccountRow>, CoreError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, settings_json, enabled, created_at, last_sync_at, last_error, pop3_uidl_reliable
                 FROM mail_accounts WHERE removed_at IS NULL AND local = 0 ORDER BY created_at, id",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], Self::account_from_row)
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        rows.into_iter().map(Self::to_account_row).collect()
    }

    pub fn mail_account(&self, id: &str) -> Result<AccountRow, CoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, settings_json, enabled, created_at, last_sync_at, last_error, pop3_uidl_reliable
                 FROM mail_accounts WHERE id = ?1 AND removed_at IS NULL",
                [id],
                Self::account_from_row,
            )
            .optional()
            .map_err(db_err)?
            .ok_or(CoreError::NotFound)?;
        Self::to_account_row(row)
    }

    /// Resultado da última sincronização: `error` é um código estável.
    pub fn mail_account_sync_result(&self, id: &str, error: Option<&str>) -> Result<(), CoreError> {
        self.conn
            .execute(
                "UPDATE mail_accounts
                 SET last_error = ?2,
                     last_sync_at = CASE WHEN ?2 IS NULL THEN ?3 ELSE last_sync_at END
                 WHERE id = ?1",
                params![id, error, now()],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn mail_account_mark_uidl_unreliable(&self, id: &str) -> Result<(), CoreError> {
        self.conn
            .execute(
                "UPDATE mail_accounts SET pop3_uidl_reliable = 0 WHERE id = ?1",
                [id],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn mail_account_counts(&self, id: &str) -> Result<AccountCounts, CoreError> {
        self.conn
            .query_row(
                "SELECT
                   (SELECT count(*) FROM mail_messages WHERE account_id = ?1),
                   (SELECT count(*) FROM mailboxes WHERE account_id = ?1 AND present = 1),
                   (SELECT count(*) FROM outgoing_queue WHERE account_id = ?1 AND state IN ('queued', 'sending')),
                   (SELECT count(*) FROM outgoing_queue WHERE account_id = ?1 AND state = 'uncertain'),
                   (SELECT count(*) FROM outgoing_queue WHERE account_id = ?1 AND state = 'failed')",
                [id],
                |r| {
                    Ok(AccountCounts {
                        messages: r.get::<_, i64>(0)? as u64,
                        mailboxes: r.get::<_, i64>(1)? as u64,
                        queued: r.get::<_, i64>(2)? as u64,
                        uncertain: r.get::<_, i64>(3)? as u64,
                        failed: r.get::<_, i64>(4)? as u64,
                    })
                },
            )
            .map_err(db_err)
    }

    // ---------- pastas ----------

    /// Atualiza a lista de pastas. As que sumiram ficam com `present = 0`.
    pub fn mailboxes_sync_listing(
        &mut self,
        account: &str,
        listing: &[MailboxListing],
    ) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        tx.execute(
            "UPDATE mailboxes SET present = 0 WHERE account_id = ?1",
            [account],
        )
        .map_err(db_err)?;
        for m in listing {
            tx.execute(
                "INSERT INTO mailboxes(account_id, name, delimiter, role, selectable, present)
                 VALUES (?1, ?2, ?3, ?4, ?5, 1)
                 ON CONFLICT(account_id, name) DO UPDATE SET
                   delimiter = excluded.delimiter, role = excluded.role,
                   selectable = excluded.selectable, present = 1",
                params![account, m.name, m.delimiter, m.role, m.selectable],
            )
            .map_err(db_err)?;
        }
        crate::stored::apply_user_roles(&tx, account)?;
        tx.commit().map_err(db_err)
    }

    pub fn mailboxes(&self, account: &str) -> Result<Vec<MailboxRow>, CoreError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, delimiter, role, selectable, sync_enabled, uid_validity, uid_next,
                        present, last_sync_at, modseq, user_role
                 FROM mailboxes WHERE account_id = ?1 ORDER BY name",
            )
            .map_err(db_err)?;
        stmt.query_map([account], |r| {
            Ok(MailboxRow {
                id: r.get(0)?,
                name: r.get(1)?,
                delimiter: r.get(2)?,
                role: r.get(3)?,
                selectable: r.get(4)?,
                sync_enabled: r.get(5)?,
                uid_validity: r.get(6)?,
                uid_next: r.get(7)?,
                present: r.get(8)?,
                last_sync_at: r.get(9)?,
                modseq: r.get::<_, Option<i64>>(10)?.map(|m| m as u64),
                user_role: r.get(11)?,
            })
        })
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)
    }

    pub fn mailbox_set_state(
        &self,
        id: i64,
        uid_validity: u32,
        uid_next: Option<u32>,
    ) -> Result<(), CoreError> {
        self.conn
            .execute(
                "UPDATE mailboxes SET uid_validity = ?2, uid_next = ?3, last_sync_at = ?4 WHERE id = ?1",
                params![id, uid_validity, uid_next, now()],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn mailbox_set_modseq(&self, id: i64, modseq: u64) -> Result<(), CoreError> {
        self.conn
            .execute(
                "UPDATE mailboxes SET modseq = ?2 WHERE id = ?1",
                params![id, modseq as i64],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// Grava as marcas que o servidor informou. Devolve quantas mensagens
    /// mudaram. `whole_message`: no Gmail a marca vale para todos os
    /// marcadores. O que o usuário mudou aqui e ainda não foi enviado vence.
    pub fn flags_apply(
        &mut self,
        mailbox_id: i64,
        uid_validity: u32,
        flags: &[(u32, u8)],
        whole_message: bool,
    ) -> Result<u32, CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        let mut changed = 0;
        {
            let mut set = tx
                .prepare(
                    "UPDATE message_locations SET flags = ?4
                      WHERE eml_id = (SELECT eml_id FROM message_locations
                                       WHERE mailbox_id = ?1 AND uid_validity = ?2 AND uid = ?3)
                        AND flags <> ?4
                        AND (?5 OR remote_state = 'gone'
                             OR (mailbox_id = ?1 AND uid_validity = ?2 AND uid = ?3))
                        AND NOT EXISTS (SELECT 1 FROM server_actions s
                                         WHERE s.eml_id = message_locations.eml_id AND s.op <> 'move'
                                           AND s.state IN ('pending', 'running'))",
                )
                .map_err(db_err)?;
            for (uid, f) in flags {
                let n = set
                    .execute(params![mailbox_id, uid_validity, uid, f, whole_message])
                    .map_err(db_err)?;
                changed += u32::from(n > 0);
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(changed)
    }

    // ---------- localização IMAP ----------

    /// Quantas mensagens guardadas desta pasta continuam no servidor.
    pub fn locations_present(&self, mailbox_id: i64, uid_validity: u32) -> Result<u32, CoreError> {
        self.conn
            .prepare_cached(
                "SELECT count(*) FROM message_locations
                 WHERE mailbox_id = ?1 AND uid_validity = ?2 AND remote_state = 'present'",
            )
            .map_err(db_err)?
            .query_row(params![mailbox_id, uid_validity], |r| r.get(0))
            .map_err(db_err)
    }

    /// UIDs já guardados sob esta UIDVALIDITY (presentes ou não).
    pub fn known_uids(
        &self,
        mailbox_id: i64,
        uid_validity: u32,
    ) -> Result<HashSet<u32>, CoreError> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT uid FROM message_locations WHERE mailbox_id = ?1 AND uid_validity = ?2",
            )
            .map_err(db_err)?;
        stmt.query_map(params![mailbox_id, uid_validity], |r| r.get(0))
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)
    }

    /// Registra onde a mensagem está. Repetir é inofensivo.
    #[allow(clippy::too_many_arguments)]
    pub fn location_insert(
        &self,
        mailbox_id: i64,
        uid_validity: u32,
        uid: u32,
        eml_id: &str,
        flags: u8,
        internal_date: Option<i64>,
        gm_msgid: Option<u64>,
    ) -> Result<bool, CoreError> {
        let n = self
            .conn
            .execute(
                "INSERT OR IGNORE INTO message_locations
                   (mailbox_id, uid_validity, uid, eml_id, flags, internal_date, first_seen_at, gm_msgid)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    mailbox_id,
                    uid_validity,
                    uid,
                    eml_id,
                    flags,
                    internal_date,
                    now(),
                    gm_msgid.map(gm_to_sql)
                ],
            )
            .map_err(db_err)?;
        Ok(n == 1)
    }

    /// UIDs presentes desta pasta ainda sem X-GM-MSGID (preenchimento posterior).
    pub fn locations_missing_gm(
        &self,
        mailbox_id: i64,
        uid_validity: u32,
    ) -> Result<Vec<u32>, CoreError> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT uid FROM message_locations
                 WHERE mailbox_id = ?1 AND uid_validity = ?2
                   AND gm_msgid IS NULL AND remote_state = 'present'
                 ORDER BY uid",
            )
            .map_err(db_err)?;
        stmt.query_map(params![mailbox_id, uid_validity], |r| r.get(0))
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)
    }

    /// Grava o X-GM-MSGID de localizações já conhecidas. Devolve quantas mudaram.
    pub fn locations_set_gm(
        &mut self,
        mailbox_id: i64,
        uid_validity: u32,
        ids: &[(u32, u64)],
    ) -> Result<u32, CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        let mut n = 0;
        {
            let mut set = tx
                .prepare(
                    "UPDATE message_locations SET gm_msgid = ?4
                     WHERE mailbox_id = ?1 AND uid_validity = ?2 AND uid = ?3 AND gm_msgid IS NULL",
                )
                .map_err(db_err)?;
            for (uid, gm) in ids {
                n += set
                    .execute(params![mailbox_id, uid_validity, uid, gm_to_sql(*gm)])
                    .map_err(db_err)? as u32;
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(n)
    }

    /// `.eml` íntegro já guardado para este X-GM-MSGID na conta: (id, tamanho).
    pub fn eml_by_gm(
        &self,
        account_id: &str,
        gm_msgid: u64,
    ) -> Result<Option<(String, u64)>, CoreError> {
        self.conn
            .query_row(
                "SELECT e.id, e.size FROM message_locations l
                   JOIN mailboxes m ON m.id = l.mailbox_id
                   JOIN eml_objects e ON e.id = l.eml_id
                 WHERE l.gm_msgid = ?2 AND m.account_id = ?1 AND e.availability = 'complete'
                 LIMIT 1",
                params![account_id, gm_to_sql(gm_msgid)],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64)),
            )
            .optional()
            .map_err(db_err)
    }

    /// Marca como `gone` o que não está em `present` (e de volta como
    /// `present` o que reapareceu). Devolve quantos viraram `gone`.
    pub fn locations_reconcile(
        &mut self,
        mailbox_id: i64,
        uid_validity: u32,
        present: &HashSet<u32>,
    ) -> Result<u32, CoreError> {
        let known = self.known_uids(mailbox_id, uid_validity)?;
        let tx = self.conn.transaction().map_err(db_err)?;
        let mut gone = 0;
        {
            let mut set = tx
                .prepare(
                    "UPDATE message_locations SET remote_state = ?4
                     WHERE mailbox_id = ?1 AND uid_validity = ?2 AND uid = ?3 AND remote_state <> ?4",
                )
                .map_err(db_err)?;
            for uid in &known {
                let state = if present.contains(uid) {
                    "present"
                } else {
                    "gone"
                };
                let n = set
                    .execute(params![mailbox_id, uid_validity, uid, state])
                    .map_err(db_err)?;
                if n == 1 && state == "gone" {
                    gone += 1;
                }
            }
        }
        // Mudança de UIDVALIDITY: as linhas antigas deixam de existir no servidor.
        let old = tx
            .execute(
                "UPDATE message_locations SET remote_state = 'gone'
                 WHERE mailbox_id = ?1 AND uid_validity <> ?2 AND remote_state = 'present'",
                params![mailbox_id, uid_validity],
            )
            .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(gone + old as u32)
    }

    // ---------- POP3 ----------

    pub fn pop3_known(&self, account: &str) -> Result<HashSet<String>, CoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT uidl FROM pop3_messages WHERE account_id = ?1")
            .map_err(db_err)?;
        stmt.query_map([account], |r| r.get(0))
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)
    }

    pub fn pop3_insert(&self, account: &str, uidl: &str, eml_id: &str) -> Result<bool, CoreError> {
        let n = self
            .conn
            .execute(
                "INSERT OR IGNORE INTO pop3_messages(account_id, uidl, eml_id, first_seen_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![account, uidl, eml_id, now()],
            )
            .map_err(db_err)?;
        Ok(n == 1)
    }

    pub fn pop3_reconcile(
        &mut self,
        account: &str,
        present: &HashSet<String>,
    ) -> Result<u32, CoreError> {
        let known = self.pop3_known(account)?;
        let tx = self.conn.transaction().map_err(db_err)?;
        let mut gone = 0;
        {
            let mut set = tx
                .prepare(
                    "UPDATE pop3_messages SET remote_state = ?3
                     WHERE account_id = ?1 AND uidl = ?2 AND remote_state <> ?3",
                )
                .map_err(db_err)?;
            for u in &known {
                let state = if present.contains(u) {
                    "present"
                } else {
                    "gone"
                };
                if set.execute(params![account, u, state]).map_err(db_err)? == 1 && state == "gone"
                {
                    gone += 1;
                }
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(gone)
    }

    // ---------- resumo ----------

    pub fn mail_message_upsert(
        &self,
        eml_id: &str,
        account: &str,
        s: &SummaryRow,
    ) -> Result<(), CoreError> {
        self.conn
            .execute(
                "INSERT INTO mail_messages(eml_id, account_id, message_id, in_reply_to, subject,
                                           from_addr, from_name, sent_date, has_attachments, summarized_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT(eml_id) DO NOTHING",
                params![
                    eml_id,
                    account,
                    s.message_id,
                    s.in_reply_to,
                    s.subject,
                    s.from_addr,
                    s.from_name,
                    s.sent_date,
                    s.has_attachments,
                    now()
                ],
            )
            .map_err(db_err)?;
        Ok(())
    }

    // ---------- fila de envio ----------

    pub fn outgoing_insert(
        &self,
        id: &str,
        account: &str,
        eml_id: &str,
        env: &StoredEnvelope,
        sent_copy: SentCopyState,
    ) -> Result<(), CoreError> {
        let json = serde_json::to_string(env).map_err(json_err)?;
        let t = now();
        self.conn
            .execute(
                "INSERT INTO outgoing_queue(id, account_id, eml_id, envelope_json, state, sent_copy,
                                            next_attempt_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'queued', ?5, ?6, ?6, ?6)",
                params![id, account, eml_id, json, sent_copy.as_str(), t],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn outgoing_get(&self, id: &str) -> Result<OutgoingRow, CoreError> {
        let row = self
            .conn
            .query_row(
                &format!("SELECT {OUTGOING_COLS} FROM outgoing_queue WHERE id = ?1"),
                [id],
                outgoing_from_row,
            )
            .optional()
            .map_err(db_err)?
            .ok_or(CoreError::NotFound)?;
        finish_outgoing(row)
    }

    pub fn outgoing_list(&self, account: &str, limit: u32) -> Result<Vec<OutgoingRow>, CoreError> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT {OUTGOING_COLS} FROM outgoing_queue WHERE account_id = ?1
                 ORDER BY created_at DESC, id LIMIT ?2"
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![account, limit.min(500)], outgoing_from_row)
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        rows.into_iter().map(finish_outgoing).collect()
    }

    /// Itens prontos para tentar agora.
    pub fn outgoing_due(&self, account: &str, at: i64) -> Result<Vec<OutgoingRow>, CoreError> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT {OUTGOING_COLS} FROM outgoing_queue
                 WHERE account_id = ?1 AND state = 'queued' AND coalesce(next_attempt_at, 0) <= ?2
                 ORDER BY created_at, id"
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![account, at], outgoing_from_row)
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        rows.into_iter().map(finish_outgoing).collect()
    }

    /// Passa para `sending` só se ainda estiver `queued` (evita envio duplo
    /// por duas tarefas). Devolve falso se outro já pegou.
    pub fn outgoing_claim(&self, id: &str) -> Result<bool, CoreError> {
        let n = self
            .conn
            .execute(
                "UPDATE outgoing_queue SET state = 'sending', attempts = attempts + 1, updated_at = ?2
                 WHERE id = ?1 AND state = 'queued'",
                params![id, now()],
            )
            .map_err(db_err)?;
        Ok(n == 1)
    }

    pub fn outgoing_finish(
        &self,
        id: &str,
        state: OutgoingState,
        error: Option<&str>,
        code: Option<u16>,
        next_attempt_at: Option<i64>,
    ) -> Result<(), CoreError> {
        self.conn
            .execute(
                "UPDATE outgoing_queue
                 SET state = ?2, last_error = ?3, last_code = ?4, next_attempt_at = ?5, updated_at = ?6
                 WHERE id = ?1",
                params![id, state.as_str(), error, code, next_attempt_at, now()],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn outgoing_set_sent_copy(&self, id: &str, s: SentCopyState) -> Result<(), CoreError> {
        self.conn
            .execute(
                "UPDATE outgoing_queue SET sent_copy = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, s.as_str(), now()],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// Decisão explícita do usuário sobre um item incerto ou com falha:
    /// tentar de novo (`requeue = true`) ou cancelar.
    pub fn outgoing_user_decision(&self, id: &str, requeue: bool) -> Result<(), CoreError> {
        let (state, next) = if requeue {
            ("queued", Some(now()))
        } else {
            ("cancelled", None)
        };
        let n = self
            .conn
            .execute(
                "UPDATE outgoing_queue SET state = ?2, next_attempt_at = ?3, updated_at = ?4
                 WHERE id = ?1 AND state IN ('uncertain', 'failed', 'queued')",
                params![id, state, next, now()],
            )
            .map_err(db_err)?;
        if n == 0 {
            return Err(CoreError::NotFound);
        }
        Ok(())
    }

    /// No início do app: o que estava `sending` pode ou não ter sido aceito.
    pub fn outgoing_recover(&self) -> Result<u32, CoreError> {
        let n = self
            .conn
            .execute(
                "UPDATE outgoing_queue SET state = 'uncertain', last_error = 'interrupted', updated_at = ?1
                 WHERE state = 'sending'",
                [now()],
            )
            .map_err(db_err)?;
        Ok(n as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eml::no_faults;
    use mailflow_core::account::*;

    fn account(id: &str) -> MailAccount {
        let server = |h: &str| ServerConfig {
            host: h.into(),
            port: 993,
            security: Security::Tls,
            username: "u@example.org".into(),
            trust: TlsTrust::Platform,
        };
        MailAccount {
            id: id.into(),
            settings: AccountSettings {
                display_name: "Teste".into(),
                email: "u@example.org".into(),
                incoming_protocol: IncomingProtocol::Imap,
                incoming: server("imap.example.org"),
                smtp: server("smtp.example.org"),
                sent_copy: SentCopy::Append,
                signature: String::new(),
                signature_html: String::new(),
            },
            enabled: true,
            created_at: 1,
        }
    }

    const ACC: &str = "6f1c1f0e-1111-4111-8111-111111111111";

    fn setup() -> (Store, tempdir::Dir, String) {
        let mut store = Store::open_in_memory().unwrap();
        store.mail_account_insert(&account(ACC)).unwrap();
        let dir = tempdir::Dir::new();
        let e = store
            .eml_persist(
                dir.path(),
                ACC,
                &mut "Subject: x\r\n\r\nolá\r\n".as_bytes(),
                &no_faults,
            )
            .unwrap();
        (store, dir, e.id)
    }

    mod tempdir {
        pub struct Dir(std::path::PathBuf);
        impl Dir {
            pub fn new() -> Dir {
                let p = std::env::temp_dir().join(format!("mf-mail-{}", uuid::Uuid::new_v4()));
                std::fs::create_dir_all(&p).unwrap();
                Dir(p)
            }
            pub fn path(&self) -> &std::path::Path {
                &self.0
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn accounts_roundtrip_and_remove_keeps_data() {
        let (store, _d, eml) = setup();
        let list = store.mail_accounts().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].account, account(ACC));
        store.mail_account_sync_result(ACC, Some("auth")).unwrap();
        assert_eq!(
            store.mail_account(ACC).unwrap().last_error.as_deref(),
            Some("auth")
        );
        store.mail_account_sync_result(ACC, None).unwrap();
        assert!(store.mail_account(ACC).unwrap().last_sync_at.is_some());

        store.mail_account_remove(ACC).unwrap();
        assert!(store.mail_accounts().unwrap().is_empty());
        assert!(matches!(store.mail_account(ACC), Err(CoreError::NotFound)));
        // O .eml continua registrado.
        assert_eq!(store.eml_stats().unwrap().complete, 1);
        let _ = eml;
    }

    #[test]
    fn chosen_folder_survives_listing_and_yields_to_the_server() {
        let (mut store, _d, _) = setup();
        let list = |trash: Option<&str>| {
            ["INBOX", "Apagadas", "Trash"].map(|n| MailboxListing {
                name: n.into(),
                delimiter: Some("/".into()),
                role: match n {
                    "INBOX" => Some("inbox".into()),
                    n if Some(n) == trash => Some("trash".into()),
                    _ => None,
                },
                selectable: true,
            })
        };
        let role = |s: &Store, n: &str| {
            let all = s.mailboxes(ACC).unwrap();
            let m = all.into_iter().find(|m| m.name == n).unwrap();
            (m.id, m.role)
        };
        store.mailboxes_sync_listing(ACC, &list(None)).unwrap();
        let (id, none) = role(&store, "Apagadas");
        assert_eq!(none, None);
        store.mailbox_set_role(ACC, "trash", Some(id)).unwrap();
        store.mailboxes_sync_listing(ACC, &list(None)).unwrap();
        assert_eq!(role(&store, "Apagadas").1.as_deref(), Some("trash"));

        // O servidor passou a informar: vale o que ele diz, e só uma pasta.
        store
            .mailboxes_sync_listing(ACC, &list(Some("Trash")))
            .unwrap();
        assert_eq!(role(&store, "Apagadas").1, None);
        assert_eq!(role(&store, "Trash").1.as_deref(), Some("trash"));
        assert!(store.mailbox_set_role(ACC, "trash", Some(id)).is_err());
        assert_eq!(role(&store, "Trash").1.as_deref(), Some("trash"));

        // Deixou de informar e o usuário desfez a indicação.
        store.mailboxes_sync_listing(ACC, &list(None)).unwrap();
        assert_eq!(role(&store, "Apagadas").1.as_deref(), Some("trash"));
        store.mailbox_set_role(ACC, "trash", None).unwrap();
        store.mailboxes_sync_listing(ACC, &list(None)).unwrap();
        assert_eq!(role(&store, "Apagadas").1, None);
        assert!(store.mailbox_set_role(ACC, "inbox", Some(id)).is_err());
    }

    #[test]
    fn gmail_ids_link_only_to_intact_eml_of_the_same_account() {
        let (mut store, dir, eml) = setup();
        let listing = |name: &str, role: &str| MailboxListing {
            name: name.into(),
            delimiter: Some("/".into()),
            role: Some(role.into()),
            selectable: true,
        };
        store
            .mailboxes_sync_listing(
                ACC,
                &[
                    listing("INBOX", "inbox"),
                    listing("[Gmail]/All Mail", "all"),
                ],
            )
            .unwrap();
        let inbox = store
            .mailboxes(ACC)
            .unwrap()
            .into_iter()
            .find(|m| m.name == "INBOX")
            .unwrap();
        // Valor acima de i64::MAX: precisa voltar igual (gravado bit a bit).
        let big = u64::MAX - 5;
        store
            .location_insert(inbox.id, 7, 1, &eml, 0, None, None)
            .unwrap();
        store
            .location_insert(inbox.id, 7, 2, &eml, 0, None, Some(42))
            .unwrap();
        assert_eq!(store.locations_missing_gm(inbox.id, 7).unwrap(), vec![1]);
        assert_eq!(
            store
                .locations_set_gm(inbox.id, 7, &[(1, big), (2, 99)])
                .unwrap(),
            1
        );
        assert!(store.locations_missing_gm(inbox.id, 7).unwrap().is_empty());

        let (id, size) = store.eml_by_gm(ACC, big).unwrap().unwrap();
        assert_eq!(id, eml);
        assert_eq!(size, "Subject: x\r\n\r\nolá\r\n".len() as u64);
        assert_eq!(store.eml_by_gm(ACC, 42).unwrap().unwrap().0, eml);
        // O valor 99 não sobrescreveu o 42 já gravado.
        assert!(store.eml_by_gm(ACC, 99).unwrap().is_none());
        // Outra conta nunca enxerga o id.
        assert!(store.eml_by_gm("outra", big).unwrap().is_none());
        // Arquivo marcado como ausente: não serve de base para ligar.
        store
            .conn
            .execute("UPDATE eml_objects SET availability = 'missing'", [])
            .unwrap();
        assert!(store.eml_by_gm(ACC, big).unwrap().is_none());
        drop(dir);
    }

    #[test]
    fn locations_are_idempotent_and_reconciled_without_deleting() {
        let (mut store, _d, eml) = setup();
        store
            .mailboxes_sync_listing(
                ACC,
                &[MailboxListing {
                    name: "INBOX".into(),
                    delimiter: Some("/".into()),
                    role: Some("inbox".into()),
                    selectable: true,
                }],
            )
            .unwrap();
        let mb = store.mailboxes(ACC).unwrap().remove(0);
        assert!(
            store
                .location_insert(mb.id, 7, 1, &eml, 1, None, None)
                .unwrap()
        );
        assert!(
            !store
                .location_insert(mb.id, 7, 1, &eml, 1, None, None)
                .unwrap()
        );
        assert!(
            store
                .location_insert(mb.id, 7, 2, &eml, 0, None, None)
                .unwrap()
        );
        assert_eq!(store.known_uids(mb.id, 7).unwrap(), HashSet::from([1, 2]));

        assert_eq!(
            store
                .locations_reconcile(mb.id, 7, &HashSet::from([2]))
                .unwrap(),
            1
        );
        // Reapareceu: volta a present, nada foi apagado.
        assert_eq!(
            store
                .locations_reconcile(mb.id, 7, &HashSet::from([1, 2]))
                .unwrap(),
            0
        );
        assert_eq!(store.known_uids(mb.id, 7).unwrap().len(), 2);
        // Nova UIDVALIDITY: antigas viram gone e continuam lá.
        assert_eq!(
            store
                .locations_reconcile(mb.id, 8, &HashSet::new())
                .unwrap(),
            2
        );
        assert_eq!(store.known_uids(mb.id, 7).unwrap().len(), 2);

        // Pasta sumiu do servidor: fica com present = 0.
        store.mailboxes_sync_listing(ACC, &[]).unwrap();
        assert!(!store.mailboxes(ACC).unwrap()[0].present);
    }

    #[test]
    fn outgoing_claim_is_exclusive_and_sending_recovers_as_uncertain() {
        let (store, _d, eml) = setup();
        let env = StoredEnvelope {
            from: "u@example.org".into(),
            to: vec!["v@example.org".into()],
        };
        store
            .outgoing_insert("q1", ACC, &eml, &env, SentCopyState::Pending)
            .unwrap();
        let due = store.outgoing_due(ACC, now()).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].envelope, env);
        assert!(store.outgoing_claim("q1").unwrap());
        assert!(
            !store.outgoing_claim("q1").unwrap(),
            "segunda tarefa não pega"
        );
        assert_eq!(store.outgoing_recover().unwrap(), 1);
        let row = store.outgoing_get("q1").unwrap();
        assert_eq!(row.state, OutgoingState::Uncertain);
        assert_eq!(row.attempts, 1);
        assert!(store.outgoing_due(ACC, now()).unwrap().is_empty());
        // Só decisão explícita tira do incerto.
        store.outgoing_user_decision("q1", true).unwrap();
        assert_eq!(store.outgoing_due(ACC, now()).unwrap().len(), 1);
        assert_eq!(store.mail_account_counts(ACC).unwrap().queued, 1);
    }

    #[test]
    fn eml_read_detects_tampering() {
        let (store, d, eml) = setup();
        assert_eq!(
            store.eml_read(d.path(), &eml).unwrap(),
            b"Subject: x\r\n\r\nol\xc3\xa1\r\n"
        );
        let rel: String = store
            .conn
            .query_row(
                "SELECT rel_path FROM eml_objects WHERE id = ?1",
                [&eml],
                |r| r.get(0),
            )
            .unwrap();
        let path = rel
            .split('/')
            .fold(d.path().to_path_buf(), |p, s| p.join(s));
        std::fs::write(&path, b"outro").unwrap();
        assert!(store.eml_read(d.path(), &eml).is_err());
    }
}
