//! Assinatura de quem escreveu, para o painel da conversa.
//!
//! Os dados (cargo, empresa, telefone...) só são separados quando há um sinal
//! claro; o que não é reconhecido volta como texto, sem palpite. A assinatura
//! como foi enviada é um recorte do HTML já sanitizado e só vai para o
//! visualizador isolado (ADR 0009).

use std::collections::HashMap;

use mail_parser::MessageParser;
use serde::Serialize;

use crate::clean::{is_disclaimer, is_signature_noise, signature_parts};
use crate::html::{document, html_and_images, sanitize_with, text_document};

const MAX_TEXT: usize = 256 * 1024;
/// Assinatura maior que isso é outra coisa (texto que caiu no corte).
const MAX_LINES: usize = 20;
const MAX_LINE_CHARS: usize = 160;
const MAX_EACH: usize = 4;
const MAX_OTHER: usize = 6;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Signature {
    pub role: Option<String>,
    pub company: Option<String>,
    pub phones: Vec<String>,
    pub emails: Vec<String>,
    pub sites: Vec<String>,
    /// O que não foi reconhecido, na ordem em que estava.
    pub other: Vec<String>,
}

/// Só letras e números, em minúsculas: iguala texto e HTML da mesma linha.
fn key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// A linha é o nome da pessoa, inteiro ou abreviado (`Ana` / `Ana Lima`)?
fn is_name(line: &str, name: &str) -> bool {
    let (l, n) = (words(line), words(name));
    // `ana.lima@...` tem as mesmas palavras, mas é o e-mail.
    !line.contains('@')
        && !l.is_empty()
        && l.len() <= 6
        && l.first() == n.first()
        && (l.iter().all(|w| n.contains(w)) || n.iter().all(|w| l.contains(w)))
}

/// Linhas da assinatura, da pessoa até o fim, sem despedida nem avisos.
fn block(text: &str, name: &str) -> Vec<String> {
    let (lines, cut) = signature_parts(text);
    let start = match lines[cut..].iter().position(|l| is_name(l, name)) {
        Some(i) => cut + i,
        // O corte pode começar só nos telefones, com nome e cargo logo acima.
        None => lines[..cut]
            .iter()
            .rposition(|l| is_name(l, name))
            .filter(|&i| {
                let mut near = lines[i..cut].iter().filter(|l| !l.trim().is_empty());
                near.clone().count() <= 6
                    && near.all(|l| {
                        l.trim().chars().count() <= 60 && !l.trim_end().ends_with(['.', '?', '!'])
                    })
            })
            .unwrap_or(cut),
    };
    let out: Vec<String> = lines[start..]
        .iter()
        .take_while(|l| !is_disclaimer(l))
        .filter(|l| !is_signature_noise(l))
        .map(|l| {
            l.trim()
                .trim_matches(['*', '_'])
                .trim()
                .chars()
                .take(MAX_LINE_CHARS)
                .collect()
        })
        .collect();
    if out.len() > MAX_LINES {
        Vec::new()
    } else {
        out
    }
}

const ROLES: [&str; 70] = [
    "gerente",
    "diretor",
    "coordenador",
    "analista",
    "engenheir",
    "advogad",
    "arquitet",
    "consultor",
    "supervisor",
    "assistente",
    "auxiliar",
    "técnic",
    "tecnic",
    "desenvolvedor",
    "vendedor",
    "comprador",
    "presidente",
    "sócio",
    "sócia",
    "socio",
    "ceo",
    "cto",
    "cfo",
    "coo",
    "manager",
    "director",
    "engineer",
    "developer",
    "analyst",
    "head",
    "estagiári",
    "secretári",
    "contador",
    "médic",
    "professor",
    "designer",
    "gestor",
    "líder",
    "executiv",
    "representante",
    "corretor",
    "administrador",
    "especialista",
    "encarregad",
    "chefe",
    "founder",
    "fundador",
    "proprietári",
    "nutricionista",
    "psicólog",
    "atendente",
    "officer",
    "specialist",
    "consultant",
    "architect",
    "assistant",
    "coordinador",
    "ingenier",
    "abogad",
    "asistente",
    "desarrollador",
    "socia",
    "secretari",
    "jefe",
    "jefa",
    "encargad",
    "responsable",
    "propietari",
    "asesor",
    "gerencia",
];

