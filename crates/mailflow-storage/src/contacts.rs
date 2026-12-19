//! Contatos: quem escreveu para o usuário ou recebeu dele (ADR 0016).
//! Projeção das mensagens visíveis, refeita depois de cada agrupamento.

use std::collections::{HashMap, HashSet};

use mailflow_core::{ConversationSummary, CoreError, MAX_PAGE, Page, clamp_limit};
use rusqlite::{Row, params};
use serde::Serialize;

use crate::queries::{CONV_COLS, conv_from_row};
use crate::search::fold_text;
use crate::{Store, db_err};

const MAX_NAME: usize = 120;
const MAX_ADDR: usize = 320;
const MAX_QUERY: usize = 200;
const SUGGESTIONS: i64 = 8;
const CONVERSATIONS: i64 = 50;
/// Separa nome e endereço no cursor; nunca aparece neles (controle removido).
const SEP: char = '\u{1f}';

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Contact {
    pub address: String,
    /// Vazio quando só se conhece o endereço.
    pub name: String,
    pub sent_to: u32,
    pub received: u32,
    pub last_at: i64,
}

const COLS: &str = "address, name, sent_to, received, last_at";

fn contact(r: &Row<'_>) -> rusqlite::Result<Contact> {
    Ok(Contact {
        address: r.get(0)?,
        name: r.get(1)?,
        sent_to: r.get(2)?,
        received: r.get(3)?,
        last_at: r.get(4)?,
    })
}

/// Nome vindo do cabeçalho: sem controles, sem aspas em volta, curto. Um
/// "nome" que é outro endereço é descartado: seria fácil enganar com ele.
fn clean_name(raw: &str) -> String {
    let s: String = raw
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect();
    let s = s.trim().trim_matches(['"', '\'']).trim();
    if s.contains('@') {
        return String::new();
    }
    s.chars().take(MAX_NAME).collect()
}

fn clean_addr(raw: &str) -> Option<String> {
    let a = raw.trim().to_lowercase();
    let ok = a.len() <= MAX_ADDR
        && a.split_once('@')
            .is_some_and(|(l, d)| !l.is_empty() && !d.is_empty())
        && !a
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "<>,;\"".contains(c));
    ok.then_some(a)
}

#[derive(Default)]
struct Acc {
    /// Nome que a própria pessoa usa ao escrever, do e-mail mais recente.
    own: Option<(i64, String)>,
    /// Nome usado por quem escreveu para ela.
    given: Option<(i64, String)>,
    sent_to: u32,
    received: u32,
    last_at: i64,
}

fn newer(slot: &mut Option<(i64, String)>, at: i64, name: &str) {
    let n = clean_name(name);
    if !n.is_empty() && slot.as_ref().is_none_or(|(t, _)| at >= *t) {
        *slot = Some((at, n));
    }
}

fn like(term: &str) -> String {
    let mut s = String::from("%");
    for c in term.chars() {
        if matches!(c, '%' | '_' | '\\') {
            s.push('\\');
        }
        s.push(c);
    }
    s.push('%');
    s
}

