//! Convites (ADR 0014): qual versão de cada evento vale, quem respondeu o quê
//! e o envio da minha resposta (iTIP REPLY pela fila normal de envio).

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use mailflow_core::{Attendee, CoreError, Invite, InviteResponse};
use mailflow_mail::ical::{Event, Method, Partstat};
use mailflow_storage::calendar::{CalendarInput, CalendarPart, Counter, InvitePlan};

use crate::send::{OutgoingDraft, ReplyContext};
use crate::{Engine, EngineError};

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn response(p: Partstat) -> InviteResponse {
    match p {
        Partstat::Accepted => InviteResponse::Accepted,
        Partstat::Tentative => InviteResponse::Tentative,
        Partstat::Declined => InviteResponse::Declined,
    }
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

pub(crate) fn part(e: &Event, from: Option<&str>) -> Option<CalendarPart> {
    let reply = (e.method == Method::Reply)
        .then(|| e.attendees.first())
        .flatten()
        .and_then(|a| {
            let name = a.name.clone().unwrap_or_else(|| a.email.clone());
            Some((name, response(a.partstat?)))
        });
    Some(CalendarPart {
        method: e.method.as_str(),
        uid: e.uid.clone(),
        event_json: serde_json::to_string(e).ok()?,
        counter: (e.method == Method::Counter)
            .then_some(e.start.as_ref())
            .flatten()
            .map(|s| Counter {
                name: from.unwrap_or("Um participante").to_string(),
                start: e.utc(s),
                all_day: e.all_day(),
            }),
        reply,
    })
}

/// Um evento é (UID, ocorrência, organizador). O organizador entra na chave
/// para que um terceiro não altere nem cancele um convite alheio só por
/// conhecer o UID: a mensagem dele vira outro evento.
type Key = (String, Option<i64>, String);

struct Item<'a> {
    input: &'a CalendarInput,
    event: Event,
}

struct Answer {
    email: String,
    response: InviteResponse,
    sequence: u32,
    at: i64,
}