/// `consultor`/`consultora` é cargo; `consultoria` não.
fn is_role(line: &str) -> bool {
    line.chars().count() <= 60
        && !line.chars().any(|c| c.is_ascii_digit())
        && words(line).iter().any(|w| {
            ROLES.iter().any(|r| {
                w.strip_prefix(r)
                    .is_some_and(|rest| rest.chars().count() <= 1)
            })
        })
}

const FREE_MAIL: [&str; 11] = [
    "gmail",
    "googlemail",
    "hotmail",
    "outlook",
    "live",
    "msn",
    "yahoo",
    "icloud",
    "proton",
    "terra",
    "protonmail",
];

fn is_company(line: &str, domain: &str) -> bool {
    if line.chars().count() > 80 {
        return false;
    }
    let last = line.rsplit(' ').next().unwrap_or("").to_lowercase();
    let last = last.trim_end_matches('.');
    if line.contains(' ')
        && matches!(
            last,
            "ltda" | "s.a" | "s/a" | "eireli" | "inc" | "llc" | "gmbh" | "epp"
        )
    {
        return true;
    }
    domain.len() >= 4 && !FREE_MAIL.contains(&domain) && key(line).contains(domain)
}

/// Endereço da web, sem protocolo. Redes sociais ficam de fora.
fn site(token: &str) -> Option<String> {
    let t = token.to_lowercase();
    let bare = t
        .strip_prefix("https://")
        .or_else(|| t.strip_prefix("http://"))
        .unwrap_or(&t);
    let explicit = bare.len() != t.len() || bare.starts_with("www.");
    let bare = bare.trim_end_matches('/');
    let host = bare.split(['/', '?']).next()?;
    let labels: Vec<&str> = host.split('.').collect();
    let known = matches!(
        *labels.last()?,
        "br" | "com" | "net" | "org" | "io" | "app" | "dev" | "pt" | "eu" | "tech" | "example"
    );
    let ok = labels.len() >= 2
        && (explicit || known)
        && labels
            .iter()
            .all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    let social = [
        "linkedin",
        "facebook",
        "instagram",
        "twitter",
        "youtube",
        "tiktok",
        "pinterest",
        "wa",
        "t",
        "x",
    ];
    (ok && !labels[..labels.len() - 1]
        .iter()
        .any(|l| social.contains(l)))
    .then(|| bare.chars().take(MAX_LINE_CHARS).collect())
}

/// Telefones da linha e a linha sem eles.
fn take_phones(line: &str) -> (Vec<String>, String) {
    let low = line.to_lowercase();
    if ["cnpj", "cpf", "cep"].iter().any(|w| low.contains(w)) {
        return (Vec::new(), line.to_string());
    }
    let ch: Vec<char> = line.chars().collect();
    let (mut found, mut rest) = (Vec::new(), String::new());
    let mut i = 0;
    while i < ch.len() {
        let begins = ch[i].is_ascii_digit() || ch[i] == '(' || ch[i] == '+';
        if !begins || (i > 0 && ch[i - 1].is_alphanumeric()) {
            rest.push(ch[i]);
            i += 1;
            continue;
        }
        let (mut j, mut digits) = (i, 0);
        while j < ch.len() {
            match ch[j] {
                c if c.is_ascii_digit() => digits += 1,
                '(' | '+' if digits >= 8 => break,
                ' ' | '(' | ')' | '+' | '-' | '.' | '\u{2011}' | '–' => {}
                _ => break,
            }
            j += 1;
        }
        let mut end = j;
        while end > i && !ch[end - 1].is_ascii_digit() {
            end -= 1;
        }
        let run = &ch[i..end];
        let tail = run.iter().rev().take_while(|c| c.is_ascii_digit()).count();
        // 8 ou 9 dígitos só no formato 0000-0000 (o CEP termina em três).
        let ok = (10..=13).contains(&digits) || ((8..=9).contains(&digits) && tail == 4);
        if ok && !ch.get(j).is_some_and(|c| c.is_alphanumeric() || *c == '/') {
            found.push(run.iter().collect());
            i = end;
        } else {
            let to = end.max(i + 1);
            rest.extend(&ch[i..to]);
            i = to;
        }
    }
    (found, rest)
}