impl Store {
    /// Refaz a tabela de contatos a partir das conversas visíveis.
    pub fn contacts_refresh(&mut self) -> Result<u32, CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        let mut all: HashMap<String, Acc> = HashMap::new();
        {
            let me: HashSet<String> = tx
                .prepare("SELECT lower(address) FROM accounts")
                .map_err(db_err)?
                .query_map([], |r| r.get(0))
                .map_err(db_err)?
                .collect::<Result<_, _>>()
                .map_err(db_err)?;
            let mut stmt = tx
                .prepare(
                    "SELECT m.is_sent, m.sent_at, mm.from_addr, mm.from_name,
                            CASE WHEN m.is_sent THEN mm.recipients_json ELSE '[]' END
                       FROM messages m
                       JOIN mail_messages mm ON mm.eml_id = m.eml_id
                       JOIN conversations c ON c.id = m.conversation_id
                      WHERE c.hidden = 0",
                )
                .map_err(db_err)?;
            let mut rows = stmt.query([]).map_err(db_err)?;
            while let Some(r) = rows.next().map_err(db_err)? {
                let sent: bool = r.get(0).map_err(db_err)?;
                let at: i64 = r.get(1).map_err(db_err)?;
                if sent {
                    let json: String = r.get(4).map_err(db_err)?;
                    let to: Vec<(Option<String>, String)> =
                        serde_json::from_str(&json).unwrap_or_default();
                    let mut seen = HashSet::new();
                    for (name, addr) in to {
                        let Some(a) = clean_addr(&addr).filter(|a| !me.contains(a)) else {
                            continue;
                        };
                        if !seen.insert(a.clone()) {
                            continue;
                        }
                        let c = all.entry(a).or_default();
                        c.sent_to += 1;
                        c.last_at = c.last_at.max(at);
                        newer(&mut c.given, at, name.as_deref().unwrap_or(""));
                    }
                } else {
                    let addr: Option<String> = r.get(2).map_err(db_err)?;
                    let name: Option<String> = r.get(3).map_err(db_err)?;
                    let Some(a) = addr
                        .as_deref()
                        .and_then(clean_addr)
                        .filter(|a| !me.contains(a))
                    else {
                        continue;
                    };
                    let c = all.entry(a).or_default();
                    c.received += 1;
                    c.last_at = c.last_at.max(at);
                    newer(&mut c.own, at, name.as_deref().unwrap_or(""));
                }
            }
            tx.execute("DELETE FROM contacts", []).map_err(db_err)?;
            let mut ins = tx
                .prepare(
                    "INSERT INTO contacts(address, name, sort_key, search_key, sent_to, received, last_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                )
                .map_err(db_err)?;
            for (addr, c) in &all {
                let name = c
                    .own
                    .as_ref()
                    .or(c.given.as_ref())
                    .map_or("", |n| n.1.as_str());
                let sort = fold_text(if name.is_empty() { addr } else { name });
                let search = fold_text(&format!("{name} {addr}"));
                ins.execute(params![
                    addr, name, sort, search, c.sent_to, c.received, c.last_at
                ])
                .map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(all.len() as u32)
    }

    /// Contatos em ordem alfabética. `known`: só com quem o usuário já falou.
    pub fn contacts_list(
        &self,
        text: &str,
        known: bool,
        cursor: Option<&str>,
        limit: u32,
    ) -> Result<Page<Contact>, CoreError> {
        let limit = clamp_limit(limit, MAX_PAGE);
        let bad = || CoreError::InvalidInput("cursor".into());
        let after = cursor
            .map(|c| c.split_once(SEP).ok_or_else(bad))
            .transpose()?;
        let term: String = text.trim().chars().take(MAX_QUERY).collect();
        let mut stmt = self
            .conn
            .prepare_cached(&format!(
                "SELECT {COLS}, sort_key FROM contacts
                  WHERE (?1 = 0 OR sent_to > 0)
                    AND search_key LIKE ?2 ESCAPE '\\'
                    AND (?3 IS NULL OR (sort_key, address) > (?3, ?4))
                  ORDER BY sort_key, address LIMIT ?5"
            ))
            .map_err(db_err)?;
        let mut rows: Vec<(Contact, String)> = stmt
            .query_map(
                params![
                    known,
                    like(&fold_text(&term)),
                    after.map(|a| a.0),
                    after.map(|a| a.1),
                    limit as i64 + 1
                ],
                |r| Ok((contact(r)?, r.get(5)?)),
            )
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)?;
        let more = rows.len() > limit as usize;
        rows.truncate(limit as usize);
        let next_cursor = rows
            .last()
            .filter(|_| more)
            .map(|(c, key)| format!("{key}{SEP}{}", c.address));
        Ok(Page {
            items: rows.into_iter().map(|r| r.0).collect(),
            next_cursor,
        })
    }

    /// Sugestões ao digitar um destinatário: primeiro quem o usuário mais usa.
    pub fn contacts_suggest(&self, text: &str) -> Result<Vec<Contact>, CoreError> {
        let term: String = text.trim().chars().take(MAX_QUERY).collect();
        if term.is_empty() {
            return Ok(Vec::new());
        }
        let key = fold_text(&term);
        let mut stmt = self
            .conn
            .prepare_cached(&format!(
                "SELECT {COLS} FROM contacts WHERE search_key LIKE ?1 ESCAPE '\\'
                  ORDER BY sent_to > 0 DESC,
                           (sort_key LIKE ?2 ESCAPE '\\' OR address LIKE ?2 ESCAPE '\\') DESC,
                           sent_to DESC, received DESC, address LIMIT ?3"
            ))
            .map_err(db_err)?;
        let any = like(&key);
        stmt.query_map(params![any, &any[1..], SUGGESTIONS], contact)
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)
    }

    /// Conversas em que a pessoa escreveu ou recebeu algo do usuário.
    pub fn contact_conversations(
        &self,
        address: &str,
    ) -> Result<Vec<ConversationSummary>, CoreError> {
        let Some(addr) = clean_addr(address) else {
            return Err(CoreError::InvalidInput("endereço".into()));
        };
        let quoted = serde_json::to_string(&addr).unwrap_or_default();
        let mut stmt = self
            .conn
            .prepare_cached(&format!(
                "SELECT {CONV_COLS} FROM conversations
                  WHERE hidden = 0 AND id IN (
                        SELECT m.conversation_id FROM messages m
                          JOIN mail_messages mm ON mm.eml_id = m.eml_id
                         WHERE lower(mm.from_addr) = ?1
                            OR (m.is_sent AND instr(lower(mm.recipients_json), ?2) > 0))
                  ORDER BY last_at DESC, id DESC LIMIT ?3"
            ))
            .map_err(db_err)?;
        stmt.query_map(params![addr, quoted, CONVERSATIONS], conv_from_row)
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        let s = Store::open_in_memory().unwrap();
        s.conn
            .execute_batch(
                "INSERT INTO accounts(id, name, address, color, mail_account_id) VALUES (1, 'Eu', 'Eu@x.org', '#000', 'a');
                 INSERT INTO conversations(id, account_id, title, participants, last_at, last_preview, thread_key, hidden)
                   VALUES (1, 1, 'Um', '', 30, '', 'k1', 0), (2, 1, 'Dois', '', 40, '', 'k2', 0), (3, 1, 'Spam', '', 50, '', 'k3', 1);",
            )
            .unwrap();
        s
    }

