//! Busca em todas as mensagens (backlog 3.8): operadores, consulta FTS5,
//! escopo por conta/pasta e trecho com os termos marcados.

use mailflow_core::{
    CoreError, Cursor, MAX_SEARCH_LEN, MAX_SEARCH_PAGE, SearchHit, SearchPage, SearchQuery,
    TextPart, clamp_limit,
};
use rusqlite::params_from_iter;
use rusqlite::types::Value;

use crate::{Store, db_err};

const MAX_TERMS: usize = 12;
const SNIPPET_BEFORE: usize = 40;
const SNIPPET_LEN: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Any,
    Title,
    Sender,
    Recipients,
    Files,
}

/// Palavras consecutivas (já dobradas: minúsculas, sem acento); a última casa
/// por prefixo, como no índice.
type Term = Vec<String>;

/// Texto digitado, já interpretado.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    terms: Vec<(Field, Term)>,
    has_attachment: bool,
    /// Instantes UTC: `from` inclusivo, `until` exclusivo.
    from: Option<i64>,
    until: Option<i64>,
}

impl Parsed {
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty() && !self.has_attachment && self.from.is_none() && self.until.is_none()
    }

    /// Termos livres, os que podem estar no corpo.
    fn body_terms(&self) -> Vec<&Term> {
        self.terms_of(&[Field::Any])
    }

    fn terms_of(&self, fields: &[Field]) -> Vec<&Term> {
        self.terms
            .iter()
            .filter(|(f, _)| fields.contains(f))
            .map(|(_, t)| t)
            .collect()
    }

    /// Só letras e dígitos chegam aqui, entre aspas: nada digitado vira
    /// operador do FTS5.
    fn fts(&self) -> Option<String> {
        let parts: Vec<String> = self
            .terms
            .iter()
            .map(|(f, words)| {
                let col = match f {
                    Field::Any => "",
                    Field::Title => "title : ",
                    Field::Sender => "sender : ",
                    Field::Recipients => "recipients : ",
                    Field::Files => "files : ",
                };
                format!("{col}\"{}\"*", words.join(" "))
            })
            .collect();
        (!parts.is_empty()).then(|| parts.join(" AND "))
    }
}

/// Dobra um caractere como o tokenizador (`remove_diacritics 2`), para as
/// letras latinas com acento; as demais só vão para minúscula.
fn fold(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e',
        'ì'..='ï' | 'ī' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ō' | 'ő' => 'o',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'š' | 'ś' => 's',
        'ž' | 'ź' | 'ż' => 'z',
        _ => c,
    }
}

/// Texto dobrado (sem acento, em minúsculas), para comparar e ordenar.
pub(crate) fn fold_text(s: &str) -> String {
    s.chars().filter(|c| !is_mark(*c)).map(fold).collect()
}

/// Acento combinante (texto decomposto, comum no macOS): parte da palavra,
/// mas não conta como letra.
fn is_mark(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}

/// Palavras de um texto: (início, fim, palavra dobrada), em caracteres.
fn tokens(chars: &[char]) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_alphanumeric() {
            i += 1;
            continue;
        }
        let start = i;
        let mut word = String::new();
        while i < chars.len() && (chars[i].is_alphanumeric() || is_mark(chars[i])) {
            if !is_mark(chars[i]) {
                word.push(fold(chars[i]));
            }
            i += 1;
        }
        out.push((start, i, word));
    }
    out
}

fn term(text: &str) -> Term {
    let chars: Vec<char> = text.chars().collect();
    tokens(&chars).into_iter().map(|(_, _, w)| w).collect()
}

