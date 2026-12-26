//! Conversas a partir das mensagens guardadas (ADR 0011).
//!
//! Três etapas, todas retomáveis: (1) extrair cabeçalhos, prévia e anexos de
//! cada `.eml` novo; (2) agrupar a conta inteira em conversas e gravar a
//! projeção; (3) indexar o texto na busca. Os arquivos são lidos sem segurar
//! o banco; o banco só é travado para gravar cada lote.

use std::collections::HashMap;

use mailflow_mail::mime;
use mailflow_storage::threads::{ApplyReport, ConvPlan, ExtractRow, FtsRow, MsgPlan, ThreadInput};
use mailflow_threading::{Item, thread};
use serde::Serialize;

use crate::{Engine, EngineError, calendar};

const BATCH: u32 = 200;
/// Texto lido para montar a prévia (só o começo importa).
const SNIPPET_SOURCE: usize = 8 * 1024;
/// Datas de cabeçalho anteriores a 1980 são lixo; usa-se a data do servidor.
const MIN_SANE_DATE: i64 = 315_532_800;
/// Tolerância para data de cabeçalho no futuro em relação ao recebimento.
const FUTURE_SLACK: i64 = 2 * 24 * 3600;

#[derive(Debug, Clone, Serialize)]
pub struct IndexProgress {
    /// `extract`, `group` ou `search`.
    pub stage: &'static str,
    pub done: u32,
    pub total: u32,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct IndexReport {
    pub synthetic_purged: bool,
    pub extracted: u32,
    /// `.eml` que não puderam ser lidos ou conferidos (ficam fora das conversas novas).
    pub unreadable: u32,
    pub apply: ApplyReport,
    pub indexed: u32,
}

fn extract_row(e: mime::Extracted) -> ExtractRow {
    let s = e.summary;
    let from = s
        .from
        .as_ref()
        .map(|a| a.name.clone().unwrap_or_else(|| a.email.clone()));
    ExtractRow {
        message_id: s.message_id,
        in_reply_to: s.in_reply_to,
        refs: s.references,
        subject: s.subject,
        from_addr: s.from.as_ref().map(|a| a.email.clone()),
        from_name: s.from.and_then(|a| a.name),
        recipients: s
            .to
            .into_iter()
            .chain(s.cc)
            .map(|a| (a.name, a.email))
            .collect(),
        sent_date: s.date,
        snippet: e.snippet,
        attachment: e.first_attachment,
        has_attachments: s.has_attachments || e.attachments > 0,
        calendar: e
            .calendar
            .as_ref()
            .and_then(|c| calendar::part(c, from.as_deref())),
    }
}

/// Data da mensagem: cabeçalho se plausível, senão a do servidor, senão a do download.
fn date_of(i: &ThreadInput) -> i64 {
    match i.sent_date {
        Some(d) if d >= MIN_SANE_DATE && d <= i.stored_at + FUTURE_SLACK => d,
        _ => i.internal_date.unwrap_or(i.stored_at),
    }
}

fn display(name: &Option<String>, addr: &Option<String>) -> String {
    name.clone()
        .filter(|n| !n.trim().is_empty())
        .or_else(|| addr.clone())
        .unwrap_or_else(|| "(sem remetente)".into())
}

fn push_unique(names: &mut Vec<String>, n: String) {
    if !names.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
        names.push(n);
    }
}

