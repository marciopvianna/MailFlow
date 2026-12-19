//! MIME: resumo de cabeçalhos para indexar (mail-parser) e montagem de
//! mensagens novas (mail-builder). O `.eml` original nunca é reescrito: o
//! resumo é derivado e pode ser refeito a qualquer momento.

use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address as BAddress;
use mail_builder::headers::content_type::ContentType;
use mail_builder::headers::date::Date;
use mail_builder::mime::MimePart;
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
    MessageParser::default()
        .parse(raw)
        .map(|m| summarize_parsed(&m))
        .unwrap_or_default()
}

fn summarize_parsed(msg: &mail_parser::Message<'_>) -> HeaderSummary {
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

/// Resumo completo para montar conversas e indexar a busca (Fase 3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extracted {
    pub summary: HeaderSummary,
    /// Começo do texto, sem linhas citadas (`>`) e com espaços colapsados.
    pub snippet: String,
    /// Texto do corpo (HTML convertido), cortado em `max_text` bytes.
    pub text: String,
    /// Primeiro anexo (nome, tamanho decodificado) e quantos há.
    pub first_attachment: Option<(String, u64)>,
    pub attachments: u32,
    /// Convite ou resposta de reunião (`text/calendar`), se houver.
    pub calendar: Option<crate::ical::Event>,
}

pub const SNIPPET_CHARS: usize = 200;
/// Texto do corpo levado à busca (o `.eml` inteiro continua guardado).
pub const MAX_SEARCH_TEXT: usize = 64 * 1024;
/// Nomes de anexo por mensagem levados à busca.
const MAX_SEARCH_FILES: usize = 100;

/// Texto do corpo: partes de texto em ordem, HTML convertido em texto.
fn text_of(msg: &mail_parser::Message<'_>, max: usize) -> String {
    let mut out = String::new();
    for (meta, part) in msg.text_body().zip(msg.text_bodies()) {
        // Convite sem corpo: o código do calendário não é texto para ler.
        if meta.is_content_type("text", "calendar") {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&part);
        if out.len() >= max {
            break;
        }
    }
    clip(&out.replace("\r\n", "\n"), max)
}

/// Prévia: ignora linhas citadas e colapsa espaços.
pub fn snippet_of(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('>') {
            continue;
        }
        for word in l.split_whitespace() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(word);
        }
        if out.chars().count() >= SNIPPET_CHARS {
            break;
        }
    }
    out.chars().take(SNIPPET_CHARS).collect()
}

/// O convite da mensagem. O mesmo evento costuma vir duas vezes (parte
/// `text/calendar` e anexo `.ics`): vale a primeira que pede algo.
fn calendar_of(msg: &mail_parser::Message<'_>) -> Option<crate::ical::Event> {
    const MAX_PARTS: usize = 10;
    let mut first = None;
    for p in msg
        .root()
        .parts()
        .filter(|p| {
            p.is_content_type("text", "calendar")
                || p.is_content_type("application", "ics")
                || p.attachment_name()
                    .is_some_and(|n| n.to_ascii_lowercase().ends_with(".ics"))
        })
        .take(MAX_PARTS)
    {
        let hint = p.content_type().and_then(|c| c.attribute("method"));
        let event = match p.text() {
            Some(t) => crate::ical::parse(t.as_bytes(), hint),
            None => crate::ical::parse(&p.decoded(), hint),
        };
        match event {
            Some(e) if e.method != crate::ical::Method::Publish => return Some(e),
            Some(e) => {
                first.get_or_insert(e);
            }
            None => {}
        }
    }
    first
}

/// Cabeçalhos, prévia, texto e anexos de uma vez (uma leitura do `.eml`).
pub fn extract(raw: &[u8], max_text: usize) -> Extracted {
    let Some(msg) = MessageParser::default().parse(raw) else {
        return Extracted::default();
    };
    let text = text_of(&msg, max_text);
    let mut first_attachment = None;
    let mut attachments = 0u32;
    for a in msg.attachments() {
        attachments += 1;
        if first_attachment.is_none() {
            let name = a
                .attachment_name()
                .map(|n| clip(n.trim(), 255))
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "anexo".to_string());
            first_attachment = Some((name, a.decoded_len() as u64));
        }
    }
    Extracted {
        summary: summarize_parsed(&msg),
        snippet: snippet_of(&crate::clean::conversational(&text).text),
        text,
        first_attachment,
        attachments,
        calendar: calendar_of(&msg),
    }
}