fn add(v: &mut Vec<String>, s: String) {
    if v.len() < MAX_EACH && !v.iter().any(|x| key(x) == key(&s)) {
        v.push(s);
    }
}

/// Lê a assinatura do texto de uma mensagem. `None` quando não há nada além
/// do nome, ou quando o fim do texto não parece uma assinatura.
pub fn parse(text: &str, name: &str, address: &str) -> Option<Signature> {
    let domain = address
        .rsplit_once('@')
        .and_then(|(_, d)| d.split('.').next())
        .map(key)
        .unwrap_or_default();
    let lines = block(text, name);
    let named = lines.first().is_some_and(|l| is_name(l, name));
    let mut s = Signature::default();
    for seg in lines.iter().flat_map(|l| l.split(['|', '•', '·', '\t'])) {
        let seg = seg.trim();
        if seg.is_empty() || is_name(seg, name) {
            continue;
        }
        let mut kept: Vec<&str> = Vec::new();
        let mut took = false;
        for token in seg.split_whitespace() {
            let t = token
                .trim_matches(|c: char| "<>()[],;:".contains(c))
                .trim_end_matches('.');
            let t = t.strip_prefix("mailto:").unwrap_or(t);
            if t.split_once('@')
                .is_some_and(|(a, d)| !a.is_empty() && d.contains('.'))
            {
                add(&mut s.emails, t.to_lowercase());
                took = true;
            } else if let Some(u) = site(t) {
                add(&mut s.sites, u);
                took = true;
            } else {
                kept.push(token);
            }
        }
        let (phones, rest) = take_phones(&kept.join(" "));
        took |= !phones.is_empty();
        for p in phones {
            add(&mut s.phones, p);
        }
        let rest = rest.trim().trim_matches(['-', '–', ',', '/', ':']).trim();
        // Sobrou só o rótulo ("Tel.:", "WhatsApp")?
        if took && rest.chars().filter(|c| c.is_alphabetic()).count() <= 12 {
            continue;
        }
        if !took && s.company.is_none() && is_company(rest, &domain) {
            s.company = Some(rest.to_string());
        } else if !took && s.role.is_none() && is_role(rest) {
            s.role = Some(rest.to_string());
        } else if !rest.is_empty() && s.other.len() < MAX_OTHER {
            s.other.push(rest.to_string());
        }
    }
    let known = s.role.is_some()
        || s.company.is_some()
        || !(s.phones.is_empty() && s.emails.is_empty() && s.sites.is_empty());
    (known || (named && !s.other.is_empty())).then_some(s)
}

/// Assinatura do `.eml`, se houver.
pub fn of_message(raw: &[u8], name: &str, address: &str) -> Option<Signature> {
    parse(&crate::mime::body_text(raw, MAX_TEXT), name, address)
}

pub struct SignatureView {
    /// Documento para o visualizador isolado.
    pub document: String,
    pub remote_blocked: u32,
}

/// A assinatura como foi enviada: recorte do HTML sanitizado, ou o texto
/// quando não há HTML ou o recorte não é seguro de achar.
pub fn view(raw: &[u8], name: &str, load_remote: bool) -> Option<SignatureView> {
    let lines = block(&crate::mime::body_text(raw, MAX_TEXT), name);
    if lines.is_empty() {
        return None;
    }
    let plain = || SignatureView {
        document: text_document(&lines.join("\n")),
        remote_blocked: 0,
    };
    let msg = MessageParser::default().parse(raw)?;
    if !msg.html_body().any(|p| p.is_content_type("text", "html")) {
        return Some(plain());
    }
    let (html, cid) = html_and_images(&msg);
    // As imagens externas viram marcas, para contar e baixar só as do recorte.
    let urls = sanitize_with(&html, cid.clone(), HashMap::new()).remote_urls;
    let marks: HashMap<String, String> = urls
        .iter()
        .enumerate()
        .map(|(i, u)| (u.clone(), mark(i)))
        .collect();
    let clean = sanitize_with(&html, cid, marks).html;
    let Some(mut cut) = slice(&clean, &lines) else {
        return Some(plain());
    };
    let inside: Vec<(usize, String)> = urls
        .iter()
        .enumerate()
        .filter(|(i, _)| cut.contains(&attr(&mark(*i))))
        .map(|(i, u)| (i, u.clone()))
        .collect();
    let loaded = if load_remote && !inside.is_empty() {
        crate::remote::fetch_images(&inside.iter().map(|(_, u)| u.clone()).collect::<Vec<_>>())
    } else {
        HashMap::new()
    };
    let mut remote_blocked = 0;
    for (i, u) in &inside {
        let to = loaded.get(u).map(|d| attr(d)).unwrap_or_else(|| {
            remote_blocked += 1;
            String::new()
        });
        cut = cut.replace(&attr(&mark(*i)), &to);
    }
    Some(SignatureView {
        // O painel é estreito: um pouco menor, para caber sem quebrar.
        document: document(&format!("<style>body{{padding:10px;zoom:.8}}</style>{cut}")),
        remote_blocked,
    })
}