    fn msg(s: &Store, n: i64, conv: i64, sent: bool, from: (&str, &str), to: &str) {
        s.conn
            .execute(
                "INSERT INTO eml_objects(id, account_key, rel_path, sha256, size, availability, stored_at)
                 VALUES ('e' || ?1, 'a', 'p' || ?1, printf('%064d', ?1), 1, 'complete', 1)",
                [n],
            )
            .unwrap();
        s.conn
            .execute(
                "INSERT INTO mail_messages(eml_id, account_id, from_name, from_addr, recipients_json, summarized_at)
                 VALUES ('e' || ?1, 'a', ?2, ?3, ?4, 1)",
                params![n, from.0, from.1, to],
            )
            .unwrap();
        s.conn
            .execute(
                "INSERT INTO messages(conversation_id, account_id, sender, is_sent, sent_at, body_text, eml_id)
                 VALUES (?2, 1, '', ?3, ?1, '', 'e' || ?1)",
                params![n, conv, sent],
            )
            .unwrap();
    }

    fn filled() -> Store {
        let mut s = store();
        msg(&s, 10, 1, false, ("Ana V.", "ANA@x.org"), "[]");
        msg(&s, 20, 1, false, ("\"Ána Velha\"", "ana@x.org"), "[]");
        msg(
            &s,
            30,
            1,
            true,
            ("Eu", "eu@x.org"),
            r#"[["Aninha","ana@x.org"],[null,"ana@x.org"],["Bia","bia@x.org"],[null,"EU@x.org"]]"#,
        );
        msg(
            &s,
            40,
            2,
            false,
            ("banco@x.org", "nao-responda@x.org"),
            "[]",
        );
        msg(&s, 50, 3, false, ("Golpe", "golpe@x.org"), "[]");
        assert_eq!(s.contacts_refresh().unwrap(), 3);
        s
    }

    #[test]
    fn aggregates_names_counts_and_skips_me_and_spam() {
        let s = filled();
        let p = s.contacts_list("", false, None, 50).unwrap();
        let v: Vec<_> = p
            .items
            .iter()
            .map(|c| (c.address.as_str(), c.name.as_str(), c.sent_to, c.received))
            .collect();
        assert_eq!(
            v,
            vec![
                ("ana@x.org", "Ána Velha", 1, 2),
                ("bia@x.org", "Bia", 1, 0),
                ("nao-responda@x.org", "", 0, 1),
            ]
        );
        assert_eq!(p.next_cursor, None);
    }

    #[test]
    fn filters_and_pages() {
        let s = filled();
        let known = s.contacts_list("", true, None, 1).unwrap();
        assert_eq!(known.items[0].address, "ana@x.org");
        let next = s
            .contacts_list("", true, known.next_cursor.as_deref(), 1)
            .unwrap();
        assert_eq!(next.items[0].address, "bia@x.org");
        assert_eq!(next.next_cursor, None);
        assert_eq!(
            s.contacts_list("ANA", false, None, 9).unwrap().items.len(),
            1
        );
        assert!(
            s.contacts_list("%", false, None, 9)
                .unwrap()
                .items
                .is_empty()
        );
        assert!(s.contacts_list("", false, Some("x"), 9).is_err());
    }

    #[test]
    fn suggests_people_i_write_to_first() {
        let s = filled();
        let v = s.contacts_suggest("x.org").unwrap();
        assert_eq!(v.last().unwrap().address, "nao-responda@x.org");
        assert_eq!(s.contacts_suggest("bi").unwrap()[0].address, "bia@x.org");
        assert!(s.contacts_suggest("  ").unwrap().is_empty());
    }

    #[test]
    fn conversations_of_a_contact() {
        let s = filled();
        let ids = |a: &str| -> Vec<i64> {
            s.contact_conversations(a)
                .unwrap()
                .iter()
                .map(|c| c.id)
                .collect()
        };
        assert_eq!(ids("Bia@x.org"), vec![1]);
        assert_eq!(ids("nao-responda@x.org"), vec![2]);
        assert!(ids("golpe@x.org").is_empty());
        assert!(s.contact_conversations("x").is_err());
    }
}