/// Dias desde 1970-01-01 (calendário gregoriano; algoritmo de Hinnant).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `31/12/2025`, `2025-12-31`, `12/2025`, `2025-12` ou `2025` → começo do
/// período, em dias. `None` se não for uma data.
fn parse_day(s: &str) -> Option<i64> {
    let parts: Vec<&str> = s.split(['/', '-', '.']).collect();
    let year_first = parts[0].len() == 4;
    let num = |p: &str| -> Option<i64> {
        (!p.is_empty() && p.len() <= 4 && p.bytes().all(|b| b.is_ascii_digit()))
            .then(|| p.parse().ok())
            .flatten()
    };
    let n: Vec<i64> = parts.iter().map(|p| num(p)).collect::<Option<_>>()?;
    let (y, m, d) = match (n.as_slice(), year_first) {
        ([y], true) => (*y, 1, 1),
        ([y, m], true) => (*y, *m, 1),
        ([m, y], false) => (*y, *m, 1),
        ([y, m, d], true) => (*y, *m, *d),
        ([d, m, y], false) => (*y, *m, *d),
        _ => return None,
    };
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let max_day = match m {
        2 => 28 + i64::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    ((1900..=9999).contains(&y) && (1..=max_day).contains(&d)).then(|| days_from_civil(y, m, d))
}

/// Separa por espaço, mantendo junto o que está entre aspas (`de:"Ana Maria"`).
fn pieces(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in raw.chars() {
        match c {
            '"' | '“' | '”' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Interpreta o texto digitado. `tz_offset_min` = minutos a leste de UTC, para
/// as datas valerem no dia local. Operador incompleto (`de:`) é ignorado;
/// data que não dá para entender é procurada como texto.
pub fn parse(raw: &str, tz_offset_min: i32) -> Parsed {
    let mut p = Parsed::default();
    let tz = i64::from(tz_offset_min.clamp(-14 * 60, 14 * 60)) * 60;
    for piece in pieces(raw) {
        let mut field = Field::Any;
        let mut text = piece.as_str();
        if let Some((op, value)) = piece.split_once(':') {
            let op: String = op.chars().map(fold).collect();
            let known = match op.as_str() {
                "de" | "from" => Some(Field::Sender),
                "para" | "to" => Some(Field::Recipients),
                "assunto" | "subject" | "asunto" => Some(Field::Title),
                "anexo" | "arquivo" | "filename" | "adjunto" | "archivo" => Some(Field::Files),
                _ => None,
            };
            if let Some(f) = known {
                field = f;
                text = value;
            } else if matches!(op.as_str(), "tem" | "has" | "tiene") {
                let v: String = value.chars().map(fold).collect();
                if matches!(
                    v.as_str(),
                    "anexo" | "anexos" | "attachment" | "attachments" | "adjunto" | "adjuntos"
                ) {
                    p.has_attachment = true;
                    continue;
                }
            } else if matches!(
                op.as_str(),
                "antes" | "before" | "depois" | "after" | "despues"
            ) {
                if value.is_empty() {
                    continue;
                }
                if let Some(day) = parse_day(value) {
                    let at = day * 86_400 - tz;
                    if matches!(op.as_str(), "antes" | "before") {
                        p.until = Some(p.until.map_or(at, |x| x.min(at)));
                    } else {
                        p.from = Some(p.from.map_or(at, |x| x.max(at)));
                    }
                    continue;
                }
            }
        }
        let words = term(text);
        if !words.is_empty() && p.terms.len() < MAX_TERMS {
            p.terms.push((field, words));
        }
    }
    p
}

/// Intervalos de caracteres onde os termos aparecem, em ordem e sem sobreposição.
fn matches(chars: &[char], terms: &[&Term]) -> Vec<(usize, usize)> {
    let toks = tokens(chars);
    let mut out: Vec<(usize, usize)> = Vec::new();
    for i in 0..toks.len() {
        for t in terms {
            let Some(window) = toks.get(i..i + t.len()) else {
                continue;
            };
            let last = t.len() - 1;
            let hit = window
                .iter()
                .zip(t.iter())
                .enumerate()
                .all(|(k, (tok, w))| {
                    if k == last {
                        tok.2.starts_with(w.as_str())
                    } else {
                        tok.2 == *w
                    }
                });
            if hit {
                out.push((window[0].0, window[last].1));
            }
        }
    }
    out.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (s, e) in out {
        match merged.last_mut() {
            Some(l) if s <= l.1 => l.1 = l.1.max(e),
            _ => merged.push((s, e)),
        }
    }
    merged
}

/// Trecho em torno do primeiro termo, com os termos marcados. O `bool` diz se
/// algum termo foi encontrado no texto.
fn excerpt(text: &str, terms: &[&Term]) -> (Vec<TextPart>, bool) {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = joined.chars().collect();
    let found = matches(&chars, terms);
    let mut start = found
        .first()
        .map_or(0, |(s, _)| s.saturating_sub(SNIPPET_BEFORE));
    // Começa numa palavra inteira, sem passar do termo encontrado.
    if start > 0 {
        let limit = found[0].0;
        start = (start..limit)
            .find(|&i| chars[i] == ' ')
            .map_or(start, |i| i + 1);
    }
    let end = (start + SNIPPET_LEN).min(chars.len());
    let mut parts = Vec::new();
    let mut push = |s: String, hit: bool| {
        if !s.is_empty() {
            parts.push(TextPart { text: s, hit });
        }
    };
    let mut pos = start;
    let mut plain = String::from(if start > 0 { "…" } else { "" });
    for &(s, e) in found.iter().filter(|(s, _)| *s < end) {
        let e = e.min(end);
        plain.extend(&chars[pos..s]);
        push(std::mem::take(&mut plain), false);
        push(chars[s..e].iter().collect(), true);
        pos = e;
    }
    plain.extend(&chars[pos..end]);
    if end < chars.len() {
        plain.push('…');
    }
    push(plain, false);
    (parts, !found.is_empty())
}

/// Refaz o trecho de um resultado com o texto completo e os nomes dos anexos,
/// quando a prévia guardada não mostra o que foi encontrado.
pub fn refine(hit: &mut SearchHit, parsed: &Parsed, body: &str, files: &[String]) {
    hit.needs_text = false;
    let (parts, found) = excerpt(body, &parsed.body_terms());
    if found {
        hit.snippet = parts;
        return;
    }
    let file_terms = parsed.terms_of(&[Field::Any, Field::Files]);
    for name in files {
        let (parts, found) = excerpt(name, &file_terms);
        if found {
            hit.snippet = vec![TextPart {
                text: "Anexo: ".into(),
                hit: false,
            }];
            hit.snippet.extend(parts);
            return;
        }
    }
}

impl Store {
    /// Busca por recência em assunto, remetente, destinatários, nomes de
    /// anexo e texto. Sem pasta do servidor, conversas só de Spam/Lixeira
    /// ficam de fora.
    pub fn search(&self, q: &SearchQuery) -> Result<SearchPage, CoreError> {
        if q.text.chars().count() > MAX_SEARCH_LEN {
            return Err(CoreError::InvalidInput("busca muito longa".into()));
        }
        let parsed = parse(&q.text, q.tz_offset_min);
        if parsed.is_empty() {
            return Ok(SearchPage::default());
        }
        let limit = clamp_limit(q.limit, MAX_SEARCH_PAGE);
        let mut args: Vec<Value> = Vec::new();
        let mut sql = String::from(
            "SELECT m.id, m.conversation_id, c.title, m.sender, m.sent_at, m.body_text,
                    m.eml_id IS NOT NULL
               FROM messages m JOIN conversations c ON c.id = m.conversation_id WHERE 1 = 1",
        );
        if let Some(fts) = parsed.fts() {
            sql.push_str(
                " AND m.id IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?)",
            );
            args.push(Value::Text(fts));
        }
        if parsed.has_attachment {
            sql.push_str(
                " AND (m.attachment_name IS NOT NULL OR EXISTS (SELECT 1 FROM mail_messages mm
                        WHERE mm.eml_id = m.eml_id AND mm.has_attachments = 1))",
            );
        }
        if let Some(at) = parsed.from {
            sql.push_str(" AND m.sent_at >= ?");
            args.push(Value::Integer(at));
        }
        if let Some(at) = parsed.until {
            sql.push_str(" AND m.sent_at < ?");
            args.push(Value::Integer(at));
        }
        match q.mailbox_id {
            None => sql.push_str(" AND c.hidden = 0"),
            Some(mb) => {
                if self.mailbox_is_starred(mb)? {
                    sql.push_str(
                        " AND c.hidden = 0 AND EXISTS (SELECT 1 FROM message_locations l
                             JOIN mailboxes b ON b.id = l.mailbox_id
                            WHERE l.eml_id = m.eml_id AND (l.remote_state = 'present' OR l.retired_at IS NOT NULL)
                              AND (l.flags & 4) = 4
                              AND b.account_id = (SELECT account_id FROM mailboxes WHERE id = ?))",
                    );
                } else {
                    sql.push_str(
                        " AND EXISTS (SELECT 1 FROM message_locations l
                            WHERE l.eml_id = m.eml_id AND (l.remote_state = 'present' OR l.retired_at IS NOT NULL)
                              AND l.mailbox_id = ?)",
                    );
                }
                args.push(Value::Integer(mb));
            }
        }
        if let Some(folder) = q.folder_id {
            sql.push_str(&format!(
                " AND c.folder_id IN ({})",
                crate::queries::FOLDER_AND_BELOW
            ));
            args.push(Value::Integer(folder));
        }
        if q.filter != mailflow_core::ConversationFilter::All {
            sql.push_str(&format!(
                " AND c.id IN (SELECT id FROM conversations WHERE {})",
                crate::queries::filter_sql(q.filter)
            ));
        }
        if let Some(account) = q.account_id {
            sql.push_str(" AND c.account_id = ?");
            args.push(Value::Integer(account));
        }
        if let Some(raw) = &q.cursor {
            let c = Cursor::decode(raw)?;
            sql.push_str(" AND (m.sent_at < ? OR (m.sent_at = ? AND m.id < ?))");
            args.extend([
                Value::Integer(c.ts),
                Value::Integer(c.ts),
                Value::Integer(c.id),
            ]);
        }
        sql.push_str(" ORDER BY m.sent_at DESC, m.id DESC LIMIT ?");
        args.push(Value::Integer(i64::from(limit) + 1));

        let body_terms = parsed.body_terms();
        let wants_text = !parsed.terms_of(&[Field::Any, Field::Files]).is_empty();
        let mut stmt = self.conn.prepare_cached(&sql).map_err(db_err)?;
        let mut items: Vec<SearchHit> = stmt
            .query_map(params_from_iter(args), |r| {
                let preview: String = r.get(5)?;
                let real: bool = r.get(6)?;
                let (snippet, found) = excerpt(&preview, &body_terms);
                Ok(SearchHit {
                    message_id: r.get(0)?,
                    conversation_id: r.get(1)?,
                    title: r.get(2)?,
                    sender: r.get(3)?,
                    sent_at: r.get(4)?,
                    snippet,
                    needs_text: real && wants_text && !found,
                })
            })
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)?;
        let next_cursor = if items.len() > limit as usize {
            items.truncate(limit as usize);
            items.last().map(|h| {
                Cursor {
                    ts: h.sent_at,
                    id: h.message_id,
                }
                .encode()
            })
        } else {
            None
        };
        let pending: i64 = self
            .conn
            .query_row(
                "SELECT count(*) FROM messages WHERE indexed = 0 AND eml_id IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        Ok(SearchPage {
            items,
            next_cursor,
            pending: pending as u32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fts(raw: &str) -> Option<String> {
        parse(raw, 0).fts()
    }

    fn marked(parts: &[TextPart]) -> String {
        parts
            .iter()
            .map(|p| {
                if p.hit {
                    format!("[{}]", p.text)
                } else {
                    p.text.clone()
                }
            })
            .collect()
    }

    #[test]
    fn typed_text_never_becomes_an_fts_operator() {
        assert_eq!(fts("proposta"), Some("\"proposta\"*".into()));
        assert_eq!(
            fts("  a OR b* \"x y\" "),
            Some("\"a\"* AND \"or\"* AND \"b\"* AND \"x y\"*".into())
        );
        assert_eq!(fts("-- ** ()"), None);
        assert!(parse("de: \"\" assunto:", 0).is_empty());
        // Pontuação separa palavras, como no índice (antes colava e não achava).
        assert_eq!(fts("ana@x.org"), Some("\"ana x org\"*".into()));
        assert_eq!(fts("https://x.org/a"), Some("\"https x org a\"*".into()));
    }

    #[test]
    fn operators_work_in_the_three_languages() {
        let pt = parse("de:ana assunto:obra anexo:nota tem:anexo depois:01/2026", 0);
        for q in [
            "from:ana subject:obra filename:nota has:attachment after:2026-01",
            "de:ana asunto:obra adjunto:nota tiene:adjunto después:01/2026",
        ] {
            assert_eq!(fts(q), fts("de:ana assunto:obra anexo:nota"), "{q}");
            let p = parse(q, 0);
            assert!(p.has_attachment, "{q}");
            assert_eq!(p.from, pt.from, "{q}");
        }
    }

    #[test]
    fn operators_and_dates() {
        assert_eq!(
            fts("de:\"Ana Maria\" Para:bia assunto:revisão anexo:nota.pdf contrato"),
            Some(
                "sender : \"ana maria\"* AND recipients : \"bia\"* AND title : \"revisao\"* \
                 AND files : \"nota pdf\"* AND \"contrato\"*"
                    .into()
            )
        );
        let p = parse("tem:anexo depois:01/12/2025 antes:2026", -180);
        assert!(p.has_attachment && p.terms.is_empty());
        // Meia-noite no Brasil (UTC-3) = 03:00 UTC.
        assert_eq!(p.from, Some(1_764_547_200 + 3 * 3600));
        assert_eq!(p.until, Some(1_767_225_600 + 3 * 3600));
        assert_eq!(parse_day("2024-02-29"), Some(19_782));
        assert_eq!(parse_day("02/2024"), parse_day("2024-02-01"));
        for bad in [
            "29/02/2025",
            "13/2025",
            "32/01/2025",
            "ontem",
            "1",
            "",
            "//",
        ] {
            assert_eq!(parse_day(bad), None, "{bad}");
        }
        // Data incompreensível vira texto: sem resultado, em vez de ignorada.
        assert!(parse("antes:ontem", 0).fts().is_some());
    }

    #[test]
    fn excerpt_marks_terms_like_the_index_finds_them() {
        let p = parse("revisao", 0);
        let body = format!(
            "{}a Revisão final.\n\n{}",
            "ç ".repeat(100),
            "x".repeat(300)
        );
        let (parts, found) = excerpt(&body, &p.body_terms());
        let s = marked(&parts);
        assert!(found && s.contains("a [Revisão] final."), "{s}");
        assert!(s.starts_with('…') && s.ends_with('…'));

        let one = |q: &str, text: &str| marked(&excerpt(text, &parse(q, 0).body_terms()).0);
        assert_eq!(one("ana", "banana Anabela"), "banana [Anabela]");
        assert_eq!(
            one("\"ana maria\"", "ana e ana mariana"),
            "ana e [ana mariana]"
        );
        assert_eq!(one("cafe", "cafe\u{301} bom"), "[cafe\u{301}] bom");
        assert_eq!(one("nada", "curto"), "curto");
        assert_eq!(one("a", ""), "");
        // Termo só de remetente não é marcado no corpo.
        assert_eq!(one("de:ana", "ana"), "ana");
    }

    #[test]
    fn refine_uses_body_then_attachment_name() {
        let mut h = SearchHit {
            message_id: 1,
            conversation_id: 1,
            title: String::new(),
            sender: String::new(),
            sent_at: 0,
            snippet: vec![],
            needs_text: true,
        };
        let files = ["outro.txt".to_string(), "Contrato-final.pdf".to_string()];
        refine(
            &mut h,
            &parse("contrato", 0),
            "segue o arquivo pedido",
            &files,
        );
        assert_eq!(marked(&h.snippet), "Anexo: [Contrato]-final.pdf");
        refine(&mut h, &parse("contrato", 0), "o contrato segue", &files);
        assert_eq!(marked(&h.snippet), "o [contrato] segue");
        assert!(!h.needs_text);
    }
}
