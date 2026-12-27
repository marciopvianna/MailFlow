//! Responder, responder a todos e encaminhar (Fase 3, ADR 0012).
//!
//! Tudo é derivado do `.eml` original (nunca da UI): destinatários,
//! assunto, `In-Reply-To`/`References` para a resposta continuar na mesma
//! conversa no destinatário, e a citação (texto com `> ` e HTML em
//! `<blockquote>`), como fazem Gmail e Outlook. O HTML citado passa pela
//! mesma limpeza de envio da assinatura.

use std::collections::HashSet;

use mail_parser::MessageParser;
use serde::{Deserialize, Serialize};

use mailflow_core::Lang;

use crate::mime::Addr;

/// Limites do que é citado (o original completo continua no `.eml`).
const MAX_QUOTE_TEXT: usize = 256 * 1024;
const MAX_QUOTE_HTML: usize = 1024 * 1024;
const MAX_REFS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Reply,
    ReplyAll,
    Forward,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AttachmentMeta {
    pub name: String,
    pub size: u64,
}

/// Anexo do original, com os bytes (só no backend; nunca vai ao IPC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginalAttachment {
    pub name: String,
    pub content_type: String,
    pub data: Vec<u8>,
}

/// Rascunho inicial de resposta/encaminhamento.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Prepared {
    pub to: Vec<Addr>,
    pub cc: Vec<Addr>,
    pub subject: String,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub quote_text: String,
    pub quote_html: String,
    /// Anexos do original (encaminhar os inclui).
    pub attachments: Vec<AttachmentMeta>,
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
            let email = m.address()?.trim().to_string();
            (!email.is_empty()).then(|| Addr {
                name: m
                    .name()
                    .map(|n| n.trim().to_string())
                    .filter(|n| !n.is_empty()),
                email,
            })
        })
        .take(100)
        .collect()
}

fn clip(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Remove endereços repetidos (sem diferenciar maiúsculas) e os que já
/// estão em `skip` (o próprio usuário, ou quem já está em Para).
fn dedupe(list: Vec<Addr>, skip: &mut HashSet<String>) -> Vec<Addr> {
    list.into_iter()
        .filter(|a| skip.insert(a.email.to_lowercase()))
        .collect()
}

fn has_prefix(subject: &str, prefixes: &[&str]) -> bool {
    let s = subject.trim_start().to_lowercase();
    prefixes.iter().any(|p| s.starts_with(p))
}

/// Assunto da resposta ou do encaminhamento, sem empilhar prefixos.
fn subject_for(mode: Mode, original: &str, lang: Lang) -> String {
    let original = original.trim();
    match mode {
        Mode::Reply | Mode::ReplyAll => {
            if has_prefix(original, &["re:", "res:", "ref:"]) {
                original.to_string()
            } else {
                format!("Re: {original}")
            }
        }
        Mode::Forward => {
            if has_prefix(original, &["enc:", "fwd:", "fw:", "tr:", "rv:", "reenv:"]) {
                original.to_string()
            } else {
                format!("{}: {original}", lang.pick("Enc", "Fwd", "RV"))
            }
        }
    }
}

fn fmt_addr(a: &Addr) -> String {
    match &a.name {
        Some(n) => format!("{n} <{}>", a.email),
        None => a.email.clone(),
    }
}

fn fmt_list(l: &[Addr]) -> String {
    l.iter().map(fmt_addr).collect::<Vec<_>>().join(", ")
}

/// Data no fuso do próprio cabeçalho: "18/12/2026 14:03". Em inglês, ano
/// primeiro: dia e mês trocam de lugar entre os países.
fn fmt_date(d: &mail_parser::DateTime, lang: Lang) -> String {
    if lang == Lang::En {
        return format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            d.year, d.month, d.day, d.hour, d.minute
        );
    }
    format!(
        "{:02}/{:02}/{:04} {:02}:{:02}",
        d.day, d.month, d.year, d.hour, d.minute
    )
}

