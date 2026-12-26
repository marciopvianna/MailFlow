//! Convites reais: o que veio em cada `.eml` (`calendar_parts`) e a projeção
//! que a conversa e a agenda leem (`invites`). As regras de qual versão vale
//! ficam no motor (mailflow-engine); aqui só se lê e grava.

use std::collections::HashSet;

use mailflow_core::{Attendee, CoreError, InviteResponse};
use rusqlite::{OptionalExtension, params};

use crate::{Store, db_err};

/// Calendário extraído de um `.eml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarPart {
    pub method: &'static str,
    pub uid: String,
    pub event_json: String,
    pub reply: Option<(String, InviteResponse)>,
    pub counter: Option<Counter>,
}

/// Proposta de outro horário (iTIP COUNTER).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counter {
    pub name: String,
    pub start: i64,
    pub all_day: bool,
}

/// Mensagem visível que traz calendário.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarInput {
    /// Id em `messages`.
    pub message_id: i64,
    pub conversation_id: i64,
    pub sent_at: i64,
    pub from_addr: Option<String>,
    pub event_json: String,
}

/// Linha da projeção `invites`.
#[derive(Debug, Clone, PartialEq)]
pub struct InvitePlan {
    pub message_id: i64,
    pub conversation_id: i64,
    pub title: String,
    pub starts_at: i64,
    pub ends_at: i64,
    pub location: String,
    pub organizer: String,
    pub attendees: Vec<Attendee>,
    pub my_response: Option<InviteResponse>,
    pub is_current: bool,
    pub cancelled: bool,
    pub all_day: bool,
    pub recurrence: Option<String>,
    pub zone_assumed: bool,
    pub reply_to: Option<String>,
}

/// De onde sai a resposta a um convite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteSource {
    pub account_id: String,
    pub event_json: String,
    /// Message-ID do e-mail do convite.
    pub message_id: Option<String>,
    pub refs: Vec<String>,
}

impl Store {
    /// Mensagens da conta com calendário que aparecem em conversas visíveis.
    /// Fica de fora a resposta minha que o servidor recusou.
    pub fn calendar_inputs(&self, account_id: &str) -> Result<Vec<CalendarInput>, CoreError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT m.id, m.conversation_id, m.sent_at, mm.from_addr, p.event_json
                   FROM calendar_parts p
                   JOIN messages m ON m.eml_id = p.eml_id
                   JOIN conversations c ON c.id = m.conversation_id AND c.hidden = 0
                   JOIN mail_messages mm ON mm.eml_id = p.eml_id
                  WHERE p.account_id = ?1
                    AND NOT EXISTS (SELECT 1 FROM outgoing_queue o
                                     WHERE o.eml_id = p.eml_id AND o.state IN ('failed', 'cancelled'))
                  ORDER BY m.sent_at, m.id",
            )
            .map_err(db_err)?;
        stmt.query_map([account_id], |r| {
            Ok(CalendarInput {
                message_id: r.get(0)?,
                conversation_id: r.get(1)?,
                sent_at: r.get(2)?,
                from_addr: r.get(3)?,
                event_json: r.get(4)?,
            })
        })
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)
    }

    /// Grava a projeção da conta. O id do convite é estável por mensagem.
    pub fn invites_apply(
        &mut self,
        ui_account: i64,
        plans: &[InvitePlan],
    ) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        {
            let keep: HashSet<i64> = plans.iter().map(|p| p.message_id).collect();
            let old: Vec<i64> = tx
                .prepare(
                    "SELECT i.message_id FROM invites i JOIN messages m ON m.id = i.message_id
                      WHERE m.account_id = ?1 AND m.eml_id IS NOT NULL",
                )
                .map_err(db_err)?
                .query_map([ui_account], |r| r.get(0))
                .map_err(db_err)?
                .collect::<Result<_, _>>()
                .map_err(db_err)?;
            for id in old.iter().filter(|id| !keep.contains(id)) {
                tx.execute("DELETE FROM invites WHERE message_id = ?1", [id])
                    .map_err(db_err)?;
            }
            let mut up = tx
                .prepare(
                    "INSERT INTO invites(message_id, conversation_id, title, starts_at, ends_at, location,
                                         organizer, attendees_json, my_response, is_current, cancelled,
                                         all_day, recurrence, zone_assumed, reply_to)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                     ON CONFLICT(message_id) DO UPDATE SET
                       conversation_id = excluded.conversation_id, title = excluded.title,
                       starts_at = excluded.starts_at, ends_at = excluded.ends_at,
                       location = excluded.location, organizer = excluded.organizer,
                       attendees_json = excluded.attendees_json, my_response = excluded.my_response,
                       is_current = excluded.is_current, cancelled = excluded.cancelled,
                       all_day = excluded.all_day, recurrence = excluded.recurrence,
                       zone_assumed = excluded.zone_assumed, reply_to = excluded.reply_to",
                )
                .map_err(db_err)?;
            for p in plans {
                let people = serde_json::to_string(&p.attendees).unwrap_or_else(|_| "[]".into());
                up.execute(params![
                    p.message_id,
                    p.conversation_id,
                    p.title,
                    p.starts_at,
                    p.ends_at,
                    p.location,
                    p.organizer,
                    people,
                    p.my_response.map(|r| r.as_str()),
                    p.is_current,
                    p.cancelled,
                    p.all_day,
                    p.recurrence,
                    p.zone_assumed,
                    p.reply_to,
                ])
                .map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)
    }

    /// Dados para responder a um convite real em aberto. `None` se já foi
    /// substituído, cancelado ou não pede resposta.
    pub fn invite_source(&self, invite_id: i64) -> Result<Option<InviteSource>, CoreError> {
        self.conn
            .query_row(
                "SELECT p.account_id, p.event_json, mm.message_id, mm.refs
                   FROM invites i
                   JOIN messages m ON m.id = i.message_id
                   JOIN calendar_parts p ON p.eml_id = m.eml_id
                   JOIN mail_messages mm ON mm.eml_id = m.eml_id
                  WHERE i.id = ?1 AND i.is_current = 1 AND i.cancelled = 0
                    AND i.reply_to IS NOT NULL",
                [invite_id],
                |r| {
                    let refs: String = r.get(3)?;
                    Ok(InviteSource {
                        account_id: r.get(0)?,
                        event_json: r.get(1)?,
                        message_id: r.get(2)?,
                        refs: refs.split_whitespace().map(str::to_string).collect(),
                    })
                },
            )
            .optional()
            .map_err(db_err)
    }

    /// O convite é de uma mensagem real (a resposta vai por e-mail)?
    pub fn invite_is_real(&self, invite_id: i64) -> Result<bool, CoreError> {
        self.conn
            .query_row(
                "SELECT m.eml_id IS NOT NULL FROM invites i JOIN messages m ON m.id = i.message_id
                  WHERE i.id = ?1",
                [invite_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?
            .ok_or(CoreError::NotFound)
    }
}