/// Texto do corpo e nomes de todos os anexos, para a busca.
pub fn search_text(raw: &[u8], max: usize) -> (String, Vec<String>) {
    let Some(msg) = MessageParser::default().parse(raw) else {
        return Default::default();
    };
    let files = msg
        .attachments()
        .filter_map(|a| a.attachment_name().map(|n| clip(n.trim(), 255)))
        .filter(|n| !n.is_empty())
        .take(MAX_SEARCH_FILES)
        .collect();
    (text_of(&msg, max), files)
}

/// Texto conversacional para a linha do tempo (sem histórico nem assinatura).
pub fn conversation_text(raw: &[u8], max: usize) -> crate::clean::Clean {
    crate::clean::conversational(&body_text(raw, max))
}

/// Só o texto do corpo, para exibir na conversa (o HTML isolado vem depois).
pub fn body_text(raw: &[u8], max: usize) -> String {
    MessageParser::default()
        .parse(raw)
        .map(|m| text_of(&m, max))
        .unwrap_or_default()
}

/// Acrescenta a assinatura depois do delimitador padrão `-- ` (RFC 3676
/// §4.3), que os leitores de e-mail reconhecem e o MailFlow corta na conversa.
pub fn with_signature(text: &str, signature: &str) -> String {
    let sig = signature.trim_matches('\n');
    if sig.trim().is_empty() {
        return text.to_string();
    }
    format!("{}\n\n-- \n{sig}", text.trim_end())
}

