use mailflow_core::{
    Account, Attachment, Attendee, ConversationFilter, ConversationPatch, ConversationQuery,
    ConversationSummary, CoreError, Cursor, DatasetInfo, Density, FilterCounts, Folder, FolderKind,
    Invite, InviteCounter, InviteResponse, LIST_WIDTH_COMPACT, LIST_WIDTH_RANGE, Lang, Language,
    MAX_AGENDA_RANGE_SECS, MAX_BULK, MAX_PAGE, MessageItem, Page, Palette, Settings, Theme,
    clamp_limit, validate_folder_name,
};
use rusqlite::types::Value;
use rusqlite::{OptionalExtension, Row, params, params_from_iter};

use crate::{Store, db_err};

/// A pasta inclui as subpastas, em qualquer nível (ex.: Projetos > Aurora).
pub(crate) const FOLDER_AND_BELOW: &str = "WITH RECURSIVE below(id) AS (SELECT ? UNION
     SELECT f.id FROM folders f JOIN below ON f.parent_id = below.id) SELECT id FROM below";

/// Níveis de pasta, contando a raiz.
pub const MAX_FOLDER_DEPTH: u32 = 5;

pub(crate) const CONV_COLS: &str = "id, account_id, title, participants, last_preview, last_at, unread, pinned, \
                         follow_up, has_attachment, folder_id, msg_count, \
                         EXISTS (SELECT 1 FROM messages sm JOIN message_locations sl ON sl.eml_id = sm.eml_id \
                                  WHERE sm.conversation_id = conversations.id AND (sl.flags & 4) = 4 \
                                    AND (sl.remote_state = 'present' OR sl.retired_at IS NOT NULL))";

const INVITE_COLS: &str = "i.id, i.conversation_id, i.message_id, i.title, i.starts_at, i.ends_at, \
                           i.location, i.organizer, i.attendees_json, i.my_response, i.is_current, \
                           i.cancelled, i.all_day, i.recurrence, i.zone_assumed, i.reply_to, \
                           (SELECT x.eml_id IS NULL FROM messages x WHERE x.id = i.message_id)";
const INVITE_COLS_N: usize = 17;

pub(crate) fn conv_from_row(r: &Row<'_>) -> rusqlite::Result<ConversationSummary> {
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
        starred: r.get(12)?,
    })
}

/// Lê um convite a partir da coluna `base` (as `INVITE_COLS_N` de INVITE_COLS).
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
        is_current: r.get(base + 10)?,
        cancelled: r.get(base + 11)?,
        all_day: r.get(base + 12)?,
        recurrence: r.get(base + 13)?,
        zone_assumed: r.get(base + 14)?,
        reply_to: r.get(base + 15)?,
        synthetic: r.get(base + 16)?,
    }))
}

/// Condição de um filtro sobre as colunas de `conversations`.
pub(crate) fn filter_sql(f: ConversationFilter) -> &'static str {
    match f {
        ConversationFilter::All => "1 = 1",
        ConversationFilter::Unread => "unread > 0",
        ConversationFilter::Pinned => "pinned = 1",
        ConversationFilter::FollowUp => "follow_up = 1",
        ConversationFilter::Attachment => "has_attachment = 1",
        ConversationFilter::Archived => "coalesce(archived_through >= last_at, 0)",
        ConversationFilter::Starred => {
            "id IN (SELECT sm.conversation_id FROM message_locations sl
                      JOIN messages sm ON sm.eml_id = sl.eml_id
                     WHERE (sl.flags & 4) = 4
                       AND (sl.remote_state = 'present' OR sl.retired_at IS NOT NULL))"
        }
    }
}

/// Arquivada só some da lista geral: a pasta do app, a do servidor e a busca
/// continuam mostrando. Atividade nova a traz de volta.
const NOT_ARCHIVED: &str = "(archived_through IS NULL OR archived_through < last_at)";

fn archived_sql(q: &ConversationQuery, f: ConversationFilter) -> &'static str {
    if matches!(
        f,
        ConversationFilter::Archived | ConversationFilter::Starred
    ) || q.mailbox_id.is_some()
        || q.folder_id.is_some()
    {
        "1 = 1"
    } else {
        NOT_ARCHIVED
    }
}