/// Projeção da conta a partir das mensagens com calendário.
pub(crate) fn plan(inputs: &[CalendarInput], me: &str, now: i64) -> Vec<InvitePlan> {
    let mut events: HashMap<Key, Vec<Item>> = HashMap::new();
    let mut replies: HashMap<(String, Option<i64>), Vec<Answer>> = HashMap::new();
    for input in inputs {
        let Ok(event) = serde_json::from_str::<Event>(&input.event_json) else {
            continue;
        };
        // Proposta de outro horário não altera o convite.
        if event.method == Method::Counter {
            continue;
        }
        let at = event.recurrence_id.as_ref().map(|r| event.utc(r));
        if event.method == Method::Reply {
            // Só vale a resposta enviada pelo próprio participante.
            if let Some(a) = event.attendees.first()
                && let Some(p) = a.partstat
                && input
                    .from_addr
                    .as_deref()
                    .is_some_and(|f| same(f, &a.email))
            {
                replies
                    .entry((event.uid.clone(), at))
                    .or_default()
                    .push(Answer {
                        email: a.email.clone(),
                        response: response(p),
                        sequence: event.sequence,
                        at: event.dtstamp.max(input.sent_at),
                    });
            }
            continue;
        }
        let who = event
            .organizer
            .as_ref()
            .map(|o| o.email.to_lowercase())
            .unwrap_or_default();
        events
            .entry((event.uid.clone(), at, who))
            .or_default()
            .push(Item { input, event });
    }
    for list in events.values_mut() {
        list.sort_by_key(|i| {
            (
                i.event.sequence,
                i.event.dtstamp,
                i.input.sent_at,
                i.input.message_id,
            )
        });
    }
    let is_cancel = |i: &Item| i.event.method == Method::Cancel || i.event.cancelled;

    let mut out = Vec::new();
    for ((uid, at, who), list) in &events {
        let Some(current) = list.last() else {
            continue;
        };
        // Série inteira cancelada leva junto as ocorrências alteradas.
        let series_cancelled = at.is_some()
            && events
                .get(&(uid.clone(), None, who.clone()))
                .and_then(|l| l.last())
                .is_some_and(is_cancel);
        let cancelled = is_cancel(current) || series_cancelled;
        // Ocorrências que outra mensagem moveu ou cancelou.
        let moved: Vec<i64> = if at.is_none() {
            events
                .keys()
                .filter(|(u, _, w)| u == uid && w == who)
                .filter_map(|(_, a, _)| *a)
                .collect()
        } else {
            Vec::new()
        };
        // Resposta mais nova desta ocorrência; sem ela, a dada à série.
        let answer = |email: &str, sequence: u32, since: i64| {
            let best = |k: Option<i64>| {
                replies
                    .get(&(uid.clone(), k))?
                    .iter()
                    .filter(|r| same(&r.email, email) && r.sequence >= sequence && r.at >= since)
                    .max_by_key(|r| r.at)
                    .map(|r| r.response)
            };
            best(*at).or_else(|| at.and_then(|_| best(None)))
        };
        for (n, item) in list.iter().enumerate() {
            let e = &item.event;
            // Cancelamento pode vir sem data nem convidados: usa o convite anterior.
            let full = if e.start.is_some() {
                e
            } else {
                match list.iter().rev().find(|i| i.event.start.is_some()) {
                    Some(i) => &i.event,
                    None => continue,
                }
            };
            let Some(o) = full.occurrence(now, &moved) else {
                continue;
            };
            let people = if e.attendees.is_empty() {
                &full.attendees
            } else {
                &e.attendees
            };
            // Versão nova pede resposta de novo: a antiga não conta.
            let my_response = answer(me, e.sequence, 0).or_else(|| {
                people
                    .iter()
                    .find(|a| same(&a.email, me))
                    .and_then(|a| a.partstat)
                    .map(response)
            });
            let attendees = people
                .iter()
                .filter(|a| !same(&a.email, me))
                .map(|a| Attendee {
                    name: a.name.clone().unwrap_or_else(|| a.email.clone()),
                    response: answer(&a.email, 0, e.dtstamp).or(a.partstat.map(response)),
                })
                .collect();
            let is_current = n + 1 == list.len();
            let reply_to = e
                .organizer
                .as_ref()
                .filter(|o| {
                    is_current && !cancelled && e.method == Method::Request && !same(&o.email, me)
                })
                .map(|o| o.email.clone());
            out.push(InvitePlan {
                message_id: item.input.message_id,
                conversation_id: item.input.conversation_id,
                title: if full.summary.is_empty() {
                    "(sem título)".to_string()
                } else {
                    full.summary.clone()
                },
                starts_at: o.start,
                ends_at: o.end,
                location: full.location.clone(),
                organizer: e
                    .organizer
                    .as_ref()
                    .map(|o| o.name.clone().unwrap_or_else(|| o.email.clone()))
                    .unwrap_or_default(),
                attendees,
                my_response,
                is_current,
                cancelled,
                all_day: full.all_day(),
                recurrence: full.rule_text(),
                zone_assumed: full.assumes_zone(),
                reply_to,
            });
        }
    }
    out.sort_by_key(|p| p.message_id);
    out
}

