use mailflow_core::{
    Account, Attachment, Attendee, ConversationFilter, ConversationQuery, ConversationSummary,
    CoreError, Cursor, DatasetInfo, Density, Folder, FolderKind, Invite, InviteResponse,
    MAX_AGENDA_RANGE_SECS, MAX_PAGE, MAX_SEARCH_LEN, MAX_SEARCH_PAGE, MessageItem, Page, SearchHit,
    Settings, Theme, clamp_limit, validate_folder_name,
};
use rusqlite::types::Value;
use rusqlite::{OptionalExtension, Row, params, params_from_iter};

use crate::{Store, db_err};

const CONV_COLS: &str = "id, account_id, title, participants, last_preview, last_at, unread, pinned, \
                         follow_up, has_attachment, folder_id, msg_count";

const INVITE_COLS: &str = "i.id, i.conversation_id, i.message_id, i.title, i.starts_at, i.ends_at, \
                           i.location, i.organizer, i.attendees_json, i.my_response";

fn conv_from_row(r: &Row<'_>) -> rusqlite::Result<ConversationSummary> {
    Ok(ConversationSummary {
        id: r.get(0)?,
        account_id: r.get(1)?,
        title: r.get(2)?,
        participants: r.get(3)?,
        last_preview: r.get(4)?,
        last_at: r.get(5)?,
        unread: r.get(6)?,
        pinned: r.get(7)?,
        follow_up: r.get(8)?,
        has_attachment: r.get(9)?,
        folder_id: r.get(10)?,
        msg_count: r.get(11)?,
    })
}

/// Lê um convite a partir da coluna `base` (as 10 colunas de INVITE_COLS).
fn invite_from_row(r: &Row<'_>, base: usize) -> rusqlite::Result<Option<Invite>> {
    let Some(id) = r.get::<_, Option<i64>>(base)? else {
        return Ok(None);
    };
    let attendees_json: String = r.get(base + 8)?;
    let attendees: Vec<Attendee> = serde_json::from_str(&attendees_json).unwrap_or_default();
    let my: Option<String> = r.get(base + 9)?;
    Ok(Some(Invite {
        id,
        conversation_id: r.get(base + 1)?,
        message_id: r.get(base + 2)?,
        title: r.get(base + 3)?,
        starts_at: r.get(base + 4)?,
        ends_at: r.get(base + 5)?,
        location: r.get(base + 6)?,
        organizer: r.get(base + 7)?,
        attendees,
        my_response: my.as_deref().and_then(InviteResponse::parse),
    }))
}

/// Monta a consulta FTS5 a partir do texto digitado: cada palavra vira um
/// termo entre aspas com prefixo (`"palavra"*`), todos obrigatórios.
/// Operadores do FTS digitados pelo usuário são neutralizados.
pub(crate) fn fts_query(raw: &str) -> Option<String> {
    let terms: Vec<String> = raw
        .split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric())
                .take(40)
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .take(8)
        .map(|w| format!("\"{w}\"*"))
        .collect();
    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" "))
    }
}

/// Trecho curto do corpo em torno da primeira palavra buscada.
fn snippet(body: &str, raw_query: &str) -> String {
    let lower = body.to_lowercase();
    let first = raw_query
        .split_whitespace()
        .map(|w| w.to_lowercase())
        .find_map(|w| lower.find(&w));
    let chars: Vec<char> = body.chars().collect();
    let start_char = match first {
        // Conta caracteres na versão minúscula; o min protege casos raros em que
        // a conversão de caixa muda o número de caracteres.
        Some(byte_idx) => lower[..byte_idx]
            .chars()
            .count()
            .saturating_sub(40)
            .min(chars.len()),
        None => 0,
    };
    let end = (start_char + 140).min(chars.len());
    let mut out: String = chars[start_char..end].iter().collect();
    if start_char > 0 {
        out = format!("…{out}");
    }
    if end < chars.len() {
        out.push('…');
    }
    out
}

