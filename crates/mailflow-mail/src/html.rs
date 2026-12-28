//! Visualização do e-mail original (Fase 3, ADR 0009): HTML sanitizado com
//! ammonia antes de ir ao visualizador isolado. O sanitizador é a primeira
//! barreira; a CSP do `mfview` e o iframe `sandbox=""` continuam valendo
//! mesmo que algo passe por aqui.
//!
//! Regras: sem scripts, formulários, frames, objetos nem links navegáveis;
//! imagens só embutidas (`cid:` vira `data:` a partir das partes MIME) ou já
//! em `data:image/...`. Imagens remotas são retiradas e contadas: carregar
//! exige confirmação (pendente) e o WebView do release roda sem rede.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use mail_parser::MessageParser;
use serde::Serialize;

use crate::mime::Addr;

/// Limites das imagens embutidas convertidas em `data:` (por imagem e total).
const MAX_INLINE_IMAGE: usize = 2 * 1024 * 1024;
const MAX_INLINE_TOTAL: usize = 12 * 1024 * 1024;
/// HTML de corpo maior que isso é cortado (o `.eml` continua completo).
const MAX_HTML: usize = 4 * 1024 * 1024;
const MAX_TEXT: usize = 2 * 1024 * 1024;
const MAX_LINKS: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sanitized {
    pub html: String,
    /// Imagens/recursos remotos retirados.
    pub remote_blocked: u32,
    /// URLs das imagens `<img>` remotas retiradas (para carregar sob confirmação).
    pub remote_urls: Vec<String>,
    /// Destinos dos links, na ordem do número que os substituiu no HTML.
    pub links: Vec<String>,
}

fn is_remote(v: &str) -> bool {
    let v = v.trim_start().to_ascii_lowercase();
    v.starts_with("http:") || v.starts_with("https:") || v.starts_with("//")
}

fn cid_key(v: &str) -> String {
    v.trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .to_ascii_lowercase()
}

/// Neutraliza `url(...)` em estilo inline (a declaração fica inválida e o
/// navegador a ignora); conta as remotas.
fn neuter_css_urls(css: &str, remote: &AtomicU32) -> Option<String> {
    let lower = css.to_ascii_lowercase();
    if !lower.contains("url(") && !lower.contains("@import") && !lower.contains("image-set(") {
        return None;
    }
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(pos) = rest.to_ascii_lowercase().find("url(") {
        let after = &rest[pos + 4..];
        let arg = after.trim_start().trim_start_matches(['"', '\'']);
        if is_remote(arg) {
            remote.fetch_add(1, Ordering::Relaxed);
        }
        out.push_str(&rest[..pos]);
        out.push_str("blocked()");
        // Descarta o argumento (endereço) até o `)`.
        rest = after.find(')').map_or("", |e| &after[e + 1..]);
    }
    out.push_str(rest);
    Some(
        out.replace("@import", "@blocked")
            .replace("image-set(", "blocked("),
    )
}

/// Sanitiza o HTML de um e-mail. `cid` mapeia Content-ID (sem `<>`, em
/// minúsculas) para uma URI `data:` já montada.
pub fn sanitize(html: &str, cid: HashMap<String, String>) -> Sanitized {
    sanitize_with(html, cid, HashMap::new())
}

/// Como [`sanitize`], trocando as imagens remotas já baixadas pelo backend
/// (`loaded`: URL → `data:`) e mantendo bloqueadas as demais.
pub fn sanitize_with(
    html: &str,
    cid: HashMap<String, String>,
    loaded: HashMap<String, String>,
) -> Sanitized {
    sanitize_links(html, cid, loaded, None)
}

