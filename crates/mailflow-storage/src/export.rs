//! Escolha de mensagens para exportar em `.eml` e para trazer de volta de um
//! backup (ADR 0023). Só leitura.

use mailflow_core::CoreError;
use rusqlite::{params, types::Value};
use serde::{Deserialize, Serialize};

use crate::{Store, db_err};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum ExportScope {
    Message(i64),
    Conversation(i64),
    /// Pasta do MailFlow.
    Folder(i64),
    Account(i64),
    All,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportRow {
    pub eml_id: String,
    pub size: u64,
    /// `AAAA-MM-DD HH:MM`, na hora local.
    pub date: String,
    pub account: String,
    pub from: String,
    pub subject: String,
    pub sha256: String,
}

/// Conta dentro de um ponto de restauração.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SavedAccount {
    pub id: i64,
    /// Conta de e-mail de origem, para achar a mesma no perfil em uso.
    #[serde(skip)]
    pub mail_id: String,
    pub name: String,
    pub address: String,
    pub messages: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SavedConversation {
    pub id: i64,
    pub title: String,
    pub participants: String,
    pub last_at: i64,
    pub messages: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedMessage {
    pub sha256: String,
    pub in_sent: bool,
}

impl Store {
    /// Mensagens com `.eml`, da mais antiga à mais nova. Conversas em Spam ou
    /// Lixeira só entram quando pedidas uma a uma.
    pub fn export_rows(&self, scope: ExportScope) -> Result<Vec<ExportRow>, CoreError> {
        let (filter, id) = match scope {
            ExportScope::Message(id) => ("m.id = ?1", Some(id)),
            ExportScope::Conversation(id) => ("m.conversation_id = ?1", Some(id)),
            ExportScope::Folder(id) => ("c.folder_id = ?1 AND c.hidden = 0", Some(id)),
            ExportScope::Account(id) => ("m.account_id = ?1 AND c.hidden = 0", Some(id)),
            ExportScope::All => ("?1 IS NULL AND c.hidden = 0", None),
        };
        let mut st = self
            .conn
            .prepare(&format!(
                "SELECT e.id, e.size, strftime('%Y-%m-%d %H:%M', m.sent_at, 'unixepoch', 'localtime'),
                        a.address, coalesce(mm.from_addr, ''), coalesce(mm.subject, ''), e.sha256
                   FROM messages m
                   JOIN conversations c ON c.id = m.conversation_id
                   JOIN accounts a ON a.id = m.account_id
                   JOIN eml_objects e ON e.id = m.eml_id
                   LEFT JOIN mail_messages mm ON mm.eml_id = e.id
                  WHERE {filter} ORDER BY m.sent_at, m.id"
            ))
            .map_err(db_err)?;
        st.query_map([id.map_or(Value::Null, Value::Integer)], |r| {
            Ok(ExportRow {
                eml_id: r.get(0)?,
                size: r.get::<_, i64>(1)? as u64,
                date: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                account: r.get(3)?,
                from: r.get(4)?,
                subject: r.get(5)?,
                sha256: r.get(6)?,
            })
        })
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)
    }

    pub fn saved_accounts(&self) -> Result<Vec<SavedAccount>, CoreError> {
        let mut st = self
            .conn
            .prepare(
                "SELECT a.id, a.mail_account_id, a.name, a.address, count(*)
                   FROM accounts a JOIN messages m ON m.account_id = a.id AND m.eml_id IS NOT NULL
                   JOIN conversations c ON c.id = m.conversation_id AND c.hidden = 0
                  WHERE a.mail_account_id IS NOT NULL
                  GROUP BY a.id ORDER BY a.id",
            )
            .map_err(db_err)?;
        st.query_map([], |r| {
            Ok(SavedAccount {
                id: r.get(0)?,
                mail_id: r.get(1)?,
                name: r.get(2)?,
                address: r.get(3)?,
                messages: r.get(4)?,
            })
        })
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)
    }

    /// Conversas da conta com `text` no título ou nos participantes; as mais
    /// recentes primeiro.
    pub fn saved_conversations(
        &self,
        account: i64,
        text: &str,
        limit: u32,
    ) -> Result<Vec<SavedConversation>, CoreError> {
        let mut st = self
            .conn
            .prepare(
                "SELECT c.id, c.title, c.participants, c.last_at,
                        (SELECT count(*) FROM messages m WHERE m.conversation_id = c.id AND m.eml_id IS NOT NULL)
                   FROM conversations c
                  WHERE c.account_id = ?1 AND c.hidden = 0
                    AND EXISTS (SELECT 1 FROM messages m WHERE m.conversation_id = c.id AND m.eml_id IS NOT NULL)
                    AND (instr(lower(c.title), lower(?2)) > 0 OR instr(lower(c.participants), lower(?2)) > 0)
                  ORDER BY c.last_at DESC, c.id DESC LIMIT ?3",
            )
            .map_err(db_err)?;
        st.query_map(params![account, text.trim(), limit], |r| {
            Ok(SavedConversation {
                id: r.get(0)?,
                title: r.get(1)?,
                participants: r.get(2)?,
                last_at: r.get(3)?,
                messages: r.get(4)?,
            })
        })
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)
    }

    pub fn saved_messages(
        &self,
        account: i64,
        conversation: Option<i64>,
    ) -> Result<Vec<SavedMessage>, CoreError> {
        let mut st = self
            .conn
            .prepare(
                "SELECT e.sha256, m.is_sent FROM messages m
                   JOIN conversations c ON c.id = m.conversation_id
                   JOIN eml_objects e ON e.id = m.eml_id
                  WHERE m.account_id = ?1 AND c.hidden = 0 AND (?2 IS NULL OR c.id = ?2)
                  ORDER BY m.sent_at",
            )
            .map_err(db_err)?;
        st.query_map(params![account, conversation], |r| {
            Ok(SavedMessage {
                sha256: r.get(0)?,
                in_sent: r.get(1)?,
            })
        })
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)
    }
}
