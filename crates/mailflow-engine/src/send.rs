//! Fila de envio. O `.eml` é gravado antes de qualquer tentativa; a fila só
//! guarda o estado. Regras de repetição (spec §8):
//! - falha antes do DATA ou 4xx: nova tentativa automática com espera
//!   crescente, até `MAX_ATTEMPTS`;
//! - 5xx: falha definitiva;
//! - incerto (queda depois do DATA): nunca repetido sem o usuário.

use mailflow_core::account::{IncomingProtocol, SentCopy};
use mailflow_mail::imap::{Flags, ImapSession};
use mailflow_mail::mime::{self, Addr, Draft};
use mailflow_mail::smtp::{self, Envelope, SendOutcome};
use mailflow_storage::eml::no_faults;
use mailflow_storage::mail::{
    MailboxRow, OutgoingRow, OutgoingState, SentCopyState, StoredEnvelope, SummaryRow,
};
use serde::{Deserialize, Serialize};

use crate::{Engine, EngineError};

pub const MAX_ATTEMPTS: u32 = 5;
const BASE_BACKOFF_SECS: i64 = 60;

/// Nomes comuns da pasta de enviados, para servidores sem SPECIAL-USE.
const SENT_NAMES: [&str; 7] = [
    "sent",
    "sent items",
    "sent messages",
    "sent mail",
    "enviados",
    "itens enviados",
    "mensagens enviadas",
];

