//! MIME: resumo de cabeçalhos para indexar (mail-parser) e montagem de
//! mensagens novas (mail-builder). O `.eml` original nunca é reescrito: o
//! resumo é derivado e pode ser refeito a qualquer momento.

use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address as BAddress;
use mail_builder::headers::date::Date;
use mail_parser::MessageParser;
use serde::Serialize;

use crate::MailError;

/// Limites do resumo (o valor completo fica no `.eml`).
const MAX_SUBJECT: usize = 998;
const MAX_ADDRS: usize = 100;
const MAX_REFS: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Addr {
    pub name: Option<String>,
    pub email: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct HeaderSummary {
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub subject: Option<String>,
    pub from: Option<Addr>,
    pub to: Vec<Addr>,
    pub cc: Vec<Addr>,
    /// Segundos Unix do cabeçalho Date, se válido.
    pub date: Option<i64>,
    pub has_attachments: bool,
}

fn clip(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

fn clean_id(s: &str) -> Option<String> {
    let t = s
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim();
    (!t.is_empty() && t.len() <= 998 && !t.chars().any(|c| c.is_whitespace() || c.is_control()))
        .then(|| t.to_string())
}

fn addrs(list: Option<mail_parser::AddressList<'_>>) -> Vec<Addr> {
    let Some(list) = list else {
        return Vec::new();
    };
    list.mailboxes()
        .filter_map(|m| {
            Some(Addr {
                name: m
                    .name()
                    .map(|n| clip(n.trim(), 200))
                    .filter(|n| !n.is_empty()),
                email: clip(m.address()?.trim(), 320),
            })
        })
        .filter(|a| !a.email.is_empty())
        .take(MAX_ADDRS)
        .collect()
}

/// Lê só o necessário para listar e agrupar. Mensagem ilegível devolve um
/// resumo vazio: o `.eml` continua guardado do mesmo jeito.
pub fn summarize(raw: &[u8]) -> HeaderSummary {
    let Some(msg) = MessageParser::default().parse(raw) else {
        return HeaderSummary::default();
    };
    HeaderSummary {
        message_id: msg.message_id().and_then(clean_id),
        in_reply_to: msg
            .in_reply_to()
            .and_then(|l| l.iter().next().and_then(clean_id)),
        references: msg
            .references()
            .map(|l| l.iter().filter_map(clean_id).take(MAX_REFS).collect())
            .unwrap_or_default(),
        subject: msg.subject().map(|s| clip(s.trim(), MAX_SUBJECT)),
        from: addrs(msg.from()).into_iter().next(),
        to: addrs(msg.to()),
        cc: addrs(msg.cc()),
        date: msg.date().map(|d| d.to_timestamp()),
        has_attachments: msg.attachments().len() > 0,
    }
}

/// Mensagem nova em texto simples (Fase 2: envio de teste; o editor completo é da Fase 3).
#[derive(Debug, Clone)]
pub struct Draft {
    pub from: Addr,
    pub to: Vec<String>,
    pub subject: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Built {
    pub message_id: String,
    pub raw: Vec<u8>,
}

/// Monta o `.eml` a enviar. O Message-ID é um UUID no domínio do remetente,
/// sem nome da máquina nem dados locais.
pub fn build(draft: &Draft, message_uuid: &str, now: i64) -> Result<Built, MailError> {
    let domain = draft
        .from
        .email
        .rsplit_once('@')
        .map(|(_, d)| d)
        .ok_or(MailError::InvalidConfig("remetente"))?;
    if draft.to.is_empty() {
        return Err(MailError::InvalidConfig("destinatários"));
    }
    let message_id = format!("{message_uuid}@{domain}");
    let from = BAddress::new_address(draft.from.name.as_deref(), draft.from.email.as_str());
    let to = BAddress::new_list(
        draft
            .to
            .iter()
            .map(|e| BAddress::new_address(None::<&str>, e.as_str()))
            .collect(),
    );
    let raw = MessageBuilder::new()
        .message_id(message_id.as_str())
        .date(Date::new(now))
        .from(from)
        .to(to)
        .subject(draft.subject.as_str())
        .text_body(draft.text.as_str())
        .write_to_vec()
        .map_err(|_| MailError::Protocol("mime: falha ao montar"))?;
    let mut raw = raw;
    // SMTP e POP3 trabalham por linhas: terminar sempre em CRLF para o `.eml`
    // local ser idêntico ao que é transmitido.
    if !raw.ends_with(b"\r\n") {
        raw.extend_from_slice(b"\r\n");
    }
    Ok(Built { message_id, raw })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_then_summarize_roundtrip() {
        let d = Draft {
            from: Addr {
                name: Some("Teste Ção".into()),
                email: "a@example.org".into(),
            },
            to: vec!["b@example.org".into()],
            subject: "Olá, mundo".into(),
            text: "linha 1\n.\nlinha 3".into(),
        };
        let b = build(&d, "0b1e8f4e-0000-4000-8000-000000000001", 1_700_000_000).unwrap();
        assert_eq!(
            b.message_id,
            "0b1e8f4e-0000-4000-8000-000000000001@example.org"
        );
        let text = String::from_utf8_lossy(&b.raw);
        assert!(!text.contains('\u{0}'));
        assert!(b.raw.ends_with(b"\r\n"));
        let s = summarize(&b.raw);
        assert_eq!(s.message_id.as_deref(), Some(b.message_id.as_str()));
        assert_eq!(s.subject.as_deref(), Some("Olá, mundo"));
        assert_eq!(s.from.unwrap().name.as_deref(), Some("Teste Ção"));
        assert_eq!(s.to[0].email, "b@example.org");
        assert_eq!(s.date, Some(1_700_000_000));
        assert!(!s.has_attachments);
    }

    #[test]
    fn summarize_threading_headers_and_garbage() {
        let raw = b"Message-ID: <x@y>\r\nIn-Reply-To: <p@y>\r\nReferences: <a@y> <p@y>\r\nSubject: =?utf-8?q?Ol=C3=A1?=\r\n\r\ncorpo\r\n";
        let s = summarize(raw);
        assert_eq!(s.message_id.as_deref(), Some("x@y"));
        assert_eq!(s.in_reply_to.as_deref(), Some("p@y"));
        assert_eq!(s.references, vec!["a@y".to_string(), "p@y".to_string()]);
        assert_eq!(s.subject.as_deref(), Some("Olá"));
        assert_eq!(summarize(b""), HeaderSummary::default());
        let _ = summarize(&[0xff; 64]);
    }

    #[test]
    fn clip_respects_char_boundaries() {
        assert_eq!(clip("ããã", 3), "ã");
    }
}