impl Engine {
    /// Monta a resposta ao convite e põe na fila de envio. Devolve a conta e
    /// o id na fila. A resposta só passa a aparecer com
    /// [`Engine::invite_record`], depois de saber o resultado do envio.
    pub fn invite_reply(
        &self,
        invite_id: i64,
        answer: InviteResponse,
        now: i64,
    ) -> Result<(String, String), EngineError> {
        let not_found = || EngineError::Core(CoreError::NotFound);
        let src = self.db()?.invite_source(invite_id)?.ok_or_else(not_found)?;
        let event: Event = serde_json::from_str(&src.event_json).map_err(|_| not_found())?;
        let account = self.account(&src.account_id)?;
        let s = &account.settings;
        let (partstat, subject, verb) = match answer {
            InviteResponse::Accepted => (Partstat::Accepted, "Aceito", "aceitou o convite"),
            InviteResponse::Tentative => {
                (Partstat::Tentative, "Talvez", "respondeu talvez ao convite")
            }
            InviteResponse::Declined => (Partstat::Declined, "Recusado", "recusou o convite"),
        };
        let name = Some(s.display_name.trim()).filter(|n| !n.is_empty());
        let ics = event
            .reply(&s.email, name, partstat, now)
            .ok_or_else(not_found)?;
        let to = event.organizer.ok_or_else(not_found)?.email;
        let mut references = src.refs;
        if let Some(id) = &src.message_id
            && !references.contains(id)
        {
            references.push(id.clone());
        }
        let queue = self.enqueue(
            &src.account_id,
            &OutgoingDraft {
                to: vec![to],
                subject: format!("{subject}: {}", event.summary),
                text: format!("{} {verb}: {}", name.unwrap_or(&s.email), event.summary),
                reply: Some(ReplyContext {
                    in_reply_to: src.message_id,
                    references,
                    ..Default::default()
                }),
                calendar_reply: Some(ics),
                ..Default::default()
            },
            now,
        )?;
        Ok((src.account_id, queue))
    }