/// Soma máxima dos anexos de uma mensagem (limite comum dos provedores).
pub const MAX_ATTACHMENTS_BYTES: usize = 25 * 1024 * 1024;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct OutgoingDraft {
    pub to: Vec<String>,
    #[serde(default)]
    pub cc: Vec<String>,
    /// Com cópia oculta: só no envelope SMTP, nunca nos cabeçalhos.
    #[serde(default)]
    pub bcc: Vec<String>,
    pub subject: String,
    pub text: String,
    /// Resposta/encaminhamento: derivado do `.eml` original pelo backend,
    /// nunca vindo da UI.
    #[serde(skip)]
    pub reply: Option<ReplyContext>,
    /// Anexos com os bytes (lidos pelo backend; nunca pelo IPC).
    #[serde(skip)]
    pub attachments: Vec<mailflow_mail::compose::OriginalAttachment>,
    /// Resposta a convite (iTIP), montada pelo backend.
    #[serde(skip)]
    pub calendar_reply: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ReplyContext {
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub quote_text: String,
    pub quote_html: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct QueueReport {
    pub accepted: u32,
    pub failed: u32,
    pub uncertain: u32,
    pub retry_later: u32,
    pub sent_copy_failed: u32,
}

fn backoff(attempts: u32) -> i64 {
    BASE_BACKOFF_SECS << attempts.min(6)
}

fn find_sent(boxes: &[MailboxRow]) -> Option<&MailboxRow> {
    let usable = |m: &&MailboxRow| m.present && m.selectable;
    boxes
        .iter()
        .filter(usable)
        .find(|m| m.role.as_deref() == Some("sent"))
        .or_else(|| {
            boxes.iter().filter(usable).find(|m| {
                let leaf = match m.delimiter.as_deref() {
                    Some(d) if !d.is_empty() => m.name.rsplit(d).next().unwrap_or(&m.name),
                    _ => &m.name,
                };
                SENT_NAMES.contains(&leaf.to_lowercase().as_str())
            })
        })
}

impl Engine {
    /// Monta, grava e põe na fila. Devolve o id do item.
    pub fn enqueue(
        &self,
        account_id: &str,
        draft: &OutgoingDraft,
        now: i64,
    ) -> Result<String, EngineError> {
        let account = self.account(account_id)?;
        let s = &account.settings;
        let id = uuid::Uuid::new_v4().hyphenated().to_string();
        let clean = |l: &[String]| -> Vec<String> {
            l.iter()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect()
        };
        let to = clean(&draft.to);
        let cc = clean(&draft.cc);
        let total: usize = draft.attachments.iter().map(|a| a.data.len()).sum();
        if total > MAX_ATTACHMENTS_BYTES {
            return Err(mailflow_mail::MailError::TooLarge.into());
        }
        // RCPT TO: Para + Cc + Cco, cada endereço uma vez.
        let mut seen = std::collections::HashSet::new();
        let env = Envelope {
            from: s.email.clone(),
            to: to
                .iter()
                .chain(&cc)
                .chain(&clean(&draft.bcc))
                .filter(|a| seen.insert(a.to_lowercase()))
                .cloned()
                .collect(),
        };
        let reply = draft.reply.clone().unwrap_or_default();
        // Assinatura HTML ou citação: envio em texto + HTML (versão texto da
        // assinatura derivada do HTML quando não há uma em texto).
        let sig_html = s.signature_html.trim();
        let text_sig = if sig_html.is_empty() || !s.signature.trim().is_empty() {
            s.signature.clone()
        } else {
            mailflow_mail::html::signature_text(sig_html)
        };
        // Resposta a convite é automática: só texto e calendário, sem assinatura.
        let plain = draft.calendar_reply.is_some();
        let html = (!plain && (!sig_html.is_empty() || !reply.quote_html.is_empty())).then(|| {
            let sig = if sig_html.is_empty() {
                mailflow_mail::html::text_signature_html(&text_sig)
            } else {
                sig_html.to_string()
            };
            mailflow_mail::html::compose_html(&draft.text, &sig, &reply.quote_html)
        });
        let mut text = if plain {
            draft.text.clone()
        } else {
            mime::with_signature(&draft.text, &text_sig)
        };
        if !reply.quote_text.is_empty() {
            text = format!("{}\n\n{}", text.trim_end(), reply.quote_text);
        }
        let built = mime::build(
            &Draft {
                from: Addr {
                    name: (!s.display_name.is_empty()).then(|| s.display_name.clone()),
                    email: s.email.clone(),
                },
                to,
                subject: draft.subject.clone(),
                text,
                html,
                cc,
                in_reply_to: reply.in_reply_to.clone(),
                references: reply.references.clone(),
                attachments: draft.attachments.clone(),
                calendar_reply: draft.calendar_reply.clone(),
            },
            &id,
            now,
        )?;
        smtp::validate_envelope(&env, &built.raw)?;
        let copy = match (s.incoming_protocol, s.sent_copy) {
            (IncomingProtocol::Imap, SentCopy::Append) => SentCopyState::Pending,
            _ => SentCopyState::Skipped,
        };
        let mut db = self.db()?;
        let mut src = &built.raw[..];
        let stored = db.eml_persist(&self.root, account_id, &mut src, &no_faults)?;
        let summary = mime::summarize(&built.raw);
        db.mail_message_upsert(
            &stored.id,
            account_id,
            &SummaryRow {
                message_id: summary.message_id,
                in_reply_to: summary.in_reply_to,
                subject: summary.subject,
                from_addr: Some(s.email.clone()),
                from_name: summary.from.and_then(|a| a.name),
                sent_date: summary.date,
                has_attachments: !draft.attachments.is_empty(),
            },
        )?;
        db.outgoing_insert(
            &id,
            account_id,
            &stored.id,
            &StoredEnvelope {
                from: env.from,
                to: env.to,
            },
            copy,
        )?;
        Ok(id)
    }

    /// Tenta enviar tudo o que está pronto na fila da conta.
    pub async fn process_queue(
        &self,
        account_id: &str,
        now: i64,
    ) -> Result<QueueReport, EngineError> {
        let account = self.account(account_id)?;
        let due = self.db()?.outgoing_due(account_id, now)?;
        let mut report = QueueReport::default();
        if due.is_empty() {
            return Ok(report);
        }
        let password = self.secrets.password(account_id)?;
        let mut imap: Option<ImapSession> = None;
        for item in due {
            if !self.db()?.outgoing_claim(&item.id)? {
                continue;
            }
            let raw = match self.db()?.eml_read(&self.root, &item.eml_id) {
                Ok(r) => r,
                Err(e) => {
                    // Sem os bytes guardados não há o que enviar: falha visível.
                    self.db()?.outgoing_finish(
                        &item.id,
                        OutgoingState::Failed,
                        Some(e.code()),
                        None,
                        None,
                    )?;
                    report.failed += 1;
                    continue;
                }
            };
            let env = Envelope {
                from: item.envelope.from.clone(),
                to: item.envelope.to.clone(),
            };
            let outcome = smtp::send(&account.settings.smtp, &password, &env, &raw).await;
            self.record_outcome(&item, &outcome, now, &mut report)?;
            if outcome == SendOutcome::Accepted && item.sent_copy == Some(SentCopyState::Pending) {
                if self
                    .append_sent_copy(account_id, &raw, &password, &mut imap)
                    .await
                    .is_err()
                {
                    // O envio foi aceito; só a cópia em Enviados falhou. O
                    // .eml local continua guardado e o estado fica visível.
                    self.db()?
                        .outgoing_set_sent_copy(&item.id, SentCopyState::Failed)?;
                    report.sent_copy_failed += 1;
                } else {
                    self.db()?
                        .outgoing_set_sent_copy(&item.id, SentCopyState::Done)?;
                }
            }
        }
        if let Some(s) = imap {
            s.logout().await;
        }
        Ok(report)
    }

    fn record_outcome(
        &self,
        item: &OutgoingRow,
        outcome: &SendOutcome,
        now: i64,
        report: &mut QueueReport,
    ) -> Result<(), EngineError> {
        let db = self.db()?;
        let attempts = item.attempts + 1;
        match outcome {
            SendOutcome::Accepted => {
                db.outgoing_finish(&item.id, OutgoingState::Accepted, None, None, None)?;
                report.accepted += 1;
            }
            SendOutcome::Uncertain { error } => {
                db.outgoing_finish(
                    &item.id,
                    OutgoingState::Uncertain,
                    Some(error.code()),
                    None,
                    None,
                )?;
                report.uncertain += 1;
            }
            SendOutcome::Failed {
                code,
                permanent,
                error,
                ..
            } => {
                let err = error.as_ref().map(|e| e.code()).unwrap_or("rejected");
                if !permanent && attempts < MAX_ATTEMPTS {
                    db.outgoing_finish(
                        &item.id,
                        OutgoingState::Queued,
                        Some(err),
                        *code,
                        Some(now + backoff(attempts)),
                    )?;
                    report.retry_later += 1;
                } else {
                    db.outgoing_finish(&item.id, OutgoingState::Failed, Some(err), *code, None)?;
                    report.failed += 1;
                }
            }
        }
        Ok(())
    }

    async fn append_sent_copy(
        &self,
        account_id: &str,
        raw: &[u8],
        password: &str,
        imap: &mut Option<ImapSession>,
    ) -> Result<(), EngineError> {
        if imap.is_none() {
            let account = self.account(account_id)?;
            *imap = Some(ImapSession::connect(&account.settings.incoming, password).await?);
        }
        let session = imap.as_mut().expect("conectado acima");
        let mut boxes = self.db()?.mailboxes(account_id)?;
        if find_sent(&boxes).is_none() {
            boxes = self.refresh_mailboxes(account_id, session).await?;
        }
        let sent = find_sent(&boxes)
            .ok_or(mailflow_mail::MailError::MailboxNotFound)?
            .name
            .clone();
        session.append(&sent, Flags(Flags::SEEN), raw).await?;
        Ok(())
    }

    pub fn outgoing(&self, account_id: &str, limit: u32) -> Result<Vec<OutgoingRow>, EngineError> {
        Ok(self.db()?.outgoing_list(account_id, limit)?)
    }

    /// Decisão do usuário sobre item incerto/falho: reenviar ou cancelar.
    pub fn decide_outgoing(&self, id: &str, resend: bool) -> Result<(), EngineError> {
        Ok(self.db()?.outgoing_user_decision(id, resend)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mb(name: &str, role: Option<&str>) -> MailboxRow {
        MailboxRow {
            modseq: None,
            id: 1,
            name: name.into(),
            delimiter: Some("/".into()),
            role: role.map(str::to_string),
            selectable: true,
            user_role: None,
            sync_enabled: true,
            uid_validity: None,
            uid_next: None,
            present: true,
            last_sync_at: None,
        }
    }

    #[test]
    fn sent_folder_prefers_special_use_then_name() {
        let boxes = vec![
            mb("INBOX", Some("inbox")),
            mb("Enviados", None),
            mb("[Gmail]/Sent Mail", Some("sent")),
        ];
        assert_eq!(find_sent(&boxes).unwrap().name, "[Gmail]/Sent Mail");
        let boxes = vec![mb("INBOX", Some("inbox")), mb("INBOX/Itens Enviados", None)];
        assert_eq!(find_sent(&boxes).unwrap().name, "INBOX/Itens Enviados");
        assert!(find_sent(&[mb("INBOX", Some("inbox"))]).is_none());
    }

    #[test]
    fn backoff_grows_and_caps() {
        assert_eq!(backoff(1), 120);
        assert_eq!(backoff(4), 960);
        assert_eq!(backoff(50), backoff(6));
    }
}
