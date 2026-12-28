//! E-mails montados: avisos automáticos, boletins e ofertas, em que o desenho
//! faz parte do conteúdo (ADR 0031). A conversa os mostra como foram enviados,
//! no visualizador isolado; os demais continuam como texto.

use mail_parser::{Message, MessageParser};

/// Domínio de quem enviou, se a mensagem é um e-mail montado.
///
/// Exige um sinal de envio automático **e** desenho no HTML: assinatura com
/// tabela e imagem numa mensagem comum não basta.
pub fn sender_domain(raw: &[u8]) -> Option<String> {
    let msg = MessageParser::default().parse(raw)?;
    if !msg.html_body().any(|p| p.is_content_type("text", "html")) {
        return None;
    }
    let from = msg.from()?.first()?.address()?.to_ascii_lowercase();
    let (local, domain) = from.rsplit_once('@')?;
    let robot = [
        "noreply",
        "no-reply",
        "no_reply",
        "donotreply",
        "newsletter",
    ]
    .iter()
    .any(|w| local.contains(w));
    if domain.is_empty() || !(robot || automatic(&msg)) {
        return None;
    }
    let html: String = msg.html_bodies().collect();
    // Lista de discussão: gente escrevendo para gente; só com muito desenho.
    let people = header(&msg, "List-Post").is_some() || header(&msg, "In-Reply-To").is_some();
    let (tables, images) = layout(&html);
    let designed = tables >= 3 || (!people && (tables >= 1 || images >= 1));
    designed.then(|| domain.to_string())
}

/// Página de cancelamento informada pela empresa (RFC 2369), só por HTTPS.
pub fn unsubscribe(msg: &Message<'_>) -> Option<String> {
    let v = header(msg, "List-Unsubscribe")?;
    v.split('<')
        .skip(1)
        .filter_map(|p| p.split_once('>'))
        .map(|(u, _)| u.split_whitespace().collect::<String>())
        .find(|u| u.starts_with("https://") && web_link(u))
}

/// Endereço que pode ir para o navegador: `http`/`https`, sem caracteres que
/// o sistema interprete de outro jeito.
pub fn web_link(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    let rest = if lower.starts_with("https://") {
        &url[8..]
    } else if lower.starts_with("http://") {
        &url[7..]
    } else {
        return false;
    };
    url.len() <= 8 * 1024
        && !rest.is_empty()
        && !rest.starts_with(['/', '\\', '?', '#'])
        && !url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '<' | '>' | '\\'))
}

fn header<'a>(msg: &'a Message<'_>, name: &str) -> Option<&'a str> {
    msg.headers()
        .iter()
        .find(|h| h.raw_name().eq_ignore_ascii_case(name))
        .and_then(|h| std::str::from_utf8(h.raw_value()).ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

fn automatic(msg: &Message<'_>) -> bool {
    let is = |name: &str, f: &dyn Fn(&str) -> bool| {
        header(msg, name).is_some_and(|v| f(&v.to_ascii_lowercase()))
    };
    is("List-Unsubscribe", &|_| true)
        || is("List-Id", &|_| true)
        || is("Feedback-Id", &|_| true)
        || is("Precedence", &|v| matches!(v, "bulk" | "list" | "junk"))
        || is("Auto-Submitted", &|v| v != "no")
}

/// Tabelas e imagens antes do histórico citado.
fn layout(html: &str) -> (usize, usize) {
    let html = html.to_ascii_lowercase();
    let end = ["<blockquote", "gmail_quote"]
        .iter()
        .filter_map(|q| html.find(q))
        .min()
        .unwrap_or(html.len());
    let own = &html[..end];
    (own.matches("<table").count(), own.matches("<img").count())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mail(from: &str, headers: &str, html: &str) -> Vec<u8> {
        format!(
            "From: X <{from}>\r\nTo: b@example.test\r\nSubject: x\r\n{headers}MIME-Version: 1.0\r\n\
             Content-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n"
        )
        .into_bytes()
    }

    const T: &str = "<table><tr><td>oi</td></tr></table>";

    #[test]
    fn newsletters_and_notices_are_designed() {
        let unsub =
            "List-Unsubscribe: <mailto:u@loja.example>, <https://loja.example/sair?u=1>\r\n";
        assert_eq!(
            sender_domain(&mail("ofertas@Loja.example", unsub, T)).as_deref(),
            Some("loja.example")
        );
        // Aviso do tipo do GitHub: lista com endereço de resposta e muito desenho.
        let list = "List-Post: <mailto:r@x.example>\r\nPrecedence: list\r\n";
        assert!(sender_domain(&mail("n@x.example", list, &T.repeat(4))).is_some());
        assert!(sender_domain(&mail("no-reply@x.example", "", T)).is_some());
    }

    #[test]
    fn people_stay_as_text() {
        // Assinatura com tabelas e imagem, sem sinal de envio automático.
        let sig = format!("<p>Oi</p>{}<img src=\"cid:a\">", T.repeat(8));
        assert_eq!(sender_domain(&mail("ana@x.example", "", &sig)), None);
        // Lista de discussão com uma assinatura.
        let list = "List-Id: <g.x.example>\r\nList-Post: <mailto:g@x.example>\r\n";
        assert_eq!(sender_domain(&mail("ana@x.example", list, T)), None);
        // Desenho só no histórico citado.
        let quoted = format!("<p>ok</p><blockquote>{}</blockquote>", T.repeat(5));
        assert_eq!(sender_domain(&mail("ana@x.example", list, &quoted)), None);
        // Automático, mas texto corrido.
        assert_eq!(
            sender_domain(&mail("no-reply@x.example", "", "<p>Código 123</p>")),
            None
        );
        let plain = b"From: no-reply@x.example\r\nSubject: x\r\n\r\noi\r\n";
        assert_eq!(sender_domain(plain), None);
    }

    #[test]
    fn unsubscribe_only_by_https() {
        let of = |h: &str| {
            let raw = mail("a@x.example", h, T);
            unsubscribe(&MessageParser::default().parse(&raw).unwrap())
        };
        assert_eq!(
            of("List-Unsubscribe: <mailto:u@x.example>,\r\n <https://x.example/s?a=1>\r\n")
                .as_deref(),
            Some("https://x.example/s?a=1")
        );
        assert_eq!(of("List-Unsubscribe: <mailto:u@x.example>\r\n"), None);
        assert_eq!(of("List-Unsubscribe: <http://x.example/s>\r\n"), None);
        assert_eq!(of(""), None);
    }

    #[test]
    fn only_web_addresses_reach_the_browser() {
        for ok in ["https://x.example/a?b=c#d", "HTTP://x.example"] {
            assert!(web_link(ok), "{ok}");
        }
        for bad in [
            "file:///c:/x.exe",
            "javascript:alert(1)",
            "ms-settings:x",
            "\\\\srv\\x",
            "https://",
            "https:///x",
            "https://x.example/a b",
            "https://x.example/\"&calc",
            "https://x.example\\@y.example",
            "mailto:a@x.example",
            "é",
        ] {
            assert!(!web_link(bad), "{bad}");
        }
    }
}