    /// Mostra a resposta na hora; a próxima organização das conversas a
    /// confirma a partir do `.eml` enviado.
    pub fn invite_record(
        &self,
        invite_id: i64,
        answer: InviteResponse,
    ) -> Result<Invite, EngineError> {
        Ok(self.db()?.invite_respond(invite_id, Some(answer))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_797_000_000;
    const ME: &str = "eu@x.org";

    fn msg(id: i64, from: &str, method: &str, body: &str) -> CalendarInput {
        let raw = format!(
            "BEGIN:VCALENDAR\r\nMETHOD:{method}\r\nBEGIN:VEVENT\r\nUID:u\r\n{body}\r\n\
             END:VEVENT\r\nEND:VCALENDAR\r\n"
        );
        let e = mailflow_mail::ical::parse(raw.as_bytes(), None).unwrap();
        CalendarInput {
            message_id: id,
            conversation_id: 1,
            sent_at: 1000 + id,
            from_addr: Some(from.into()),
            event_json: serde_json::to_string(&e).unwrap(),
        }
    }

    fn invite(id: i64, seq: u32, when: &str) -> CalendarInput {
        msg(
            id,
            "ana@x.org",
            "REQUEST",
            &format!(
                "SEQUENCE:{seq}\r\nDTSTART:{when}\r\nSUMMARY:Reunião\r\nORGANIZER;CN=Ana:mailto:ana@x.org\r\n\
                 ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:Eu@x.org\r\nATTENDEE;CN=Bia:mailto:bia@x.org"
            ),
        )
    }

    fn reply(id: i64, from: &str, who: &str, seq: u32, partstat: &str) -> CalendarInput {
        msg(
            id,
            from,
            "REPLY",
            &format!(
                "SEQUENCE:{seq}\r\nORGANIZER:mailto:ana@x.org\r\nATTENDEE;PARTSTAT={partstat}:mailto:{who}"
            ),
        )
    }

    #[test]
    fn newer_version_replaces_and_asks_again() {
        let v1 = invite(1, 0, "20261221T100000Z");
        let p = plan(std::slice::from_ref(&v1), ME, NOW);
        assert_eq!(p[0].reply_to.as_deref(), Some("ana@x.org"));
        assert_eq!((p[0].my_response, p[0].is_current), (None, true));
        assert_eq!(p[0].organizer, "Ana");
        assert_eq!(p[0].attendees.len(), 1, "eu não apareço na lista");

        // Aceitei a versão 0; a 1 mudou o horário e pede resposta de novo.
        let mine = reply(2, ME, ME, 0, "ACCEPTED");
        let p = plan(&[v1.clone(), mine.clone()], ME, NOW);
        assert_eq!(p[0].my_response, Some(InviteResponse::Accepted));
        let v2 = invite(3, 1, "20261222T100000Z");
        let p = plan(&[v1, mine, v2], ME, NOW);
        assert_eq!((p[0].is_current, p[0].reply_to.is_some()), (false, false));
        assert_eq!((p[1].is_current, p[1].my_response), (true, None));
        assert!(p[1].starts_at > p[0].starts_at);
    }

    #[test]
    fn cancel_marks_every_version_but_only_from_the_organizer() {
        let v1 = invite(1, 0, "20261221T100000Z");
        let cancel = msg(
            2,
            "ana@x.org",
            "CANCEL",
            "SEQUENCE:1\r\nORGANIZER:mailto:ana@x.org",
        );
        let p = plan(&[v1.clone(), cancel], ME, NOW);
        assert!(p.iter().all(|i| i.cancelled && i.reply_to.is_none()));
        assert_eq!((p[1].is_current, p[1].title.as_str()), (true, "Reunião"));
        assert_eq!(p[1].starts_at, p[0].starts_at);

        let forged = msg(
            2,
            "mal@y.org",
            "CANCEL",
            "SEQUENCE:9\r\nDTSTART:20261221T100000Z\r\nORGANIZER:mailto:mal@y.org",
        );
        let p = plan(&[v1, forged], ME, NOW);
        assert!(!p[0].cancelled && p[0].is_current && p[0].reply_to.is_some());
    }

    #[test]
    fn only_the_attendee_answers_for_itself() {
        let v1 = invite(1, 0, "20261221T100000Z");
        let bia = |p: &[InvitePlan]| p[0].attendees[0].response;
        let ok = reply(2, "bia@x.org", "BIA@x.org", 0, "DECLINED");
        assert_eq!(
            bia(&plan(&[v1.clone(), ok.clone()], ME, NOW)),
            Some(InviteResponse::Declined)
        );
        let later = reply(3, "bia@x.org", "bia@x.org", 0, "ACCEPTED");
        assert_eq!(
            bia(&plan(&[v1.clone(), ok, later], ME, NOW)),
            Some(InviteResponse::Accepted)
        );
        let forged = reply(2, "mal@y.org", "bia@x.org", 0, "DECLINED");
        assert_eq!(bia(&plan(&[v1, forged], ME, NOW)), None);
    }

    #[test]
    fn moved_occurrence_leaves_the_series() {
        let series = msg(
            1,
            "ana@x.org",
            "REQUEST",
            "DTSTART:20261221T100000Z\r\nRRULE:FREQ=WEEKLY\r\nORGANIZER:mailto:ana@x.org",
        );
        let moved = msg(
            2,
            "ana@x.org",
            "REQUEST",
            "RECURRENCE-ID:20261221T100000Z\r\nDTSTART:20261223T100000Z\r\nORGANIZER:mailto:ana@x.org",
        );
        let p = plan(&[series.clone(), moved.clone()], ME, NOW);
        assert!(p.iter().all(|i| i.is_current));
        assert_eq!(p[0].starts_at - p[1].starts_at, 5 * 86_400);
        let cancel = msg(
            3,
            "ana@x.org",
            "CANCEL",
            "SEQUENCE:1\r\nDTSTART:20261221T100000Z\r\nORGANIZER:mailto:ana@x.org",
        );
        assert!(
            plan(&[series, moved, cancel], ME, NOW)
                .iter()
                .all(|i| i.cancelled)
        );
    }

    #[test]
    fn my_own_and_informative_events_ask_nothing() {
        let mine = msg(
            1,
            ME,
            "REQUEST",
            "DTSTART:20261221T100000Z\r\nORGANIZER:mailto:eu@x.org",
        );
        assert_eq!(plan(&[mine], ME, NOW)[0].reply_to, None);
        let info = msg(
            1,
            "ana@x.org",
            "PUBLISH",
            "DTSTART:20261221T100000Z\r\nORGANIZER:mailto:ana@x.org",
        );
        assert_eq!(plan(&[info], ME, NOW)[0].reply_to, None);
    }
}