impl Store {
    pub fn accounts_list(&self) -> Result<Vec<Account>, CoreError> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id, name, address, color FROM accounts ORDER BY id")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Account {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    address: r.get(2)?,
                    color: r.get(3)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    /// Lista de conversas por atividade recente, paginada por cursor.
    pub fn conversations_list(
        &self,
        q: &ConversationQuery,
    ) -> Result<Page<ConversationSummary>, CoreError> {
        let limit = clamp_limit(q.limit, MAX_PAGE);
        let mut sql = format!("SELECT {CONV_COLS} FROM conversations WHERE 1 = 1");
        let mut args: Vec<Value> = Vec::new();
        match q.filter {
            ConversationFilter::All => {}
            ConversationFilter::Unread => sql.push_str(" AND unread > 0"),
            ConversationFilter::Pinned => sql.push_str(" AND pinned = 1"),
            ConversationFilter::FollowUp => sql.push_str(" AND follow_up = 1"),
            ConversationFilter::Attachment => sql.push_str(" AND has_attachment = 1"),
        }
        match q.mailbox_id {
            None => sql.push_str(" AND hidden = 0"),
            Some(mb) => {
                let role: Option<String> = self
                    .conn
                    .query_row("SELECT role FROM mailboxes WHERE id = ?1", [mb], |r| {
                        r.get(0)
                    })
                    .optional()
                    .map_err(db_err)?
                    .ok_or(CoreError::NotFound)?;
                if role.as_deref() == Some("flagged") {
                    // "Com estrela" é virtual no Gmail (não sincronizada): vale a marca \Flagged.
                    sql.push_str(
                        " AND hidden = 0 AND id IN (SELECT m.conversation_id FROM message_locations l
                           JOIN messages m ON m.eml_id = l.eml_id
                           JOIN mailboxes b ON b.id = l.mailbox_id
                          WHERE b.account_id = (SELECT account_id FROM mailboxes WHERE id = ?)
                            AND (l.flags & 4) = 4 AND l.remote_state = 'present')",
                    );
                } else {
                    sql.push_str(
                        " AND id IN (SELECT m.conversation_id FROM message_locations l
                           JOIN messages m ON m.eml_id = l.eml_id
                          WHERE l.mailbox_id = ? AND l.remote_state = 'present')",
                    );
                }
                args.push(Value::Integer(mb));
            }
        }
        if let Some(folder) = q.folder_id {
            // A pasta inclui as subpastas diretas (ex.: Projetos > Aurora).
            sql.push_str(
                " AND folder_id IN (SELECT id FROM folders WHERE id = ? OR parent_id = ?)",
            );
            args.push(Value::Integer(folder));
            args.push(Value::Integer(folder));
        }
        if let Some(account) = q.account_id {
            sql.push_str(" AND account_id = ?");
            args.push(Value::Integer(account));
        }
        if let Some(raw) = &q.cursor {
            let c = Cursor::decode(raw)?;
            sql.push_str(" AND (last_at < ? OR (last_at = ? AND id < ?))");
            args.extend([
                Value::Integer(c.ts),
                Value::Integer(c.ts),
                Value::Integer(c.id),
            ]);
        }
        sql.push_str(" ORDER BY last_at DESC, id DESC LIMIT ?");
        args.push(Value::Integer(limit as i64 + 1));

        let mut stmt = self.conn.prepare_cached(&sql).map_err(db_err)?;
        let mut items: Vec<ConversationSummary> = stmt
            .query_map(params_from_iter(args), conv_from_row)
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)?;
        let next_cursor = if items.len() > limit as usize {
            items.truncate(limit as usize);
            items.last().map(|c| {
                Cursor {
                    ts: c.last_at,
                    id: c.id,
                }
                .encode()
            })
        } else {
            None
        };
        Ok(Page { items, next_cursor })
    }

    pub fn conversation_get(&self, id: i64) -> Result<ConversationSummary, CoreError> {
        self.conn
            .query_row(
                &format!("SELECT {CONV_COLS} FROM conversations WHERE id = ?1"),
                [id],
                conv_from_row,
            )
            .optional()
            .map_err(db_err)?
            .ok_or(CoreError::NotFound)
    }

    /// Mensagens de uma conversa, das mais recentes para as mais antigas.
    pub fn messages_page(
        &self,
        conversation_id: i64,
        cursor: Option<&str>,
        limit: u32,
    ) -> Result<Page<MessageItem>, CoreError> {
        let limit = clamp_limit(limit, MAX_PAGE);
        let c = cursor.map(Cursor::decode).transpose()?;
        let sql = format!(
            "SELECT m.id, m.conversation_id, m.account_id, m.sender, m.is_sent, m.sent_at, m.body_text,
                    m.attachment_name, m.attachment_size, {INVITE_COLS}
               FROM messages m
               LEFT JOIN invites i ON i.message_id = m.id
              WHERE m.conversation_id = ?1
                AND (?2 IS NULL OR m.sent_at < ?2 OR (m.sent_at = ?2 AND m.id < ?3))
              ORDER BY m.sent_at DESC, m.id DESC
              LIMIT ?4"
        );
        let mut stmt = self.conn.prepare_cached(&sql).map_err(db_err)?;
        let mut items: Vec<MessageItem> = stmt
            .query_map(
                params![
                    conversation_id,
                    c.map(|c| c.ts),
                    c.map(|c| c.id),
                    limit as i64 + 1
                ],
                |r| {
                    let att_name: Option<String> = r.get(7)?;
                    let att_size: Option<i64> = r.get(8)?;
                    Ok(MessageItem {
                        id: r.get(0)?,
                        conversation_id: r.get(1)?,
                        account_id: r.get(2)?,
                        sender: r.get(3)?,
                        is_sent: r.get(4)?,
                        sent_at: r.get(5)?,
                        body: r.get(6)?,
                        trimmed: false,
                        has_original: false,
                        attachment: att_name.map(|name| Attachment {
                            name,
                            size: att_size.unwrap_or(0) as u64,
                        }),
                        invite: invite_from_row(r, 9)?,
                    })
                },
            )
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)?;
        let next_cursor = if items.len() > limit as usize {
            items.truncate(limit as usize);
            items.last().map(|m| {
                Cursor {
                    ts: m.sent_at,
                    id: m.id,
                }
                .encode()
            })
        } else {
            None
        };
        Ok(Page { items, next_cursor })
    }

    pub fn folders_list(&self) -> Result<Vec<Folder>, CoreError> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT f.id, f.parent_id, f.name, f.kind,
                        (SELECT count(*) FROM conversations c WHERE c.folder_id = f.id)
                   FROM folders f
                  ORDER BY coalesce(f.parent_id, f.id), f.parent_id IS NOT NULL, f.position, f.name",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                let kind: String = r.get(3)?;
                Ok(Folder {
                    id: r.get(0)?,
                    parent_id: r.get(1)?,
                    name: r.get(2)?,
                    kind: if kind == "imap" {
                        FolderKind::Imap
                    } else {
                        FolderKind::Local
                    },
                    conversation_count: r.get(4)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    fn sibling_name_taken(
        &self,
        parent_id: Option<i64>,
        name: &str,
        except: Option<i64>,
    ) -> Result<bool, CoreError> {
        self.conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM folders
                                WHERE parent_id IS ?1 AND lower(name) = lower(?2) AND id IS NOT ?3)",
                params![parent_id, name, except],
                |r| r.get(0),
            )
            .map_err(db_err)
    }

    /// Cria uma pasta local (lógica). Pastas IMAP só vêm do servidor (Fase 2).
    pub fn folder_create(&self, name: &str, parent_id: Option<i64>) -> Result<Folder, CoreError> {
        let name = validate_folder_name(name)?;
        if let Some(p) = parent_id {
            let exists: bool = self
                .conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM folders WHERE id = ?1)",
                    [p],
                    |r| r.get(0),
                )
                .map_err(db_err)?;
            if !exists {
                return Err(CoreError::NotFound);
            }
        }
        if self.sibling_name_taken(parent_id, &name, None)? {
            return Err(CoreError::InvalidInput(
                "já existe uma pasta com esse nome aqui".into(),
            ));
        }
        self.conn
            .execute(
                "INSERT INTO folders(parent_id, name, kind, position)
                 VALUES (?1, ?2, 'local',
                         (SELECT coalesce(max(position), 0) + 1 FROM folders WHERE parent_id IS ?1))",
                params![parent_id, name],
            )
            .map_err(db_err)?;
        let id = self.conn.last_insert_rowid();
        Ok(Folder {
            id,
            parent_id,
            name,
            kind: FolderKind::Local,
            conversation_count: 0,
        })
    }

    pub fn folder_rename(&self, id: i64, name: &str) -> Result<Folder, CoreError> {
        let name = validate_folder_name(name)?;
        let parent_id: Option<i64> = self
            .conn
            .query_row("SELECT parent_id FROM folders WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()
            .map_err(db_err)?
            .ok_or(CoreError::NotFound)?;
        if self.sibling_name_taken(parent_id, &name, Some(id))? {
            return Err(CoreError::InvalidInput(
                "já existe uma pasta com esse nome aqui".into(),
            ));
        }
        self.conn
            .execute(
                "UPDATE folders SET name = ?2 WHERE id = ?1",
                params![id, name],
            )
            .map_err(db_err)?;
        self.folders_list()?
            .into_iter()
            .find(|f| f.id == id)
            .ok_or(CoreError::NotFound)
    }

    /// Busca FTS5 em assunto, remetente e texto; resultados por recência.
    pub fn search(
        &self,
        raw: &str,
        cursor: Option<&str>,
        limit: u32,
    ) -> Result<Page<SearchHit>, CoreError> {
        if raw.chars().count() > MAX_SEARCH_LEN {
            return Err(CoreError::InvalidInput("busca muito longa".into()));
        }
        let Some(fts) = fts_query(raw) else {
            return Ok(Page {
                items: vec![],
                next_cursor: None,
            });
        };
        let limit = clamp_limit(limit, MAX_SEARCH_PAGE);
        let c = cursor.map(Cursor::decode).transpose()?;
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT m.id, m.conversation_id, c.title, m.sender, m.sent_at, m.body_text
                   FROM messages_fts f
                   JOIN messages m ON m.id = f.rowid
                   JOIN conversations c ON c.id = m.conversation_id
                  WHERE messages_fts MATCH ?1
                    AND c.hidden = 0
                    AND (?2 IS NULL OR m.sent_at < ?2 OR (m.sent_at = ?2 AND m.id < ?3))
                  ORDER BY m.sent_at DESC, m.id DESC
                  LIMIT ?4",
            )
            .map_err(db_err)?;
        let mut items: Vec<SearchHit> = stmt
            .query_map(
                params![fts, c.map(|c| c.ts), c.map(|c| c.id), limit as i64 + 1],
                |r| {
                    let body: String = r.get(5)?;
                    Ok(SearchHit {
                        message_id: r.get(0)?,
                        conversation_id: r.get(1)?,
                        title: r.get(2)?,
                        sender: r.get(3)?,
                        sent_at: r.get(4)?,
                        snippet: snippet(&body, raw),
                    })
                },
            )
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)?;
        let next_cursor = if items.len() > limit as usize {
            items.truncate(limit as usize);
            items.last().map(|h| {
                Cursor {
                    ts: h.sent_at,
                    id: h.message_id,
                }
                .encode()
            })
        } else {
            None
        };
        Ok(Page { items, next_cursor })
    }

    /// Convites com início em [from, to).
    pub fn invites_range(&self, from: i64, to: i64) -> Result<Vec<Invite>, CoreError> {
        if to <= from || to - from > MAX_AGENDA_RANGE_SECS {
            return Err(CoreError::InvalidInput("intervalo da agenda".into()));
        }
        let mut stmt = self
            .conn
            .prepare_cached(&format!(
                "SELECT {INVITE_COLS} FROM invites i WHERE i.starts_at >= ?1 AND i.starts_at < ?2
                  ORDER BY i.starts_at, i.id"
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![from, to], |r| {
                invite_from_row(r, 0).map(|i| i.expect("id não nulo"))
            })
            .map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    /// Registra a resposta local a um convite. Na Fase 0 nada é enviado.
    pub fn invite_respond(
        &self,
        id: i64,
        response: Option<InviteResponse>,
    ) -> Result<Invite, CoreError> {
        let n = self
            .conn
            .execute(
                "UPDATE invites SET my_response = ?2 WHERE id = ?1",
                params![id, response.map(|r| r.as_str())],
            )
            .map_err(db_err)?;
        if n == 0 {
            return Err(CoreError::NotFound);
        }
        self.conn
            .query_row(
                &format!("SELECT {INVITE_COLS} FROM invites i WHERE i.id = ?1"),
                [id],
                |r| invite_from_row(r, 0),
            )
            .map_err(db_err)?
            .ok_or(CoreError::NotFound)
    }

    pub fn settings_get(&self) -> Result<Settings, CoreError> {
        let raw: Option<String> = self
            .conn
            .query_row("SELECT value FROM settings WHERE key = 'ui'", [], |r| {
                r.get(0)
            })
            .optional()
            .map_err(db_err)?;
        let mut s = Settings::default();
        if let Some(raw) = raw {
            for part in raw.split(';') {
                match part.split_once('=') {
                    Some(("theme", "light")) => s.theme = Theme::Light,
                    Some(("theme", "dark")) => s.theme = Theme::Dark,
                    Some(("theme", _)) => s.theme = Theme::System,
                    Some(("density", "compact")) => s.density = Density::Compact,
                    Some(("density", "comfortable")) => s.density = Density::Comfortable,
                    Some(("density", _)) => s.density = Density::Normal,
                    Some(("rail", v)) => s.rail_collapsed = v == "1",
                    Some(("context", v)) => s.context_open = v == "1",
                    _ => {}
                }
            }
        }
        Ok(s)
    }

    pub fn settings_update(&self, s: &Settings) -> Result<Settings, CoreError> {
        let theme = match s.theme {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        };
        let density = match s.density {
            Density::Compact => "compact",
            Density::Normal => "normal",
            Density::Comfortable => "comfortable",
        };
        let raw = format!(
            "theme={theme};density={density};rail={};context={}",
            u8::from(s.rail_collapsed),
            u8::from(s.context_open)
        );
        self.conn
            .execute(
                "INSERT INTO settings(key, value) VALUES ('ui', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [raw],
            )
            .map_err(db_err)?;
        self.settings_get()
    }

    pub fn dataset_info(&self) -> Result<DatasetInfo, CoreError> {
        let count = |table: &str| -> Result<u32, CoreError> {
            self.conn
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .map_err(db_err)
        };
        let meta = |key: &str| -> Result<Option<String>, CoreError> {
            self.conn
                .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
                .optional()
                .map_err(db_err)
        };
        let pages: i64 = self
            .conn
            .query_row("PRAGMA page_count", [], |r| r.get(0))
            .map_err(db_err)?;
        let page_size: i64 = self
            .conn
            .query_row("PRAGMA page_size", [], |r| r.get(0))
            .map_err(db_err)?;
        Ok(DatasetInfo {
            synthetic: meta("synthetic")?.as_deref() == Some("1"),
            seed: meta("seed")?.and_then(|s| s.parse().ok()),
            accounts: count("accounts")?,
            conversations: count("conversations")?,
            messages: count("messages")?,
            invites: count("invites")?,
            db_bytes: (pages * page_size) as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fts_query_neutralizes_operators() {
        assert_eq!(fts_query("proposta"), Some("\"proposta\"*".into()));
        assert_eq!(
            fts_query("  a OR b* \"x\" "),
            Some("\"a\"* \"OR\"* \"b\"* \"x\"*".into())
        );
        assert_eq!(fts_query("-- ** ()"), None);
        assert_eq!(fts_query("revisão"), Some("\"revisão\"*".into()));
    }

    #[test]
    fn snippet_centers_on_match_and_respects_chars() {
        let body = "ç".repeat(100) + " proposta aprovada " + &"x".repeat(200);
        let s = snippet(&body, "Proposta");
        assert!(s.starts_with('…') && s.ends_with('…'));
        assert!(s.contains("proposta aprovada"));
        assert_eq!(snippet("curto", "nada"), "curto");
    }
}