fn mark(i: usize) -> String {
    format!("data:mf-remote,{i}")
}

fn attr(v: &str) -> String {
    format!(" src=\"{v}\"")
}

/// Pedaço do HTML sanitizado (`&str` com marcação bem formada).
#[derive(Clone, Copy)]
struct Token {
    start: usize,
    end: usize,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Open,
    Close,
    /// Sem fechamento (`br`, `img`...).
    Void,
    /// Folha `<style>` inteira.
    Style,
}

fn tokens(html: &str) -> Vec<Token> {
    let b = html.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        if b[i] != b'<' {
            i = html[i..].find('<').map_or(b.len(), |p| p + i);
            out.push(Token {
                start,
                end: i,
                kind: Kind::Text,
            });
            continue;
        }
        let mut quote = None;
        i += 1;
        while i < b.len() {
            match (quote, b[i]) {
                (None, b'>') => break,
                (None, q @ (b'"' | b'\'')) => quote = Some(q),
                (Some(q), c) if c == q => quote = None,
                _ => {}
            }
            i += 1;
        }
        i = (i + 1).min(b.len());
        let name = tag_name(&html[start..i]);
        let kind = if html[start..].starts_with("</") {
            Kind::Close
        } else if name == "style" {
            i = html[i..].find("</style>").map_or(b.len(), |p| p + i + 8);
            Kind::Style
        } else if matches!(name, "br" | "img" | "hr" | "wbr" | "col" | "area") {
            Kind::Void
        } else {
            Kind::Open
        };
        out.push(Token {
            start,
            end: i,
            kind,
        });
    }
    out
}

fn tag_name(tag: &str) -> &str {
    let t = tag.trim_start_matches(['<', '/']);
    let end = t
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(t.len());
    &t[..end]
}

/// Texto sem as entidades que o sanitizador escreve (`&nbsp;`, `&amp;`...).
fn plain_text(s: &str) -> String {
    ["&nbsp;", "&amp;", "&lt;", "&gt;", "&quot;"]
        .iter()
        .fold(s.to_string(), |t, e| t.replace(e, " "))
}