/// Como [`sanitize_with`]; com `link_prefix`, cada link `http`/`https` vira
/// `<prefixo><número>`, um pedido ao próprio visualizador: o destino nunca vai
/// no HTML, e quem decide abrir é o app, depois de perguntar (ADR 0031).
fn sanitize_links(
    html: &str,
    cid: HashMap<String, String>,
    loaded: HashMap<String, String>,
    link_prefix: Option<&str>,
) -> Sanitized {
    let links = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let links_in = links.clone();
    let link_prefix = link_prefix.map(str::to_string);
    let remote = Arc::new(AtomicU32::new(0));
    let counter = remote.clone();
    let urls = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let urls_in = urls.clone();
    let cid = Arc::new(cid);
    let loaded = Arc::new(loaded);
    let tags: HashSet<&str> = ["style", "font", "center"].into_iter().collect();
    let generic: HashSet<&str> = [
        "style",
        "align",
        "valign",
        "width",
        "height",
        "bgcolor",
        "color",
        "border",
        "cellpadding",
        "cellspacing",
        "face",
        "size",
        "dir",
        "class",
    ]
    .into_iter()
    .collect();
    let schemes: HashSet<&str> = ["http", "https", "cid", "data"].into_iter().collect();
    let mut b = ammonia::Builder::default();
    b.rm_clean_content_tags(&["style"])
        .add_tags(tags)
        .add_generic_attributes(generic)
        .add_tag_attributes("img", &["srcset"])
        .url_schemes(schemes)
        .url_relative(ammonia::UrlRelative::PassThrough)
        .link_rel(None)
        .strip_comments(true)
        .attribute_filter(move |el, attr, value| -> Option<Cow<'_, str>> {
            match (el, attr) {
                // Links não navegam no visualizador isolado: ou viram um
                // número (ver `link_prefix`) ou saem.
                ("a", "href") => {
                    let prefix = link_prefix.as_ref()?;
                    let url = value.trim();
                    let mut all = links_in.lock().ok()?;
                    if all.len() >= MAX_LINKS || !crate::designed::web_link(url) {
                        return None;
                    }
                    all.push(url.to_string());
                    Some(Cow::Owned(format!("{prefix}{}", all.len() - 1)))
                }
                // O `src` basta; `srcset` (variações de resolução) sai sempre.
                (_, "srcset") => None,
                ("img", "src") => {
                    let v = value.trim();
                    let lower = v.to_ascii_lowercase();
                    if let Some(id) = lower.strip_prefix("cid:") {
                        cid.get(&cid_key(id)).map(|d| Cow::Owned(d.clone()))
                    } else if lower.starts_with("data:image/") {
                        Some(Cow::Borrowed(value))
                    } else if let Some(d) = loaded.get(v) {
                        Some(Cow::Owned(d.clone()))
                    } else {
                        if is_remote(v) {
                            counter.fetch_add(1, Ordering::Relaxed);
                            if let Ok(mut u) = urls_in.lock()
                                && u.len() < 200
                            {
                                u.push(v.to_string());
                            }
                        }
                        None
                    }
                }
                (_, "style") => match neuter_css_urls(value, &counter) {
                    Some(v) => Some(Cow::Owned(v)),
                    None => Some(Cow::Borrowed(value)),
                },
                _ if is_url_attr(attr) => {
                    // Qualquer outro atributo com URL (cite, longdesc...): fora.
                    if is_remote(value) {
                        counter.fetch_add(1, Ordering::Relaxed);
                    }
                    None
                }
                _ => Some(Cow::Borrowed(value)),
            }
        });
    let cleaned = b.clean(html).to_string();
    // Folhas `<style>` são preservadas como texto: neutralizar url()/@import
    // também ali (a CSP já bloquearia; isto evita a tentativa e conta).
    let html = neuter_style_blocks(&cleaned, &remote);
    let remote_urls = urls.lock().map(|u| u.clone()).unwrap_or_default();
    let links = links.lock().map(|l| l.clone()).unwrap_or_default();
    Sanitized {
        html,
        remote_blocked: remote.load(Ordering::Relaxed),
        remote_urls,
        links,
    }
}