/// Monta o rascunho inicial a partir do `.eml` original. `me` é o endereço
/// da conta que vai responder (sai das listas de destinatários).
pub fn prepare(raw: &[u8], mode: Mode, me: &str) -> Option<Prepared> {
    prepare_in(raw, mode, me, mailflow_core::lang::lang())
}

fn prepare_in(raw: &[u8], mode: Mode, me: &str, lang: Lang) -> Option<Prepared> {
    let msg = MessageParser::default().parse(raw)?;
    let me = me.trim().to_lowercase();
    let from = addrs(msg.from());
    let reply_to = addrs(msg.reply_to());
    let to = addrs(msg.to());
    let cc = addrs(msg.cc());
    let sent_by_me = from.iter().any(|a| a.email.to_lowercase() == me);

    let (to_out, cc_out) = match mode {
        Mode::Forward => (Vec::new(), Vec::new()),
        Mode::Reply | Mode::ReplyAll => {
            // Responder a algo que eu enviei vai de novo para quem recebeu.
            let primary = if sent_by_me {
                to.clone()
            } else if !reply_to.is_empty() {
                reply_to.clone()
            } else {
                from.clone()
            };
            let mut seen: HashSet<String> = HashSet::from([me.clone()]);
            let to_out = dedupe(primary, &mut seen);
            let cc_out = if mode == Mode::ReplyAll {
                let mut rest = Vec::new();
                if !sent_by_me {
                    rest.extend(to.iter().cloned());
                }
                rest.extend(cc.iter().cloned());
                dedupe(rest, &mut seen)
            } else {
                Vec::new()
            };
            (to_out, cc_out)
        }
    };

    let message_id = msg.message_id().and_then(clean_id);
    let (in_reply_to, references) = match mode {
        Mode::Forward => (None, Vec::new()),
        _ => {
            let mut refs: Vec<String> = msg
                .references()
                .map(|l| l.iter().filter_map(clean_id).collect())
                .unwrap_or_default();
            if refs.is_empty()
                && let Some(p) = msg
                    .in_reply_to()
                    .and_then(|l| l.iter().next().and_then(clean_id))
            {
                refs.push(p);
            }
            if let Some(id) = &message_id {
                refs.retain(|r| r != id);
                refs.push(id.clone());
            }
            // Mantém a raiz e as mais recentes (RFC 5322 §3.6.4).
            if refs.len() > MAX_REFS {
                let root = refs[0].clone();
                let tail = refs.split_off(refs.len() - (MAX_REFS - 1));
                refs = std::iter::once(root).chain(tail).collect();
            }
            (message_id.clone(), refs)
        }
    };

    // Texto e HTML do original.
    let mut text = String::new();
    for t in msg.text_bodies() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&t);
        if text.len() >= MAX_QUOTE_TEXT {
            break;
        }
    }
    let text = clip(&text.replace("\r\n", "\n"), MAX_QUOTE_TEXT)
        .trim_end()
        .to_string();
    let has_html = msg.html_body().any(|p| p.is_content_type("text", "html"));
    let html_inner = if has_html {
        let mut h = String::new();
        for b in msg.html_bodies() {
            h.push_str(&b);
            if h.len() >= MAX_QUOTE_HTML {
                break;
            }
        }
        crate::html::sanitize_signature(clip(&h, MAX_QUOTE_HTML))
    } else {
        escape(&text).replace('\n', "<br>\n")
    };

    let subject = msg.subject().unwrap_or("").trim().to_string();
    let date = msg.date().map(|d| fmt_date(&d, lang));
    let who = from
        .first()
        .map(fmt_addr)
        .unwrap_or_else(|| lang.pick("alguém", "someone", "alguien").into());

    let (quote_text, quote_html) = match mode {
        Mode::Reply | Mode::ReplyAll => {
            let head = match &date {
                Some(d) => match lang {
                    Lang::Pt => format!("Em {d}, {who} escreveu:"),
                    Lang::En => format!("On {d}, {who} wrote:"),
                    Lang::Es => format!("El {d}, {who} escribió:"),
                },
                None => format!("{who} {}:", lang.pick("escreveu", "wrote", "escribió")),
            };
            let quoted: Vec<String> = text
                .lines()
                .map(|l| {
                    if l.is_empty() {
                        ">".into()
                    } else {
                        format!("> {l}")
                    }
                })
                .collect();
            (
                format!("{head}\n{}", quoted.join("\n")),
                format!(
                    "<div class=\"mailflow_quote\"><div>{}</div>\
<blockquote style=\"margin:0 0 0 .8ex;border-left:1px solid #ccc;padding-left:1ex\">{html_inner}</blockquote></div>",
                    escape(&head)
                ),
            )
        }
        Mode::Forward => {
            let mut head = vec![
                lang.pick(
                    "---------- Mensagem encaminhada ----------",
                    "---------- Forwarded message ----------",
                    "---------- Mensaje reenviado ----------",
                )
                .to_string(),
            ];
            head.push(format!("{}: {who}", lang.pick("De", "From", "De")));
            if let Some(d) = &date {
                head.push(format!("{}: {d}", lang.pick("Data", "Date", "Fecha")));
            }
            head.push(format!(
                "{}: {subject}",
                lang.pick("Assunto", "Subject", "Asunto")
            ));
            if !to.is_empty() {
                head.push(format!(
                    "{}: {}",
                    lang.pick("Para", "To", "Para"),
                    fmt_list(&to)
                ));
            }
            if !cc.is_empty() {
                head.push(format!("Cc: {}", fmt_list(&cc)));
            }
            let html_head = head
                .iter()
                .map(|l| escape(l))
                .collect::<Vec<_>>()
                .join("<br>\n");
            (
                format!("{}\n\n{text}", head.join("\n")),
                format!(
                    "<div class=\"mailflow_forward\"><div>{html_head}</div><br>{html_inner}</div>"
                ),
            )
        }
    };

    let attachments = msg
        .attachments()
        .filter(|a| !(a.is_inline() && a.content_id().is_some()))
        .map(|a| AttachmentMeta {
            name: attachment_name(&a),
            size: a.decoded_len() as u64,
        })
        .collect();

    Some(Prepared {
        to: to_out,
        cc: cc_out,
        subject: subject_for(mode, &subject, lang),
        in_reply_to,
        references,
        quote_text,
        quote_html,
        attachments,
    })
}