/// Monta as conversas da conta. `me` é o endereço da conta.
pub(crate) fn plan(inputs: &[ThreadInput], me: &str) -> Vec<ConvPlan> {
    // Mesma mensagem guardada duas vezes (cópia local de um envio e a cópia
    // do servidor, com cabeçalhos acrescentados): fica a do servidor.
    let mut by_mid: HashMap<&str, usize> = HashMap::new();
    let mut keep = vec![true; inputs.len()];
    for (i, x) in inputs.iter().enumerate() {
        let Some(mid) = x.message_id.as_deref() else {
            continue;
        };
        match by_mid.get(mid) {
            None => {
                by_mid.insert(mid, i);
            }
            Some(&j) => {
                let better = |a: &ThreadInput, b: &ThreadInput| {
                    (a.on_server, std::cmp::Reverse(a.stored_at), &a.eml_id)
                        > (b.on_server, std::cmp::Reverse(b.stored_at), &b.eml_id)
                };
                if better(x, &inputs[j]) {
                    keep[j] = false;
                    by_mid.insert(mid, i);
                } else {
                    keep[i] = false;
                }
            }
        }
    }
    let kept: Vec<&ThreadInput> = inputs
        .iter()
        .zip(&keep)
        .filter(|(_, k)| **k)
        .map(|(x, _)| x)
        .collect();
    let items: Vec<Item> = kept
        .iter()
        .map(|x| {
            let mut refs = x.refs.clone();
            if let Some(r) = &x.in_reply_to
                && !refs.contains(r)
            {
                refs.push(r.clone());
            }
            Item {
                message_id: x.message_id.clone(),
                refs,
                date: date_of(x),
                fallback: x.eml_id.clone(),
            }
        })
        .collect();

    let is_sent = |x: &ThreadInput| {
        x.in_sent
            || (!x.on_server && !x.imported)
            || x.from_addr
                .as_deref()
                .is_some_and(|a| a.eq_ignore_ascii_case(me))
    };

    thread(&items)
        .into_iter()
        .map(|t| {
            let mut members: Vec<&ThreadInput> = t.members.iter().map(|&i| kept[i]).collect();
            // Conversa só de Spam/Lixeira fica oculta (aparece ao filtrar pela
            // pasta). Numa conversa visível, a mensagem que só está no Spam ou na
            // Lixeira fica de fora, como antes: apagar uma resposta a tira da
            // linha do tempo. O .eml continua guardado.
            let hidden = members.iter().all(|m| m.junk_or_trash_only);
            if !hidden {
                members.retain(|m| !m.junk_or_trash_only);
            }
            let title = members
                .iter()
                .find_map(|m| {
                    m.subject
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or("(sem assunto)")
                .to_string();
            let mut names: Vec<String> = Vec::new();
            for m in members.iter().rev() {
                if !is_sent(m) {
                    push_unique(&mut names, display(&m.from_name, &m.from_addr));
                }
            }
            if names.is_empty() {
                for m in &members {
                    for (n, a) in &m.recipients {
                        if !a.eq_ignore_ascii_case(me) {
                            push_unique(&mut names, display(n, &Some(a.clone())));
                        }
                    }
                }
            }
            let participants = match names.len() {
                0 => "Você".to_string(),
                1..=3 => names.join(", "),
                n => format!("{} +{}", names[..3].join(", "), n - 3),
            };
            let messages: Vec<MsgPlan> = members
                .iter()
                .map(|m| MsgPlan {
                    eml_id: m.eml_id.clone(),
                    sender: display(&m.from_name, &m.from_addr),
                    is_sent: is_sent(m),
                    sent_at: date_of(m),
                    snippet: m.snippet.clone(),
                    attachment_name: m.attachment_name.clone(),
                    attachment_size: m.attachment_size,
                })
                .collect();
            let last = members.last().expect("conversa sem mensagens");
            ConvPlan {
                key: t.key,
                title,
                participants,
                last_at: date_of(last),
                last_preview: last.snippet.clone(),
                unread: members.iter().filter(|m| !is_sent(m) && !m.seen).count() as u32,
                has_attachment: members
                    .iter()
                    .any(|m| m.has_attachments || m.attachment_name.is_some()),
                hidden,
                messages,
            }
        })
        .collect()
}

impl Engine {
    /// Atualiza as conversas da conta a partir dos `.eml` guardados.
    /// Bloqueante (lê arquivos): no app, roda fora da thread da janela.
    pub fn index_account(
        &self,
        account_id: &str,
        progress: &(dyn Fn(IndexProgress) + Send + Sync),
    ) -> Result<IndexReport, EngineError> {
        let account = self.account(account_id)?;
        let mut rep = IndexReport::default();
        let ui = {
            let mut db = self.db()?;
            rep.synthetic_purged = db.synthetic_purge()?;
            db.ui_account_for_mail(
                account_id,
                &account.settings.display_name,
                &account.settings.email,
            )?
        };

        // 1. Extração.
        let (total, _) = self.db()?.index_backlog(account_id)?;
        let mut done = 0u32;
        loop {
            let ids = self.db()?.extract_pending(account_id, BATCH)?;
            if ids.is_empty() {
                break;
            }
            let refs: Vec<_> = {
                let db = self.db()?;
                ids.iter().map(|id| (id.clone(), db.eml_ref(id))).collect()
            };
            let rows: Vec<(String, Option<ExtractRow>)> = refs
                .into_iter()
                .map(|(id, r)| {
                    let row = r
                        .and_then(|r| r.read(&self.root))
                        .ok()
                        .map(|raw| extract_row(mime::extract(&raw, SNIPPET_SOURCE)));
                    (id, row)
                })
                .collect();
            rep.unreadable += rows.iter().filter(|r| r.1.is_none()).count() as u32;
            rep.extracted += rows.len() as u32;
            self.db()?.extract_save(&rows)?;
            done += rows.len() as u32;
            progress(IndexProgress {
                stage: "extract",
                done,
                total: total.max(done),
            });
        }

        // 2. Agrupamento.
        progress(IndexProgress {
            stage: "group",
            done: 0,
            total: 1,
        });
        let inputs = self.db()?.thread_inputs(account_id)?;
        let plans = plan(&inputs, &account.settings.email);
        rep.apply = self.db()?.threads_apply(ui, &plans)?;
        self.db()?.import_apply_folders(ui)?;
        let parts = self.db()?.calendar_inputs(account_id)?;
        let invites = calendar::plan(&parts, &account.settings.email, calendar::now());
        self.db()?.invites_apply(ui, &invites)?;
        self.db()?.contacts_refresh()?;

        // 3. Busca.
        let (_, fts_total) = self.db()?.index_backlog(account_id)?;
        let mut done = 0u32;
        loop {
            let pending = self.db()?.fts_pending(BATCH)?;
            if pending.is_empty() {
                break;
            }
            let refs: Vec<_> = {
                let db = self.db()?;
                pending.iter().map(|p| db.eml_ref(&p.eml_id)).collect()
            };
            let rows: Vec<FtsRow> = pending
                .into_iter()
                .zip(refs)
                .map(|(p, r)| {
                    let (body, files) = r
                        .and_then(|r| r.read(&self.root))
                        .map(|raw| mime::search_text(&raw, mime::MAX_SEARCH_TEXT))
                        .unwrap_or_default();
                    FtsRow {
                        message_id: p.message_id,
                        title: p.title,
                        sender: p.sender,
                        recipients: p.recipients,
                        files: files.join("\n"),
                        body,
                    }
                })
                .collect();
            done += rows.len() as u32;
            rep.indexed += rows.len() as u32;
            self.db()?.fts_save(&rows)?;
            progress(IndexProgress {
                stage: "search",
                done,
                total: fts_total.max(done),
            });
        }
        Ok(rep)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(eml: &str, mid: Option<&str>, refs: &[&str], from: &str, date: i64) -> ThreadInput {
        ThreadInput {
            eml_id: eml.into(),
            message_id: mid.map(str::to_string),
            in_reply_to: refs.last().map(|s| s.to_string()),
            refs: refs.iter().map(|s| s.to_string()).collect(),
            subject: Some("Assunto".into()),
            from_addr: Some(from.into()),
            from_name: None,
            recipients: vec![(None, "eu@x.org".into())],
            sent_date: Some(date),
            internal_date: None,
            stored_at: 2_000_000_000,
            snippet: format!("prévia {eml}"),
            attachment_name: None,
            attachment_size: None,
            has_attachments: false,
            seen: false,
            in_sent: false,
            on_server: true,
            imported: false,
            junk_or_trash_only: false,
        }
    }

    const D: i64 = 1_700_000_000;

    #[test]
    fn spam_only_threads_are_hidden_and_trashed_replies_leave_visible_threads() {
        let root = input("root", Some("r"), &[], "ana@x.org", D);
        let mut trashed = input("trashed", Some("t"), &["r"], "bia@x.org", D + 60);
        trashed.junk_or_trash_only = true;
        let mut spam = input("spam", Some("s"), &[], "promo@x.org", D + 120);
        spam.junk_or_trash_only = true;
        let mut plans = plan(&[root, trashed, spam], "eu@x.org");
        plans.sort_by_key(|p| p.last_at);
        assert_eq!(plans.len(), 2);
        assert!(!plans[0].hidden);
        assert_eq!(
            plans[0].messages.len(),
            1,
            "resposta apagada sai da conversa visível"
        );
        assert_eq!(plans[0].last_at, D);
        assert!(plans[1].hidden, "conversa só de Spam fica oculta");
        assert_eq!(plans[1].messages.len(), 1);
    }

    #[test]
    fn local_copy_of_sent_message_is_hidden_behind_server_copy() {
        let mut local = input("local", Some("m1"), &[], "eu@x.org", D);
        local.on_server = false;
        let server = input("server", Some("m1"), &[], "eu@x.org", D);
        let p = plan(&[local, server], "EU@x.org");
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].messages.len(), 1);
        assert_eq!(p[0].messages[0].eml_id, "server");
        assert!(p[0].messages[0].is_sent);
        assert_eq!(p[0].unread, 0);
    }

    #[test]
    fn conversation_fields() {
        let mut a = input("a", Some("a"), &[], "ana@x.org", D);
        a.from_name = Some("Ana".into());
        a.seen = true;
        let mut b = input("b", Some("b"), &["a"], "eu@x.org", D + 10);
        b.in_sent = true;
        let mut c = input("c", Some("c"), &["a", "b"], "bia@x.org", D + 20);
        c.attachment_name = Some("r.pdf".into());
        let other = input("o", Some("o"), &[], "zé@x.org", D + 5);
        let p = plan(&[c, other, a, b], "eu@x.org");
        let conv = p.iter().find(|c| c.messages.len() == 3).unwrap();
        assert_eq!(conv.participants, "bia@x.org, Ana");
        assert_eq!(conv.last_at, D + 20);
        assert_eq!(conv.last_preview, "prévia c");
        assert_eq!(conv.unread, 1); // só "c": "a" foi lida, "b" é minha
        assert!(conv.has_attachment);
        assert_eq!(
            conv.messages
                .iter()
                .map(|m| m.eml_id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );
        assert_eq!(p.len(), 2);
    }

    #[test]
    fn implausible_header_date_falls_back_to_server_date() {
        let mut x = input("x", Some("x"), &[], "a@x.org", 5);
        x.internal_date = Some(D);
        assert_eq!(date_of(&x), D);
        x.sent_date = Some(x.stored_at + 10 * 24 * 3600);
        assert_eq!(date_of(&x), D);
        x.internal_date = None;
        assert_eq!(date_of(&x), x.stored_at);
    }

    #[test]
    fn only_my_messages_show_recipients() {
        let mut a = input("a", Some("a"), &[], "eu@x.org", D);
        a.recipients = vec![
            (Some("Carla".into()), "c@x.org".into()),
            (None, "eu@x.org".into()),
        ];
        let p = plan(&[a], "eu@x.org");
        assert_eq!(p[0].participants, "Carla");
    }
}