/// 0 (padrão), a lista encolhida ou um valor dentro dos limites.
fn clamp_list_width(w: u32) -> u32 {
    if w == 0 {
        return 0;
    }
    if w < (LIST_WIDTH_COMPACT + LIST_WIDTH_RANGE.start()) / 2 {
        return LIST_WIDTH_COMPACT;
    }
    w.clamp(*LIST_WIDTH_RANGE.start(), *LIST_WIDTH_RANGE.end())
}

/// Mensagens novas para o aviso do Android.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unnoticed {
    pub count: u32,
    pub senders: Vec<String>,
}

impl Store {
    pub fn accounts_list(&self) -> Result<Vec<Account>, CoreError> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT id, name, address, color FROM accounts a
                  WHERE NOT EXISTS (SELECT 1 FROM conversations c
                                     WHERE c.account_id = a.id AND (c.hidden & 2) <> 0)
                  ORDER BY id",
            )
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

    /// Conversas com algo não lido, iguais às do filtro "Não lidas" em todas
    /// as contas (Spam e Lixeira ficam de fora).
    pub fn unread_conversations(&self) -> Result<u32, CoreError> {
        self.conn
            .prepare_cached("SELECT count(*) FROM conversations WHERE hidden = 0 AND unread > 0 AND (archived_through IS NULL OR archived_through < last_at)")
            .and_then(|mut s| s.query_row([], |r| r.get(0)))
            .map_err(db_err)
    }

    /// Mensagens recebidas ainda não avisadas: quantidade e até `names`
    /// remetentes, das mais novas. Só conversas não lidas e visíveis; e-mail
    /// com data anterior a `since` (histórico que acabou de baixar) não conta.
    /// Marca tudo como avisado. Na primeira vez só marca.
    pub fn take_unnoticed(&self, since: i64, names: usize) -> Result<Unnoticed, CoreError> {
        let mark: Option<i64> = self
            .conn
            .query_row(
                "SELECT CAST(value AS INTEGER) FROM settings WHERE key = 'noticed_through'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let mut out = Unnoticed::default();
        if let Some(mark) = mark {
            let mut stmt = self
                .conn
                .prepare_cached(
                    "SELECT m.sender FROM messages m JOIN conversations c ON c.id = m.conversation_id
                     WHERE m.id > ?1 AND m.is_sent = 0 AND m.sent_at >= ?2 AND c.hidden = 0 AND c.unread > 0
                       AND (c.archived_through IS NULL OR c.archived_through < c.last_at)
                     ORDER BY m.id DESC",
                )
                .map_err(db_err)?;
            let rows = stmt
                .query_map([mark, since], |r| r.get::<_, String>(0))
                .map_err(db_err)?;
            for name in rows {
                let name = name.map_err(db_err)?;
                out.count += 1;
                if out.senders.len() < names && !out.senders.contains(&name) {
                    out.senders.push(name);
                }
            }
        }
        self.conn
            .execute(
                "INSERT INTO settings(key, value)
                 VALUES ('noticed_through', (SELECT COALESCE(max(id), 0) FROM messages))
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [],
            )
            .map_err(db_err)?;
        Ok(out)
    }

    /// Condições de conta, pasta e pasta do servidor, sem o filtro.
    fn conversation_scope(
        &self,
        q: &ConversationQuery,
        args: &mut Vec<Value>,
    ) -> Result<String, CoreError> {
        let mut sql = String::new();
        match q.mailbox_id {
            None => sql.push_str(" AND hidden = 0"),
            Some(mb) => {
                if self.mailbox_is_starred(mb)? {
                    // "Com estrela" é virtual no Gmail (não sincronizada): vale a marca \Flagged.
                    sql.push_str(
                        " AND hidden = 0 AND id IN (SELECT m.conversation_id FROM message_locations l
                           JOIN messages m ON m.eml_id = l.eml_id
                           JOIN mailboxes b ON b.id = l.mailbox_id
                          WHERE b.account_id = (SELECT account_id FROM mailboxes WHERE id = ?)
                            AND (l.flags & 4) = 4 AND (l.remote_state = 'present' OR l.retired_at IS NOT NULL))",
                    );
                } else {
                    sql.push_str(
                        " AND id IN (SELECT m.conversation_id FROM message_locations l
                           JOIN messages m ON m.eml_id = l.eml_id
                          WHERE l.mailbox_id = ? AND (l.remote_state = 'present' OR l.retired_at IS NOT NULL))",
                    );
                }
                args.push(Value::Integer(mb));
            }
        }
        if let Some(folder) = q.folder_id {
            sql.push_str(&format!(" AND folder_id IN ({FOLDER_AND_BELOW})"));
            args.push(Value::Integer(folder));
        }
        if let Some(account) = q.account_id {
            sql.push_str(" AND account_id = ?");
            args.push(Value::Integer(account));
        }
        Ok(sql)
    }

    /// Quantas conversas cada filtro mostraria; `filter` e `cursor` são ignorados.
    pub fn filter_counts(&self, q: &ConversationQuery) -> Result<FilterCounts, CoreError> {
        use ConversationFilter as F;
        let mut args: Vec<Value> = Vec::new();
        let scope = self.conversation_scope(q, &mut args)?;
        let n = |f| {
            format!(
                "count(*) FILTER (WHERE {} AND {})",
                filter_sql(f),
                archived_sql(q, f)
            )
        };
        let sql = format!(
            "SELECT {}, {}, {}, {}, {}, {} FROM conversations WHERE 1 = 1{scope}",
            n(F::Unread),
            n(F::Pinned),
            n(F::FollowUp),
            n(F::Attachment),
            n(F::Archived),
            n(F::Starred)
        );
        self.conn
            .prepare_cached(&sql)
            .and_then(|mut s| {
                s.query_row(params_from_iter(args), |r| {
                    Ok(FilterCounts {
                        unread: r.get(0)?,
                        pinned: r.get(1)?,
                        follow_up: r.get(2)?,
                        attachment: r.get(3)?,
                        archived: r.get(4)?,
                        starred: r.get(5)?,
                    })
                })
            })
            .map_err(db_err)
    }

    /// Lista de conversas por atividade recente, paginada por cursor.
    pub fn conversations_list(
        &self,
        q: &ConversationQuery,
    ) -> Result<Page<ConversationSummary>, CoreError> {
        let limit = clamp_limit(q.limit, MAX_PAGE);
        let mut args: Vec<Value> = Vec::new();
        let mut sql = format!(
            "SELECT {CONV_COLS} FROM conversations WHERE {} AND {}{}",
            filter_sql(q.filter),
            archived_sql(q, q.filter),
            self.conversation_scope(q, &mut args)?
        );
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

    /// Só os números das conversas que a lista mostraria, das mais recentes para
    /// as mais antigas, até [`MAX_BULK`]; `cursor` e `limit` são ignorados.
    pub fn conversation_ids(&self, q: &ConversationQuery) -> Result<Vec<i64>, CoreError> {
        let mut args: Vec<Value> = Vec::new();
        let sql = format!(
            "SELECT id FROM conversations WHERE {} AND {}{} ORDER BY last_at DESC, id DESC LIMIT {MAX_BULK}",
            filter_sql(q.filter),
            archived_sql(q, q.filter),
            self.conversation_scope(q, &mut args)?
        );
        self.conn
            .prepare_cached(&sql)
            .and_then(|mut s| {
                s.query_map(params_from_iter(args), |r| r.get(0))?
                    .collect::<Result<_, _>>()
            })
            .map_err(db_err)
    }

    /// A mesma mudança local em várias conversas: todas ou nenhuma.
    pub fn conversations_update(
        &self,
        ids: &[i64],
        p: &ConversationPatch,
    ) -> Result<(), CoreError> {
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        for id in ids {
            match self.conversation_update(*id, p) {
                // Sumiu numa sincronização enquanto estava selecionada.
                Err(CoreError::NotFound) if self.conversation_get(*id).is_err() => {}
                r => drop(r?),
            }
        }
        tx.commit().map_err(db_err)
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

    /// Fixar, acompanhar e mover para uma pasta do app. Só neste computador:
    /// nada muda no servidor.
    pub fn conversation_update(
        &self,
        id: i64,
        p: &ConversationPatch,
    ) -> Result<ConversationSummary, CoreError> {
        if let Some(Some(folder)) = p.folder_id {
            let local: Option<bool> = self
                .conn
                .query_row(
                    "SELECT kind = 'local' FROM folders WHERE id = ?1",
                    [folder],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db_err)?;
            match local {
                None => return Err(CoreError::NotFound),
                Some(false) => {
                    return Err(CoreError::InvalidInput(
                        "só é possível mover para pastas deste computador".into(),
                    ));
                }
                Some(true) => {}
            }
        }
        self.conn
            .execute(
                "UPDATE conversations SET pinned = coalesce(?2, pinned), follow_up = coalesce(?3, follow_up),
                        folder_id = CASE WHEN ?4 THEN ?5 ELSE folder_id END
                  WHERE id = ?1",
                params![
                    id,
                    p.pinned,
                    p.follow_up,
                    p.folder_id.is_some(),
                    p.folder_id.flatten()
                ],
            )
            .map_err(db_err)?;
        self.conversation_get(id)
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
                    m.attachment_name, m.attachment_size, {INVITE_COLS},
                    cp.reply_name, cp.reply_status, cp.counter_start, cp.counter_all_day
               FROM messages m
               LEFT JOIN invites i ON i.message_id = m.id
               LEFT JOIN calendar_parts cp ON cp.eml_id = m.eml_id AND cp.method IN ('reply', 'counter')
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
                        designed: None,
                        has_original: false,
                        attachments: att_name
                            .map(|name| Attachment {
                                name,
                                size: att_size.unwrap_or(0) as u64,
                            })
                            .into_iter()
                            .collect(),
                        invite: invite_from_row(r, 9)?,
                        invite_counter: match (
                            r.get::<_, Option<String>>(9 + INVITE_COLS_N)?,
                            r.get::<_, Option<i64>>(11 + INVITE_COLS_N)?,
                        ) {
                            (Some(name), Some(starts_at)) => Some(InviteCounter {
                                name,
                                starts_at,
                                all_day: r.get(12 + INVITE_COLS_N)?,
                            }),
                            _ => None,
                        },
                        invite_reply: match r.get::<_, Option<String>>(9 + INVITE_COLS_N)? {
                            Some(_) if r.get::<_, Option<i64>>(11 + INVITE_COLS_N)?.is_some() => {
                                None
                            }
                            Some(name) => Some(Attendee {
                                name,
                                response: r
                                    .get::<_, Option<String>>(10 + INVITE_COLS_N)?
                                    .as_deref()
                                    .and_then(InviteResponse::parse),
                            }),
                            None => None,
                        },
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
            let depth: u32 = self
                .conn
                .query_row(
                    "WITH RECURSIVE up(id, parent_id) AS (
                         SELECT id, parent_id FROM folders WHERE id = ?1 UNION
                         SELECT f.id, f.parent_id FROM folders f JOIN up ON f.id = up.parent_id)
                     SELECT count(*) FROM up",
                    [p],
                    |r| r.get(0),
                )
                .map_err(db_err)?;
            if depth == 0 {
                return Err(CoreError::NotFound);
            }
            if depth >= MAX_FOLDER_DEPTH {
                return Err(CoreError::InvalidInput(format!(
                    "as pastas vão até {MAX_FOLDER_DEPTH} níveis"
                )));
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

    /// Exclui a pasta local e as subpastas. As conversas ficam, sem pasta.
    /// Devolve quantas pastas saíram e quantas conversas estavam nelas.
    pub fn folder_delete(&mut self, id: i64) -> Result<(u32, u32), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        let kind: Option<String> = tx
            .query_row("SELECT kind FROM folders WHERE id = ?1", [id], |r| r.get(0))
            .optional()
            .map_err(db_err)?;
        match kind.as_deref() {
            None => return Err(CoreError::NotFound),
            Some("local") => {}
            Some(_) => {
                return Err(CoreError::InvalidInput(
                    "só é possível excluir pastas deste computador".into(),
                ));
            }
        }
        let count = |sql: &str| -> Result<u32, CoreError> {
            tx.query_row(sql, [id], |r| r.get(0)).map_err(db_err)
        };
        let folders = count(&format!("SELECT count(*) FROM ({FOLDER_AND_BELOW})"))?;
        let conversations = count(&format!(
            "SELECT count(*) FROM conversations WHERE folder_id IN ({FOLDER_AND_BELOW})"
        ))?;
        // As chaves estrangeiras cuidam das subpastas e soltam as conversas.
        tx.execute("DELETE FROM folders WHERE id = ?1", [id])
            .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok((folders, conversations))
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

    /// "Com estrela" é virtual: vale a marca, não a pasta.
    pub(crate) fn mailbox_is_starred(&self, mailbox_id: i64) -> Result<bool, CoreError> {
        let role: Option<String> = self
            .conn
            .query_row(
                "SELECT role FROM mailboxes WHERE id = ?1",
                [mailbox_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?
            .ok_or(CoreError::NotFound)?;
        Ok(role.as_deref() == Some("flagged"))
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
                    AND i.is_current = 1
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

    /// Registra a resposta na projeção. O envio é do motor (`invite_reply`).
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
                    Some(("palette", "graphite")) => s.palette = Palette::Graphite,
                    Some(("palette", "pine")) => s.palette = Palette::Pine,
                    Some(("palette", _)) => s.palette = Palette::Cobalt,
                    Some(("language", v)) => {
                        s.language = match v {
                            "pt" => Language::Pt,
                            "en" => Language::En,
                            "es" => Language::Es,
                            _ => Language::System,
                        }
                    }
                    Some(("lang", v)) => s.lang = Lang::parse(v),
                    Some(("density", "compact")) => s.density = Density::Compact,
                    Some(("density", "comfortable")) => s.density = Density::Comfortable,
                    Some(("density", _)) => s.density = Density::Normal,
                    Some(("updates", v)) => s.check_updates = v == "1",
                    Some(("rail", v)) => s.rail_collapsed = v == "1",
                    Some(("context", v)) => s.context_open = v == "1",
                    Some(("list", v)) => s.list_width = clamp_list_width(v.parse().unwrap_or(0)),
                    Some(("filter", v)) => {
                        s.list.filter = ConversationFilter::parse(v).unwrap_or_default();
                    }
                    Some(("account", v)) => s.list.account_id = v.parse().ok(),
                    Some(("folder", v)) => s.list.folder_id = v.parse().ok(),
                    Some(("mailbox", v)) => s.list.mailbox_id = v.parse().ok(),
                    _ => {}
                }
            }
        }
        // Conta ou pasta que não existe mais: a lista ficaria vazia sem explicação.
        for (table, id) in [
            ("accounts", &mut s.list.account_id),
            ("folders", &mut s.list.folder_id),
            ("mailboxes", &mut s.list.mailbox_id),
        ] {
            let Some(v) = *id else { continue };
            let found: bool = self
                .conn
                .query_row(
                    &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE id = ?1)"),
                    [v],
                    |r| r.get(0),
                )
                .map_err(db_err)?;
            if !found {
                *id = None;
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
        let palette = match s.palette {
            Palette::Cobalt => "cobalt",
            Palette::Graphite => "graphite",
            Palette::Pine => "pine",
        };
        let language = match s.language {
            Language::System => "system",
            Language::Pt => "pt",
            Language::En => "en",
            Language::Es => "es",
        };
        let density = match s.density {
            Density::Compact => "compact",
            Density::Normal => "normal",
            Density::Comfortable => "comfortable",
        };
        let id = |v: Option<i64>| v.map(|v| v.to_string()).unwrap_or_default();
        let raw = format!(
            "theme={theme};palette={palette};language={language};lang={};density={density};rail={};context={};list={};filter={};account={};folder={};mailbox={};updates={}",
            s.lang.code(),
            u8::from(s.rail_collapsed),
            u8::from(s.context_open),
            clamp_list_width(s.list_width),
            s.list.filter.as_str(),
            id(s.list.account_id),
            id(s.list.folder_id),
            id(s.list.mailbox_id),
            u8::from(s.check_updates)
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
    fn settings_saved_before_languages_follow_the_system() {
        let s = Store::open_in_memory().unwrap();
        s.conn
            .execute(
                "INSERT INTO settings(key, value) VALUES ('ui', 'theme=dark;palette=pine;density=normal')",
                [],
            )
            .unwrap();
        let got = s.settings_get().unwrap();
        assert_eq!((got.theme, got.palette), (Theme::Dark, Palette::Pine));
        assert_eq!((got.language, got.lang), (Language::System, Lang::Pt));
    }
}