/// Limpa a assinatura HTML do usuário para **envio**: tira conteúdo ativo
/// (scripts, handlers, formulários, frames, objetos, SVG) e mantém o que uma
/// assinatura usa: tabelas, estilos inline, links http/https/mailto/tel e
/// imagens por URL (o destinatário as carrega de lá).
pub fn sanitize_signature(html: &str) -> String {
    let generic: HashSet<&str> = [
        "style",
        "align",
        "valign",
        "width",
        "height",
        "bgcolor",
        "color",
        "border",
        "cellpadding",
        "cellspacing",
        "colspan",
        "rowspan",
        "face",
        "size",
        "dir",
        "class",
        "role",
        "aria-label",
        "alt",
        "title",
    ]
    .into_iter()
    .collect();
    let schemes: HashSet<&str> = ["http", "https", "mailto", "tel"].into_iter().collect();
    let mut b = ammonia::Builder::default();
    b.add_tags(["font", "center"])
        .add_generic_attributes(generic)
        .add_tag_attributes("a", ["target"])
        .url_schemes(schemes)
        .strip_comments(true)
        .attribute_filter(|el, attr, value| -> Option<Cow<'_, str>> {
            match (el, attr) {
                // Imagem só por URL absoluta ou embutida.
                ("img", "src") => {
                    let l = value.trim().to_ascii_lowercase();
                    (l.starts_with("https:")
                        || l.starts_with("http:")
                        || l.starts_with("data:image/"))
                    .then_some(Cow::Borrowed(value))
                }
                _ => Some(Cow::Borrowed(value)),
            }
        });
    b.clean(html).to_string()
}