fn attachment_name(a: &mail_parser::MessagePart<'_>) -> String {
    a.attachment_name()
        .map(|n| clip(n.trim(), 255).replace(['/', '\\', '\r', '\n', '\0'], "_"))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "anexo".to_string())
}

/// Anexo que o usuário precisa ver: tudo menos a imagem embutida no corpo
/// (logo de assinatura, por exemplo), que aparece em "Ver original".
fn listed(a: &mail_parser::MessagePart<'_>) -> bool {
    let image = a
        .content_type()
        .is_some_and(|c| c.ctype().eq_ignore_ascii_case("image"));
    !(image && a.is_inline() && a.content_id().is_some())
}

/// Nomes e tamanhos, na mesma ordem de [`original_attachments`].
pub fn attachment_list(raw: &[u8]) -> Vec<AttachmentMeta> {
    let Some(msg) = MessageParser::default().parse(raw) else {
        return Vec::new();
    };
    msg.attachments()
        .filter(listed)
        .map(|a| AttachmentMeta {
            name: attachment_name(&a),
            size: a.decoded().len() as u64,
        })
        .collect()
}

/// Anexos do original com os bytes, para encaminhar.
pub fn original_attachments(raw: &[u8]) -> Vec<OriginalAttachment> {
    let Some(msg) = MessageParser::default().parse(raw) else {
        return Vec::new();
    };
    msg.attachments()
        .filter(listed)
        .map(|a| OriginalAttachment {
            name: attachment_name(&a),
            content_type: a
                .content_type()
                .map(|c| match c.subtype() {
                    Some(sub) => format!("{}/{}", c.ctype(), sub),
                    None => c.ctype().to_string(),
                })
                .unwrap_or_else(|| "application/octet-stream".into()),
            data: a.decoded().into_owned(),
        })
        .collect()
}