/// Mensagem nova em texto simples (Fase 2: envio de teste; o editor completo é da Fase 3).
#[derive(Debug, Clone)]
pub struct Draft {
    pub from: Addr,
    pub to: Vec<String>,
    pub subject: String,
    pub text: String,
    /// Versão HTML (multipart/alternative com o texto), quando há assinatura HTML.
    pub html: Option<String>,
    pub cc: Vec<String>,
    /// Resposta: Message-ID respondido e a cadeia `References`.
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub attachments: Vec<crate::compose::OriginalAttachment>,
    /// Resposta a convite (RFC 6047): vai ao lado do texto, como alternativa.
    pub calendar_reply: Option<String>,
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
    let message_id = format!("{message_uuid}@{domain}");
    let from = BAddress::new_address(draft.from.name.as_deref(), draft.from.email.as_str());
    let list = |l: &[String]| -> BAddress<'static> {
        BAddress::new_list(
            l.iter()
                .map(|e| BAddress::new_address(None::<String>, e.clone()))
                .collect(),
        )
    };
    let mut builder = MessageBuilder::new()
        .message_id(message_id.as_str())
        .date(Date::new(now))
        .from(from)
        .subject(draft.subject.as_str())
        .text_body(draft.text.as_str());
    if let Some(html) = &draft.html {
        builder = builder.html_body(html.as_str());
    }
    if !draft.to.is_empty() {
        builder = builder.to(list(&draft.to));
    } else if draft.cc.is_empty() {
        // Só Cco: os destinatários não aparecem em lugar nenhum da mensagem.
        builder = builder.to(BAddress::new_group(
            Some("undisclosed-recipients"),
            Vec::new(),
        ));
    }
    if !draft.cc.is_empty() {
        builder = builder.cc(list(&draft.cc));
    }
    if let Some(irt) = &draft.in_reply_to {
        builder = builder.in_reply_to(irt.as_str());
    }
    if !draft.references.is_empty() {
        builder = builder.references(draft.references.clone());
    }
    for a in &draft.attachments {
        builder = builder.attachment(a.content_type.as_str(), a.name.as_str(), a.data.as_slice());
    }
    if let Some(ics) = &draft.calendar_reply {
        builder = builder.body(MimePart::new(
            "multipart/alternative",
            vec![
                MimePart::new("text/plain", draft.text.as_str()),
                MimePart::new(
                    ContentType::new("text/calendar")
                        .attribute("method", "REPLY")
                        .attribute("charset", "utf-8"),
                    ics.as_str(),
                ),
            ],
        ));
    }
    let raw = builder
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
    fn extract_text_snippet_and_attachment() {
        let raw = concat!(
            "Message-ID: <a@x>\r\nIn-Reply-To: <p@x>\r\nReferences: <r@x> <p@x>\r\n",
            "Subject: Re: teste\r\nFrom: A <a@x.org>\r\nMIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=b\r\n\r\n",
            "--b\r\nContent-Type: text/html; charset=utf-8\r\n\r\n",
            "<p>Olá   <b>mundo</b></p><blockquote>x</blockquote>\r\n",
            "--b\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"r.pdf\"\r\n",
            "Content-Transfer-Encoding: base64\r\n\r\nAAECAw==\r\n--b--\r\n"
        );
        let e = extract(raw.as_bytes(), 1000);
        assert_eq!(e.summary.references, vec!["r@x", "p@x"]);
        assert_eq!(e.summary.in_reply_to.as_deref(), Some("p@x"));
        assert!(e.text.contains("mundo"));
        assert!(e.snippet.starts_with("Olá mundo"));
        assert_eq!(e.first_attachment, Some(("r.pdf".into(), 4)));
        assert_eq!(e.attachments, 1);
        // Corte respeita UTF-8.
        assert!(extract("Subject: x\r\n\r\nçççç".as_bytes(), 3).text.len() <= 3);
        assert_eq!(snippet_of("> citado\nnovo  texto\n\nfim"), "novo texto fim");
        assert_eq!(extract(b"", 10), Extracted::default());
    }

    #[test]
    fn hidden_recipients_leave_no_trace_in_headers() {
        let d = Draft {
            from: Addr {
                name: None,
                email: "a@example.org".into(),
            },
            to: vec![],
            subject: "x".into(),
            text: "y".into(),
            html: None,
            cc: vec![],
            in_reply_to: None,
            references: vec![],
            attachments: vec![],
            calendar_reply: None,
        };
        let raw = build(&d, "0b1e8f4e-0000-4000-8000-000000000002", 1)
            .unwrap()
            .raw;
        let text = String::from_utf8_lossy(&raw).to_lowercase();
        assert!(text.contains("undisclosed-recipients"), "{text}");
        assert!(!text.contains("bcc:"));
        assert!(summarize(&raw).to.is_empty());
        let only_cc = Draft {
            cc: vec!["c@example.org".into()],
            ..d
        };
        let raw = build(&only_cc, "0b1e8f4e-0000-4000-8000-000000000003", 1)
            .unwrap()
            .raw;
        assert!(!String::from_utf8_lossy(&raw).contains("undisclosed"));
        assert_eq!(summarize(&raw).cc[0].email, "c@example.org");
    }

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
            html: None,
            cc: vec![],
            in_reply_to: None,
            references: vec![],
            attachments: vec![],
            calendar_reply: None,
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
    fn build_with_html_is_multipart_alternative() {
        let d = Draft {
            from: Addr {
                name: None,
                email: "a@example.org".into(),
            },
            to: vec!["b@example.org".into()],
            subject: "x".into(),
            text: "oi\n\n-- \nFulano".into(),
            html: Some("<p>oi</p><div>Fulano</div>".into()),
            cc: vec!["c@example.org".into()],
            in_reply_to: Some("p@example.org".into()),
            references: vec!["r@example.org".into(), "p@example.org".into()],
            attachments: vec![crate::compose::OriginalAttachment {
                name: "a.pdf".into(),
                content_type: "application/pdf".into(),
                data: b"ABC".to_vec(),
            }],
            calendar_reply: None,
        };
        let b = build(&d, "0b1e8f4e-0000-4000-8000-000000000002", 1_700_000_000).unwrap();
        let msg = MessageParser::default().parse(&b.raw).unwrap();
        // Com anexo: multipart/mixed contendo o multipart/alternative.
        let raw_s = String::from_utf8_lossy(&b.raw);
        assert!(raw_s.contains("multipart/mixed") && raw_s.contains("multipart/alternative"));
        assert_eq!(
            msg.body_text(0).unwrap().replace("\r\n", "\n").trim_end(),
            "oi\n\n-- \nFulano"
        );
        assert!(msg.body_html(0).unwrap().contains("<div>Fulano</div>"));
        // A conversa usa a parte texto: a assinatura some.
        assert_eq!(conversation_text(&b.raw, 1024).text, "oi");
        let s = summarize(&b.raw);
        assert_eq!(s.in_reply_to.as_deref(), Some("p@example.org"));
        assert_eq!(s.references, vec!["r@example.org", "p@example.org"]);
        assert_eq!(s.cc[0].email, "c@example.org");
        assert!(s.has_attachments);
        let e = extract(&b.raw, 1024);
        assert_eq!(e.first_attachment, Some(("a.pdf".into(), 3)));
    }

    #[test]
    fn calendar_invite_and_reply_travel_by_mail() {
        let ics = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:u\r\n\
                   DTSTART:20261221T100000Z\r\nSUMMARY:Reunião\r\nORGANIZER:mailto:ana@x.org\r\n\
                   END:VEVENT\r\nEND:VCALENDAR\r\n";
        // Só o calendário, sem texto: o código não vira prévia.
        let raw = format!(
            "From: ana@x.org\r\nSubject: c\r\nMIME-Version: 1.0\r\n\
             Content-Type: text/calendar; charset=utf-8; method=REQUEST\r\n\r\n{ics}"
        );
        let e = extract(raw.as_bytes(), 1000);
        let ev = e.calendar.expect("convite");
        assert_eq!(ev.summary, "Reunião");
        assert_eq!((e.snippet.as_str(), e.text.as_str()), ("", ""));
        // Anexo .ics genérico também conta.
        let raw = format!(
            "From: ana@x.org\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n\
             --b\r\nContent-Type: text/plain\r\n\r\noi\r\n--b\r\n\
             Content-Type: application/octet-stream; name=\"Convite.ICS\"\r\n\
             Content-Disposition: attachment; filename=\"Convite.ICS\"\r\n\r\n{ics}\r\n--b--\r\n"
        );
        let e = extract(raw.as_bytes(), 1000);
        assert_eq!(e.snippet, "oi");
        assert!(e.calendar.is_some());

        let reply = ev
            .reply(
                "eu@x.org",
                None,
                crate::ical::Partstat::Accepted,
                1_700_000_000,
            )
            .unwrap();
        let b = build(
            &Draft {
                from: Addr {
                    name: None,
                    email: "eu@x.org".into(),
                },
                to: vec!["ana@x.org".into()],
                subject: "Aceito: Reunião".into(),
                text: "Aceitou".into(),
                html: None,
                cc: vec![],
                in_reply_to: None,
                references: vec![],
                attachments: vec![],
                calendar_reply: Some(reply),
            },
            "0b1e8f4e-0000-4000-8000-000000000003",
            1_700_000_000,
        )
        .unwrap();
        let text = String::from_utf8_lossy(&b.raw);
        assert!(text.contains("multipart/alternative"), "{text}");
        assert!(text.to_lowercase().contains("method=\"reply\""), "{text}");
        let back = extract(&b.raw, 1000);
        assert_eq!(back.snippet, "Aceitou");
        let r = back.calendar.unwrap();
        assert_eq!(r.method, crate::ical::Method::Reply);
        assert_eq!(
            r.attendees[0].partstat,
            Some(crate::ical::Partstat::Accepted)
        );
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

    #[test]
    fn signature_goes_after_standard_delimiter() {
        assert_eq!(with_signature("Oi\n\n", ""), "Oi\n\n");
        assert_eq!(
            with_signature("Oi\n", "Fulano\nCargo"),
            "Oi\n\n-- \nFulano\nCargo"
        );
        let c = crate::clean::conversational(&with_signature("Oi, tudo bem?", "Fulano\nCargo"));
        assert_eq!(c.text, "Oi, tudo bem?");
    }
}