/// Versão texto da assinatura HTML (parte text/plain do envio).
pub fn signature_text(html: &str) -> String {
    let text = mail_parser::html_to_text(html);
    let mut out: Vec<&str> = Vec::new();
    for line in text.lines().map(str::trim) {
        // Sem linhas vazias repetidas (tabelas de layout geram muitas).
        if line.is_empty() && out.last().is_none_or(|l| l.is_empty()) {
            continue;
        }
        out.push(line);
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

/// Assinatura em texto simples dentro da versão HTML (com o `-- ` padrão).
pub fn text_signature_html(signature: &str) -> String {
    if signature.trim().is_empty() {
        return String::new();
    }
    format!(
        "-- <br>\n{}",
        escape(signature.trim_matches('\n')).replace('\n', "<br>\n")
    )
}

/// Corpo HTML do envio: o texto digitado (escapado), a assinatura (já limpa)
/// e a citação ou o encaminhamento (já limpos), nessa ordem, como no Gmail.
pub fn compose_html(body_text: &str, signature_html: &str, quote_html: &str) -> String {
    let body = escape(body_text.trim_end()).replace('\n', "<br>\n");
    let sig = if signature_html.is_empty() {
        String::new()
    } else {
        format!("<br><div class=\"mailflow_signature\">{signature_html}</div>")
    };
    let quote = if quote_html.is_empty() {
        String::new()
    } else {
        format!("<br>{quote_html}")
    };
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"></head><body>\
<div style=\"font-family:Arial,Helvetica,sans-serif;font-size:14px\">{body}</div>{sig}{quote}</body></html>"
    )
}

/// Pré-visualização da assinatura no visualizador isolado (imagens remotas
/// bloqueadas e contadas, como no "Ver original").
pub fn signature_preview(html: &str, load_remote: bool) -> (String, u32) {
    let clean = sanitize_signature(html);
    let mut s = sanitize(&clean, HashMap::new());
    if load_remote && !s.remote_urls.is_empty() {
        let loaded = crate::remote::fetch_images(&s.remote_urls);
        s = sanitize_with(&clean, HashMap::new(), loaded);
    }
    (format!("{DOC_HEAD}{}{DOC_TAIL}", s.html), s.remote_blocked)
}

fn is_url_attr(attr: &str) -> bool {
    matches!(
        attr,
        "cite" | "longdesc" | "background" | "poster" | "action" | "formaction"
    )
}

fn neuter_style_blocks(html: &str, remote: &AtomicU32) -> String {
    let lower = html.to_ascii_lowercase();
    if !lower.contains("<style") {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    while let Some(start) = lower[i..].find("<style").map(|p| p + i) {
        let Some(open_end) = lower[start..].find('>').map(|p| p + start + 1) else {
            break;
        };
        let close = lower[open_end..]
            .find("</style")
            .map(|p| p + open_end)
            .unwrap_or(html.len());
        out.push_str(&html[i..open_end]);
        let css = &html[open_end..close];
        match neuter_css_urls(css, remote) {
            Some(v) => out.push_str(&v),
            None => out.push_str(css),
        }
        i = close;
    }
    out.push_str(&html[i..]);
    out
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AttachmentInfo {
    pub name: String,
    pub size: u64,
}

/// Cabeçalhos para o topo da janela do original (vão pelo IPC só à janela
/// que pediu; o corpo nunca passa pelo IPC).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct OriginalMeta {
    pub subject: Option<String>,
    pub from: Option<Addr>,
    pub to: Vec<Addr>,
    pub cc: Vec<Addr>,
    pub date: Option<i64>,
    pub attachments: Vec<AttachmentInfo>,
    pub remote_blocked: u32,
    /// O corpo veio de HTML (falso: texto simples).
    pub html: bool,
    /// A empresa informou uma página de cancelamento (RFC 2369).
    pub unsubscribe: bool,
    /// O usuário mandou sempre carregar as imagens deste remetente
    /// (preenchido pelo app, que consulta o banco).
    pub images_trusted: bool,
}

pub struct Original {
    pub meta: OriginalMeta,
    /// Documento completo para o visualizador isolado.
    pub document: String,
    /// Destinos dos links, quando pedidos com `link_prefix`.
    pub links: Vec<String>,
    /// Página de cancelamento da inscrição.
    pub unsubscribe: Option<String>,
}

/// Como montar o documento do original.
#[derive(Debug, Clone, Default)]
pub struct ViewOptions {
    /// O usuário confirmou: as imagens remotas são baixadas pelo backend
    /// ([`crate::remote`]) e embutidas como `data:`.
    pub load_remote: bool,
    /// Caminho que recebe o clique num link, sem o número dele.
    pub link_prefix: Option<String>,
    /// Caminho que recebe a altura do conteúdo, sem o valor.
    pub height_prefix: Option<String>,
}

const DOC_HEAD: &str = "<!DOCTYPE html><html><head><meta charset=\"utf-8\">\
<meta name=\"color-scheme\" content=\"light\">\
<style>html,body{margin:0;background:#fff;color:#1f2328}\
body{padding:16px;font:14px/1.5 system-ui,sans-serif;overflow-wrap:break-word}\
img{max-width:100%;height:auto}table{max-width:100%}\
pre.mf-text{white-space:pre-wrap;overflow-wrap:anywhere;font:inherit;margin:0}\
@media(max-width:640px){img{max-width:100%!important;height:auto!important}\
table,div,p{max-width:100%!important;min-width:0!important}\
td,th{min-width:0!important}table[width]:not([width$=\"%\"]){width:100%!important}}\
</style></head><body>";
const DOC_TAIL: &str = "</body></html>";

/// Faixas de altura (px): de 16 em 16 até 2.400 e depois 5% por faixa.
fn height_steps() -> impl Iterator<Item = (u32, u32)> {
    let mut from = 0u32;
    std::iter::from_fn(move || {
        if from >= MAX_HEIGHT {
            return None;
        }
        let to = if from < 2400 {
            from + 16
        } else {
            from + from / 20
        };
        let step = (from, to);
        from = to;
        Some(step)
    })
}
const MAX_HEIGHT: u32 = 40_000;

/// Informa a altura do conteúdo sem script nenhum: um elemento do tamanho do
/// conteúdo e consultas CSS (`@container`), das quais só uma vale por vez. A
/// que vale pede uma imagem ao próprio visualizador, e o caminho diz a altura.
fn with_height(body: &str, prefix: &str) -> String {
    let mut css = String::from(
        "<style>html,body{height:auto!important;min-height:0!important;margin:0!important;\
padding:0!important}#mf-in{position:relative!important;display:flow-root!important;\
padding:12px!important;height:auto!important;min-height:0!important;box-sizing:border-box}\
@media(max-width:640px){#mf-in{padding:8px!important}}\
#mf-h{position:absolute!important;inset:0!important;max-width:none!important;\
container:mf/size!important;pointer-events:none!important;z-index:-1!important}\
#mf-h i{display:block!important;width:1px!important;height:1px!important}",
    );
    for (from, to) in height_steps() {
        css.push_str(&format!(
            "@container mf (height>={from}px) and (height<{to}px){{#mf-h i{{background:url({prefix}{to})}}}}"
        ));
    }
    // Depois do conteúdo: o CSS do e-mail não vem por último.
    format!("<div id=\"mf-in\">{body}<div id=\"mf-h\"><i></i></div></div>{css}</style>")
}

/// Documento de aviso para mensagem ilegível ou ausente do disco.
pub fn unreadable_document() -> String {
    format!("{DOC_HEAD}<pre class=\"mf-text\">Não foi possível ler esta mensagem.</pre>{DOC_TAIL}")
}

/// HTML do corpo e as imagens embutidas (Content-ID → `data:`), com limites.
pub(crate) fn html_and_images(msg: &mail_parser::Message<'_>) -> (String, HashMap<String, String>) {
    let mut cid = HashMap::new();
    let mut total = 0usize;
    for part in msg.parts() {
        let (Some(id), Some(ct)) = (part.content_id(), part.content_type()) else {
            continue;
        };
        if !ct.ctype().eq_ignore_ascii_case("image") {
            continue;
        }
        let sub = ct.subtype().unwrap_or("").to_ascii_lowercase();
        // SVG pode carregar script: não entra como imagem embutida.
        if !matches!(
            sub.as_str(),
            "png" | "jpeg" | "jpg" | "gif" | "webp" | "bmp"
        ) {
            continue;
        }
        let len = part.decoded_len();
        if len > MAX_INLINE_IMAGE || total + len > MAX_INLINE_TOTAL {
            continue;
        }
        total += len;
        let data = B64.encode(part.decoded());
        cid.insert(cid_key(id), format!("data:image/{sub};base64,{data}"));
    }
    let mut html = String::new();
    for h in msg.html_bodies() {
        html.push_str(&h);
        if html.len() >= MAX_HTML {
            break;
        }
    }
    let end = clip(&html, MAX_HTML).len();
    html.truncate(end);
    (html, cid)
}

/// Documento do visualizador isolado em volta de um corpo já sanitizado.
pub(crate) fn document(body: &str) -> String {
    format!("{DOC_HEAD}{body}{DOC_TAIL}")
}

pub(crate) fn text_document(text: &str) -> String {
    document(&format!("<pre class=\"mf-text\">{}</pre>", escape(text)))
}

/// Monta a visualização do original: HTML sanitizado (ou o texto escapado)
/// e os cabeçalhos. Mensagem ilegível vira um documento com aviso.
pub fn original(raw: &[u8]) -> Original {
    original_with(raw, &ViewOptions::default())
}

/// Monta a visualização conforme `opts`.
pub fn original_with(raw: &[u8], opts: &ViewOptions) -> Original {
    let Some(msg) = MessageParser::default().parse(raw) else {
        return Original {
            meta: OriginalMeta::default(),
            document: unreadable_document(),
            links: Vec::new(),
            unsubscribe: None,
        };
    };
    let summary = crate::mime::summarize(raw);
    let mut attachments = Vec::new();
    for a in msg.attachments() {
        if a.is_inline() && a.content_id().is_some() {
            continue;
        }
        attachments.push(AttachmentInfo {
            name: a
                .attachment_name()
                .map(|n| clip(n.trim(), 255).to_string())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "anexo".to_string()),
            size: a.decoded_len() as u64,
        });
    }
    let has_html = msg.html_body().any(|p| p.is_content_type("text", "html"));
    let unsubscribe = crate::designed::unsubscribe(&msg);
    let mut links = Vec::new();
    let (mut body, remote_blocked) = if has_html {
        let (html, cid) = html_and_images(&msg);
        let html = html.as_str();
        let prefix = opts.link_prefix.as_deref();
        let mut s = sanitize_links(html, cid.clone(), HashMap::new(), prefix);
        if opts.load_remote && !s.remote_urls.is_empty() {
            let loaded = crate::remote::fetch_images(&s.remote_urls);
            s = sanitize_links(html, cid, loaded, prefix);
        }
        links = s.links;
        (s.html, s.remote_blocked)
    } else {
        let mut text = String::new();
        for t in msg.text_bodies() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&t);
            if text.len() >= MAX_TEXT {
                break;
            }
        }
        (
            format!(
                "<pre class=\"mf-text\">{}</pre>",
                escape(clip(&text, MAX_TEXT))
            ),
            0,
        )
    };
    if let Some(prefix) = &opts.height_prefix {
        body = with_height(&body, prefix);
    }
    Original {
        links,
        meta: OriginalMeta {
            unsubscribe: unsubscribe.is_some(),
            subject: summary.subject,
            from: summary.from,
            to: summary.to,
            cc: summary.cc,
            date: summary.date,
            attachments,
            remote_blocked,
            html: has_html,
            images_trusted: false,
        },
        unsubscribe,
        document: format!("{DOC_HEAD}{body}{DOC_TAIL}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(html: &str) -> Sanitized {
        sanitize(html, HashMap::new())
    }

    #[test]
    fn removes_scripts_handlers_and_dangerous_elements() {
        let out = s(r#"<p onclick="x()">oi</p><script>alert(1)</script>
            <iframe src="https://e.x"></iframe><object data="a"></object>
            <embed src="b"><form action="https://e.x"><input name=a></form>
            <svg><script>1</script></svg><a href="javascript:alert(1)">l</a>"#);
        let h = out.html.to_ascii_lowercase();
        for bad in [
            "script",
            "onclick",
            "iframe",
            "object",
            "embed",
            "<form",
            "<input",
            "javascript",
            "href",
            "<svg",
        ] {
            assert!(!h.contains(bad), "sobrou {bad}: {h}");
        }
        assert!(h.contains("<p>oi</p>"));
    }

    #[test]
    fn blocks_and_counts_remote_images() {
        let out = s(
            r#"<img src="https://t.x/p.gif"><img src="//t.x/a.png" srcset="https://t.x/b 2x">
            <div style="background:url('https://t.x/c.png');color:red">t</div>
            <img src="data:image/png;base64,AAAA">"#,
        );
        assert_eq!(out.remote_blocked, 3);
        assert_eq!(out.remote_urls, vec!["https://t.x/p.gif", "//t.x/a.png"]);
        assert!(!out.html.contains("t.x"));
        assert!(out.html.contains("data:image/png;base64,AAAA"));
        assert!(out.html.contains("color:red"));
    }

    #[test]
    fn loaded_remote_images_are_embedded_others_stay_blocked() {
        let mut loaded = HashMap::new();
        loaded.insert(
            "https://t.x/a.png".to_string(),
            "data:image/png;base64,QQ==".to_string(),
        );
        let out = sanitize_with(
            r#"<img src="https://t.x/a.png"><img src="https://t.x/b.png">"#,
            HashMap::new(),
            loaded,
        );
        assert!(out.html.contains(r#"src="data:image/png;base64,QQ==""#));
        assert_eq!(out.remote_blocked, 1);
        assert_eq!(out.remote_urls, vec!["https://t.x/b.png"]);
    }

    #[test]
    fn style_blocks_kept_but_urls_neutered() {
        let out = s(
            r#"<style>@import url(https://t.x/a.css); p{color:#123;background:url(https://t.x/b)}</style><p>a</p>"#,
        );
        assert!(out.html.contains("color:#123"));
        assert!(!out.html.contains("url("));
        assert!(!out.html.contains("@import"));
        assert_eq!(out.remote_blocked, 2);
    }

    #[test]
    fn style_cannot_break_out() {
        let out = s("<style>p{}</style><script>alert(1)</script><style>a{}</style>");
        assert!(!out.html.contains("alert"));
    }

    #[test]
    fn cid_images_become_data_uris() {
        let mut cid = HashMap::new();
        cid.insert(
            "logo@x".to_string(),
            "data:image/png;base64,QUJD".to_string(),
        );
        let out = sanitize(r#"<img src="cid:Logo@X"><img src="cid:outra">"#, cid);
        assert!(out.html.contains(r#"src="data:image/png;base64,QUJD""#));
        assert_eq!(out.html.matches("<img").count(), 2);
        assert!(!out.html.contains("cid:"));
    }

    #[test]
    fn links_lose_href_but_keep_text() {
        let out = s(r#"<a href="https://e.x/a">clique</a>"#);
        assert!(out.html.contains("clique"));
        assert!(!out.html.contains("e.x"));
    }

    const MULTI: &str = "From: A <a@example.test>\r\nTo: b@example.test\r\nSubject: Teste\r\n\
Date: Thu, 18 Dec 2026 10:00:00 +0000\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"m\"\r\n\r\n--m\r\n\
Content-Type: multipart/related; boundary=\"r\"\r\n\r\n--r\r\n\
Content-Type: text/html; charset=utf-8\r\n\r\n\
<p>Olá <img src=\"cid:img1\"> <img src=\"https://t.example/p.gif\"></p><script>x</script>\r\n\
--r\r\nContent-Type: image/png\r\nContent-ID: <img1>\r\nContent-Transfer-Encoding: base64\r\n\r\nQUJD\r\n\
--r--\r\n--m\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"doc.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\r\nQUJDRA==\r\n--m--\r\n";

    #[test]
    fn original_builds_document_and_meta() {
        let o = original(MULTI.as_bytes());
        assert!(o.meta.html);
        assert_eq!(o.meta.subject.as_deref(), Some("Teste"));
        assert_eq!(o.meta.remote_blocked, 1);
        assert_eq!(o.meta.attachments.len(), 1);
        assert_eq!(o.meta.attachments[0].name, "doc.pdf");
        assert_eq!(o.meta.attachments[0].size, 4);
        assert!(o.document.contains("Olá"));
        assert!(o.document.contains("data:image/png;base64,QUJD"));
        assert!(!o.document.contains("<script>x"));
        assert!(!o.document.contains("t.example"));
    }

    #[test]
    fn plain_text_is_escaped() {
        let raw = b"From: a@example.test\r\nSubject: x\r\n\r\n<b>n\xc3\xa3o</b> & tal\r\n";
        let o = original(raw);
        assert!(!o.meta.html);
        assert!(o.document.contains("&lt;b&gt;não&lt;/b&gt; &amp; tal"));
    }

    const SIG: &str = r#"<table cellpadding="0" style="font-family: Arial;"><tbody><tr>
        <td><img src="https://example.test/foto.png" width="130" style="max-width: 128px; display: block;"></td>
        <td aria-label="Vertical Spacer"><h2 style="margin: 0px;"><span>Fulano</span>&nbsp;<span>Tal</span></h2>
        <p>Cargo</p><a href="mailto:f@example.test" style="color: rgb(0, 0, 0);">f@example.test</a>
        <a href="https://example.test/blog" target="_blank" onclick="x()">Blog</a>
        <a href="javascript:alert(1)">mal</a><script>alert(1)</script></td></tr></tbody></table>"#;

    #[test]
    fn signature_for_sending_keeps_layout_links_and_images() {
        let s = sanitize_signature(SIG);
        assert!(s.contains(r#"src="https://example.test/foto.png""#));
        assert!(s.contains(r#"href="mailto:f@example.test""#));
        assert!(s.contains(r#"href="https://example.test/blog""#));
        assert!(s.contains("max-width: 128px"));
        assert!(s.contains(r#"cellpadding="0""#));
        assert!(s.contains("<h2"));
        assert!(!s.contains("script") && !s.contains("onclick") && !s.contains("javascript"));
    }

    #[test]
    fn signature_text_is_readable() {
        let t = signature_text(&sanitize_signature(SIG));
        assert!(t.contains("Fulano"));
        assert!(t.contains("Cargo"));
        assert!(!t.contains("\n\n\n"));
        assert!(!t.contains('<'));
    }

    #[test]
    fn compose_escapes_body_and_appends_signature() {
        let h = compose_html(
            "Oi <b>\nlinha 2",
            "<p>Ass</p>",
            "<blockquote>q</blockquote>",
        );
        assert!(h.ends_with("<br><blockquote>q</blockquote></body></html>"));
        assert_eq!(
            text_signature_html("A <b>\nB"),
            "-- <br>\nA &lt;b&gt;<br>\nB"
        );
        assert!(h.contains("Oi &lt;b&gt;<br>\nlinha 2"));
        assert!(h.contains(r#"<div class="mailflow_signature"><p>Ass</p></div>"#));
    }

    #[test]
    fn signature_preview_blocks_remote_images() {
        let (doc, blocked) = signature_preview(SIG, false);
        assert_eq!(blocked, 1);
        assert!(!doc.contains("example.test/foto"));
        assert!(doc.contains("Fulano"));
    }

    #[test]
    fn links_become_numbers_and_the_target_stays_out() {
        let raw = b"From: a@x.test\r\nContent-Type: text/html\r\n\r\n\
<a href=\"https://e.test/a?t=1\">um</a><a href=\"javascript:x()\">dois</a>\
<a href=\"file:///c:/x\">tr\xc3\xaas</a><a href=\"/rel\">q</a><a href=\"http://e.test/b\">c</a>";
        let opts = ViewOptions {
            link_prefix: Some("/link/7/9/".into()),
            ..ViewOptions::default()
        };
        let o = original_with(raw, &opts);
        assert_eq!(o.links, vec!["https://e.test/a?t=1", "http://e.test/b"]);
        assert_eq!(o.document.matches("href=").count(), 2);
        assert!(o.document.contains(r#"href="/link/7/9/0""#));
        assert!(o.document.contains(r#"href="/link/7/9/1""#));
        assert!(!o.document.contains("e.test"));
        // Sem o pedido, nenhum link sai.
        assert!(!original(raw).document.contains("href="));
    }

    #[test]
    fn height_steps_cover_everything_without_gaps() {
        let steps: Vec<_> = height_steps().collect();
        assert_eq!(steps[0].0, 0);
        assert!(steps.windows(2).all(|w| w[0].1 == w[1].0));
        assert!(steps.last().unwrap().1 >= MAX_HEIGHT);
        assert!(steps.len() < 250);
        let doc = with_height("<p>oi</p>", "/height/5/");
        assert!(
            doc.contains("(height>=0px) and (height<16px){#mf-h i{background:url(/height/5/16)}}")
        );
    }

    #[test]
    fn unreadable_is_a_notice() {
        let o = original(b"");
        assert!(o.document.contains("Não foi possível"));
    }
}