/// Recorta da primeira à última linha da assinatura, com a tabela que a
/// envolve (o logo costuma vir antes do nome) e as folhas de estilo.
fn slice(html: &str, lines: &[String]) -> Option<String> {
    let toks = tokens(html);
    let text_of = |t: &Token| plain_text(&html[t.start..t.end]);
    // Todo o texto numa linha só, sabendo de que pedaço veio cada byte.
    let (mut stream, mut from) = (String::new(), Vec::new());
    for (i, t) in toks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.kind == Kind::Text)
    {
        let k = key(&text_of(t));
        from.resize(from.len() + k.len(), i);
        stream.push_str(&k);
    }
    let keys: Vec<String> = lines
        .iter()
        .map(|l| key(l))
        .filter(|k| !k.is_empty())
        .collect();
    let first = keys.first()?;
    // O nome pode aparecer antes, no texto: vale onde as linhas seguem mais juntas.
    let mut best: Option<(usize, usize, usize)> = None;
    for (at, _) in stream.match_indices(first.as_str()).take(50) {
        let (mut end, mut hits) = (at + first.len(), 1);
        for k in &keys[1..] {
            if let Some(p) = stream[end..].find(k.as_str()).filter(|p| *p <= 200) {
                end += p + k.len();
                hits += 1;
            }
        }
        if best.is_none_or(|(h, a, e)| hits > h || (hits == h && end - at < e - a)) {
            best = Some((hits, at, end));
        }
    }
    let (hits, at, end) = best?;
    if hits < 2 || hits * 2 < keys.len() {
        return None;
    }
    let (ft, lt) = (from[at], from[end - 1]);
    // O nome no meio de um trecho maior: o recorte levaria texto da mensagem.
    if at > 0 && from[at - 1] == ft {
        return None;
    }
    let has_text = |t: &Token| t.kind == Kind::Text && !text_of(t).trim().is_empty();
    let prev = toks[..ft].iter().rposition(has_text).map_or(0, |p| p + 1);
    let next = toks[lt + 1..]
        .iter()
        .position(has_text)
        .map_or(toks.len(), |p| p + lt + 1);

    let mut open: Vec<usize> = Vec::new();
    for (i, t) in toks[..ft].iter().enumerate() {
        match t.kind {
            Kind::Open => open.push(i),
            Kind::Close => {
                open.pop();
            }
            _ => {}
        }
    }
    let begin = open
        .iter()
        .position(|&i| i >= prev && tag_name(&html[toks[i].start..toks[i].end]) == "table");
    let (outer, begin) = match begin {
        Some(p) => (&open[..p], open[p]),
        None => (&open[..], ft),
    };
    let mut out = String::new();
    for t in toks[..begin].iter().filter(|t| t.kind == Kind::Style) {
        out.push_str(&html[t.start..t.end]);
    }
    let mut stack: Vec<&str> = Vec::new();
    for &i in outer {
        let tag = &html[toks[i].start..toks[i].end];
        out.push_str(tag);
        stack.push(tag_name(tag));
    }
    for t in &toks[begin..next] {
        let raw = &html[t.start..t.end];
        match t.kind {
            Kind::Open => stack.push(tag_name(raw)),
            Kind::Close if stack.pop().is_none() => continue,
            _ => {}
        }
        out.push_str(raw);
    }
    for name in stack.iter().rev() {
        out.push_str(&format!("</{name}>"));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "Helena Prado";
    const ADDR: &str = "helena@horizonte.example";

    fn p(text: &str) -> Option<Signature> {
        parse(text, NAME, ADDR)
    }

    #[test]
    fn full_signature_is_split_into_fields() {
        let s = p("Consigo sim.\n\nAtenciosamente,\n\nHelena Prado\nCoordenadora de compras\nVidraçaria Horizonte\n\
                   Tel.: (11) 5555-0142 | Cel: +55 11 95555-0143\nhelena@horizonte.example\nwww.horizonte.example/\n\
                   Rua das Flores, 120 - São Paulo\nCEP 01310-100\n\n\
                   Esta mensagem pode conter informação confidencial.\nOutra linha do aviso.")
        .unwrap();
        assert_eq!(s.role.as_deref(), Some("Coordenadora de compras"));
        assert_eq!(s.company.as_deref(), Some("Vidraçaria Horizonte"));
        assert_eq!(s.phones, ["(11) 5555-0142", "+55 11 95555-0143"]);
        assert_eq!(s.emails, ["helena@horizonte.example"]);
        assert_eq!(s.sites, ["www.horizonte.example"]);
        assert_eq!(
            s.other,
            ["Rua das Flores, 120 - São Paulo", "CEP 01310-100"]
        );
    }

    #[test]
    fn name_and_role_above_the_contacts_without_closing() {
        let s = p(
            "Segue a medida.\n\nHelena Prado\nCoordenadora de compras\nObras Sul\n(11) 5555-0142",
        )
        .unwrap();
        assert_eq!(s.role.as_deref(), Some("Coordenadora de compras"));
        assert_eq!(s.phones, ["(11) 5555-0142"]);
        // Sem sinal claro de que é a empresa: fica como texto.
        assert_eq!(s.company, None);
        assert_eq!(s.other, ["Obras Sul"]);
    }

    #[test]
    fn address_made_of_the_name_is_still_an_address() {
        let s = p("Segue.\n\n-- \nHelena Prado\nhelena.prado@obras.example").unwrap();
        assert_eq!(s.emails, ["helena.prado@obras.example"]);
    }

    #[test]
    fn no_signature() {
        for t in [
            "Por mim está aprovado.",
            "Pode seguir.\n\nAbraços,\nHelena",
            "Pode seguir.\n\nEnviado do meu iPhone",
            "",
            // "Obrigado" no meio do texto não transforma o resto em assinatura.
            "Oi!\n\nObrigado!\n\nVeja o ponto três com calma amanhã.",
        ] {
            assert_eq!(p(t), None, "{t}");
        }
    }

    #[test]
    fn quoted_signature_of_someone_else_is_ignored() {
        let t = "Fechado.\n\nEm seg., 14 de dez. de 2026 às 10:00, Rafael <r@alameda.example> escreveu:\n\
                 > Oi\n> --\n> Rafael\n> (11) 5555-0187";
        assert_eq!(p(t), None);
    }

    #[test]
    fn numbers_that_are_not_phones() {
        for t in [
            "CNPJ 12.345.678/0001-90",
            "CPF 123.456.789-00",
            "01310-100",
            "2026",
            "14/12/2026",
        ] {
            assert!(take_phones(t).0.is_empty(), "{t}");
        }
        assert_eq!(take_phones("5555-0142").0, ["5555-0142"]);
        assert_eq!(take_phones("0800 555 0142").0, ["0800 555 0142"]);
        assert_eq!(take_phones("(11) 5555-0142 (11) 5555-0143").0.len(), 2);
    }

    #[test]
    fn roles_are_not_company_names() {
        assert!(is_role("Engenheira civil"));
        assert!(is_role("Jefa de compras"));
        assert!(is_role("Ingeniero civil"));
        assert!(!is_role("Alfa Consultoria"));
        assert!(!is_role("Beta Arquitetura"));
        assert!(is_company("Alfa Consultoria Ltda.", ""));
        assert!(!is_company("Qualquer Gmail", "gmail"));
    }

    fn mail(html: &str) -> Vec<u8> {
        format!(
            "From: Helena Prado <{ADDR}>\r\nTo: b@example.test\r\nSubject: t\r\nMIME-Version: 1.0\r\n\
             Content-Type: text/html; charset=utf-8\r\n\r\n{html}"
        )
        .into_bytes()
    }

    #[test]
    fn view_cuts_only_the_signature_with_its_logo() {
        let raw = mail(
            "<style>.c{color:#0f6e78}</style><div>Helena Prado confirmou o segredo.</div>\
             <img src=\"https://t.example/corpo.png\"><div>Atenciosamente,</div>\
             <div><table><tr><td><img src=\"https://t.example/logo.png\"></td>\
             <td class=\"c\"><b>Helena Prado</b><br>Coordenadora de compras<br>(11) 5555-0142</td></tr></table>\
             <script>x()</script></div><div>De: Rafael</div><div>Enviado: ontem</div><div>Para: Helena</div>\
             <div>Assunto: privado</div><div>historico</div>",
        );
        let v = view(&raw, NAME, false).unwrap();
        assert!(v.document.contains("Coordenadora de compras"));
        assert!(v.document.contains("<table>") && v.document.contains("<img"));
        assert!(v.document.contains("color:#0f6e78"));
        for bad in [
            "segredo",
            "historico",
            "Rafael",
            "t.example",
            "mf-remote",
            "script",
        ] {
            assert!(!v.document.contains(bad), "sobrou {bad}: {}", v.document);
        }
        // Só a imagem do recorte conta.
        assert_eq!(v.remote_blocked, 1);
        let d = &v.document;
        assert_eq!(d.matches("<div").count(), d.matches("</div>").count());
        assert_eq!(d.matches("<td").count(), d.matches("</td>").count());
    }

    #[test]
    fn view_falls_back_to_text() {
        let raw = format!(
            "From: Helena Prado <{ADDR}>\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n\
             Oi <b>.\r\n\r\n-- \r\nHelena Prado\r\nObras <Sul>\r\n(11) 5555-0142\r\n"
        );
        let v = view(raw.as_bytes(), NAME, false).unwrap();
        assert!(v.document.contains("Obras &lt;Sul&gt;"));
        assert!(!v.document.contains("Oi"));
        assert!(view(b"From: a@b.c\r\n\r\nOi", NAME, false).is_none());
    }
}