/// Tipo MIME pelo nome do arquivo (anexos escolhidos pelo usuário).
pub fn content_type_for(name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "txt" | "log" => "text/plain",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "zip" => "application/zip",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "ics" => "text/calendar",
        "eml" => "message/rfc822",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "eu@example.test";

    fn mail(extra: &str, body: &str) -> Vec<u8> {
        format!(
            "Message-ID: <m3@example.test>\r\nReferences: <m1@example.test> <m2@example.test>\r\n\
From: Ana <ana@example.test>\r\nTo: Eu <eu@example.test>, bia@example.test\r\n\
Cc: carlos@example.test, EU@example.test\r\nSubject: Projeto\r\n\
Date: Thu, 18 Dec 2026 14:03:00 -0300\r\n{extra}\r\n{body}"
        )
        .into_bytes()
    }

    #[test]
    fn reply_goes_to_sender_with_threading_headers() {
        let p = prepare(&mail("", "Oi\r\n\r\nTudo bem?\r\n"), Mode::Reply, ME).unwrap();
        assert_eq!(p.to.len(), 1);
        assert_eq!(p.to[0].email, "ana@example.test");
        assert!(p.cc.is_empty());
        assert_eq!(p.subject, "Re: Projeto");
        assert_eq!(p.in_reply_to.as_deref(), Some("m3@example.test"));
        assert_eq!(
            p.references,
            vec!["m1@example.test", "m2@example.test", "m3@example.test"]
        );
        assert!(p.quote_text.starts_with(
            "Em 18/12/2026 14:03, Ana <ana@example.test> escreveu:\n> Oi\n>\n> Tudo bem?"
        ));
        assert!(p.quote_html.contains("<blockquote"));
        // A conversa do MailFlow esconde a citação.
        let full = format!("Resposta\n\n{}", p.quote_text);
        assert_eq!(crate::clean::conversational(&full).text, "Resposta");
    }

    #[test]
    fn reply_all_excludes_me_and_duplicates() {
        let p = prepare(&mail("", "x\r\n"), Mode::ReplyAll, ME).unwrap();
        let to: Vec<_> = p.to.iter().map(|a| a.email.as_str()).collect();
        let cc: Vec<_> = p.cc.iter().map(|a| a.email.as_str()).collect();
        assert_eq!(to, ["ana@example.test"]);
        assert_eq!(cc, ["bia@example.test", "carlos@example.test"]);
    }

    #[test]
    fn reply_to_header_is_respected() {
        let p = prepare(
            &mail("Reply-To: lista@example.test\r\n", "x\r\n"),
            Mode::Reply,
            ME,
        )
        .unwrap();
        assert_eq!(p.to[0].email, "lista@example.test");
    }

    #[test]
    fn replying_to_my_own_message_goes_to_its_recipients() {
        let raw = b"Message-ID: <a@x>\r\nFrom: eu@example.test\r\nTo: ana@example.test\r\nSubject: Re: Oi\r\n\r\nx\r\n";
        let p = prepare(raw, Mode::Reply, ME).unwrap();
        assert_eq!(p.to[0].email, "ana@example.test");
        assert_eq!(p.subject, "Re: Oi");
    }

    #[test]
    fn forward_has_no_recipients_nor_threading_and_lists_attachments() {
        let raw = b"Message-ID: <f@x>\r\nFrom: Ana <ana@example.test>\r\nTo: eu@example.test\r\nSubject: RES: Contrato\r\n\
MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nSegue.\r\n\
--b\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"c.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nQUJD\r\n--b--\r\n";
        let p = prepare(raw, Mode::Forward, ME).unwrap();
        assert!(p.to.is_empty() && p.cc.is_empty());
        assert!(p.in_reply_to.is_none() && p.references.is_empty());
        assert_eq!(p.subject, "Enc: RES: Contrato");
        assert!(
            p.quote_text.starts_with(
                "---------- Mensagem encaminhada ----------\nDe: Ana <ana@example.test>"
            )
        );
        assert!(p.quote_text.contains("Segue."));
        assert_eq!(
            p.attachments,
            vec![AttachmentMeta {
                name: "c.pdf".into(),
                size: 3
            }]
        );
        let a = original_attachments(raw);
        assert_eq!(a[0].data, b"ABC");
        assert_eq!(a[0].content_type, "application/pdf");
    }

    #[test]
    fn subjects_do_not_stack_prefixes() {
        assert_eq!(subject_for(Mode::Reply, "RES: x", Lang::Pt), "RES: x");
        assert_eq!(subject_for(Mode::Reply, "Re: x", Lang::Pt), "Re: x");
        assert_eq!(subject_for(Mode::Forward, "Fwd: x", Lang::Pt), "Fwd: x");
        assert_eq!(subject_for(Mode::Forward, "x", Lang::Pt), "Enc: x");
    }

    #[test]
    fn quoted_html_is_sanitized() {
        let raw =
            b"Message-ID: <h@x>\r\nFrom: a@example.test\r\nSubject: s\r\nMIME-Version: 1.0\r\n\
Content-Type: text/html\r\n\r\n<p onclick=\"x()\">Ol\xc3\xa1</p><script>alert(1)</script>\r\n";
        let p = prepare(raw, Mode::Reply, ME).unwrap();
        assert!(p.quote_html.contains("<p>Olá</p>"));
        assert!(!p.quote_html.contains("script") && !p.quote_html.contains("onclick"));
    }

    #[test]
    fn references_are_capped_keeping_root() {
        let refs: Vec<String> = (0..40).map(|i| format!("<r{i}@x>")).collect();
        let raw = format!(
            "Message-ID: <last@x>\r\nReferences: {}\r\nFrom: a@b.test\r\n\r\nx\r\n",
            refs.join(" ")
        );
        let p = prepare(raw.as_bytes(), Mode::Reply, ME).unwrap();
        assert_eq!(p.references.len(), MAX_REFS);
        assert_eq!(p.references[0], "r0@x");
        assert_eq!(p.references.last().unwrap(), "last@x");
    }

    #[test]
    fn attachment_list_matches_saved_order_and_hides_body_images() {
        let raw = b"From: a@x.org\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n\
--b\r\nContent-Type: text/plain\r\n\r\noi\r\n\
--b\r\nContent-Type: image/png; name=logo.png\r\nContent-ID: <l>\r\nContent-Disposition: inline\r\n\r\nL\r\n\
--b\r\nContent-Type: application/pdf; name=a.pdf\r\nContent-ID: <p>\r\nContent-Disposition: inline\r\n\r\nPDF\r\n\
--b\r\nContent-Type: image/png; name=foto.png\r\nContent-Disposition: attachment\r\n\r\nFOTO\r\n--b--\r\n";
        let list = attachment_list(raw);
        let names: Vec<_> = list.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["a.pdf", "foto.png"]);
        let full = original_attachments(raw);
        assert_eq!(full.len(), 2);
        for (m, o) in list.iter().zip(&full) {
            assert_eq!(
                (m.name.as_str(), m.size),
                (o.name.as_str(), o.data.len() as u64)
            );
        }
    }

    #[test]
    fn quote_and_prefix_follow_the_language() {
        let raw = mail("", "Hola\r\n");
        let p = prepare_in(&raw, Mode::Reply, ME, Lang::En).unwrap();
        assert!(
            p.quote_text
                .starts_with("On 2026-12-18 14:03, Ana <ana@example.test> wrote:\n> Hola"),
            "{}",
            p.quote_text
        );
        let p = prepare_in(&raw, Mode::Forward, ME, Lang::Es).unwrap();
        assert_eq!(p.subject, "RV: Projeto");
        assert!(
            p.quote_text
                .contains("Fecha: 18/12/2026 14:03\nAsunto: Projeto\nPara: ")
        );
        // O que o app escreve, o próprio app sabe esconder na conversa.
        for lang in [Lang::Pt, Lang::En, Lang::Es] {
            for mode in [Mode::Reply, Mode::Forward] {
                let q = prepare_in(&raw, mode, ME, lang).unwrap().quote_text;
                let c = crate::clean::conversational(&format!("Certo.\n\n{q}"));
                assert_eq!(c.text, "Certo.", "{lang:?} {mode:?}");
            }
        }
    }
}
