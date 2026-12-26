//! Rascunhos do compositor (ADR 0015). Ficam só neste computador.

use mailflow_core::CoreError;
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::{Store, db_err};

/// Texto digitado num rascunho (o limite da mensagem pronta é dos provedores).
const MAX_BODY: usize = 2 * 1024 * 1024;
const MAX_FIELD: usize = 64 * 1024;
const MAX_FILES: usize = 100;
const MAX_LIST: i64 = 200;

/// Arquivo anexado a um rascunho: só a referência, nunca os bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftFile {
    pub path: String,
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftRow {
    pub id: String,
    pub account_id: String,
    pub eml_id: Option<String>,
    /// `new`, `reply`, `reply_all` ou `forward`.
    pub mode: String,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
    pub include_original: bool,
    pub files: Vec<DraftFile>,
    pub updated_at: i64,
}

/// Linha da lista de rascunhos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DraftSummary {
    pub id: String,
    pub mode: String,
    /// Conversa da mensagem respondida; nula em mensagem nova.
    pub conversation_id: Option<i64>,
    /// Assunto digitado ou, sem ele, o título da conversa.
    pub title: String,
    pub to: String,
    pub preview: String,
    pub updated_at: i64,
}

const COLS: &str = "d.id, d.account_id, d.eml_id, d.mode, d.to_text, d.cc_text, d.bcc_text, d.subject, \
                    d.body, d.include_original, d.attachments_json, d.updated_at";

fn row(r: &Row<'_>) -> rusqlite::Result<DraftRow> {
    let files: String = r.get(10)?;
    Ok(DraftRow {
        id: r.get(0)?,
        account_id: r.get(1)?,
        eml_id: r.get(2)?,
        mode: r.get(3)?,
        to: r.get(4)?,
        cc: r.get(5)?,
        bcc: r.get(6)?,
        subject: r.get(7)?,
        body: r.get(8)?,
        include_original: r.get(9)?,
        files: serde_json::from_str(&files).unwrap_or_default(),
        updated_at: r.get(11)?,
    })
}

impl Store {
    /// Cria ou substitui o rascunho. O id é gerado pela interface.
    pub fn draft_save(&self, d: &DraftRow) -> Result<(), CoreError> {
        if d.id.len() != 36 || !d.id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return Err(CoreError::InvalidInput("rascunho".into()));
        }
        let field = [&d.to, &d.cc, &d.bcc, &d.subject]
            .iter()
            .any(|f| f.len() > MAX_FIELD);
        if field || d.body.len() > MAX_BODY || d.files.len() > MAX_FILES {
            return Err(CoreError::InvalidInput("rascunho grande demais".into()));
        }
        let files = serde_json::to_string(&d.files).unwrap_or_else(|_| "[]".into());
        self.conn
            .execute(
                "INSERT INTO drafts(id, account_id, eml_id, mode, to_text, cc_text, bcc_text, subject,
                                    body, include_original, attachments_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(id) DO UPDATE SET account_id = ?2, eml_id = ?3, mode = ?4, to_text = ?5,
                    cc_text = ?6, bcc_text = ?7, subject = ?8, body = ?9, include_original = ?10,
                    attachments_json = ?11, updated_at = ?12",
                params![
                    d.id,
                    d.account_id,
                    d.eml_id,
                    d.mode,
                    d.to,
                    d.cc,
                    d.bcc,
                    d.subject,
                    d.body,
                    d.include_original,
                    files,
                    d.updated_at
                ],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn draft_get(&self, id: &str) -> Result<Option<DraftRow>, CoreError> {
        self.conn
            .query_row(
                &format!("SELECT {COLS} FROM drafts d WHERE d.id = ?1"),
                [id],
                row,
            )
            .optional()
            .map_err(db_err)
    }

    /// Rascunho mais recente de uma conversa.
    pub fn draft_for_conversation(
        &self,
        conversation_id: i64,
    ) -> Result<Option<DraftRow>, CoreError> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {COLS} FROM drafts d JOIN messages m ON m.eml_id = d.eml_id
                      WHERE m.conversation_id = ?1 ORDER BY d.updated_at DESC LIMIT 1"
                ),
                [conversation_id],
                row,
            )
            .optional()
            .map_err(db_err)
    }

    /// Mensagem da interface para o `.eml` respondido (se ainda visível).
    pub fn message_for_eml(&self, eml_id: &str) -> Result<Option<i64>, CoreError> {
        self.conn
            .query_row("SELECT id FROM messages WHERE eml_id = ?1", [eml_id], |r| {
                r.get(0)
            })
            .optional()
            .map_err(db_err)
    }

    /// Caminhos dos anexos citados por rascunhos.
    pub fn draft_files(&self) -> Result<Vec<String>, CoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT attachments_json FROM drafts")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(db_err)?;
        let mut out = Vec::new();
        for json in rows {
            // Lista ilegível: quem chama não pode concluir que nada é citado.
            let files: Vec<DraftFile> = serde_json::from_str(&json.map_err(db_err)?)
                .map_err(|_| CoreError::InvalidInput("rascunho".into()))?;
            out.extend(files.into_iter().map(|f| f.path));
        }
        Ok(out)
    }

    pub fn drafts_list(&self) -> Result<Vec<DraftSummary>, CoreError> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT d.id, d.mode, m.conversation_id, d.subject, coalesce(c.title, ''), d.to_text,
                        substr(d.body, 1, 200), d.updated_at
                   FROM drafts d
                   LEFT JOIN messages m ON m.eml_id = d.eml_id
                   LEFT JOIN conversations c ON c.id = m.conversation_id
                  ORDER BY d.updated_at DESC, d.id LIMIT ?1",
            )
            .map_err(db_err)?;
        stmt.query_map([MAX_LIST], |r| {
            let subject: String = r.get(3)?;
            let conv: String = r.get(4)?;
            let to: String = r.get(5)?;
            let body: String = r.get(6)?;
            let title = [subject.trim(), conv.trim()]
                .into_iter()
                .find(|t| !t.is_empty())
                .unwrap_or("(sem assunto)")
                .to_string();
            Ok(DraftSummary {
                id: r.get(0)?,
                mode: r.get(1)?,
                conversation_id: r.get(2)?,
                title,
                to: to.chars().take(200).collect(),
                preview: body.split_whitespace().collect::<Vec<_>>().join(" "),
                updated_at: r.get(7)?,
            })
        })
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)
    }

    /// Descartado pelo usuário ou enviado.
    pub fn draft_delete(&self, id: &str) -> Result<(), CoreError> {
        self.conn
            .execute("DELETE FROM drafts WHERE id = ?1", [id])
            .map_err(db_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        let s = Store::open_in_memory().unwrap();
        s.conn
            .execute_batch(
                "INSERT INTO accounts(id, name, address, color, mail_account_id) VALUES (1, 'Eu', 'eu@x.org', '#000', 'a');
                 INSERT INTO eml_objects(id, account_key, rel_path, sha256, size, availability, stored_at)
                   VALUES ('e1', 'a', 'p', printf('%064d', 1), 1, 'complete', 1);
                 INSERT INTO conversations(id, account_id, title, participants, last_at, last_preview, thread_key)
                   VALUES (7, 1, 'Obra', 'Ana', 1, '', 'k');
                 INSERT INTO messages(id, conversation_id, account_id, sender, is_sent, sent_at, body_text, eml_id)
                   VALUES (70, 7, 1, 'Ana', 0, 1, '', 'e1');",
            )
            .unwrap();
        s
    }

    fn draft(n: u8, eml: Option<&str>) -> DraftRow {
        DraftRow {
            id: format!("00000000-0000-4000-8000-0000000000{n:02}"),
            account_id: "a".into(),
            eml_id: eml.map(str::to_string),
            mode: if eml.is_some() { "reply" } else { "new" }.into(),
            to: "ana@x.org".into(),
            body: "Olá\n\n  tudo bem?".into(),
            files: vec![DraftFile {
                path: "C:/x/nota.pdf".into(),
                name: "nota.pdf".into(),
                size: 9,
            }],
            updated_at: n as i64,
            ..DraftRow::default()
        }
    }

    #[test]
    fn saves_replaces_lists_and_deletes() {
        let s = store();
        let mut d = draft(1, Some("e1"));
        s.draft_save(&d).unwrap();
        d.body = "novo texto".into();
        d.updated_at = 5;
        s.draft_save(&d).unwrap();
        s.draft_save(&draft(2, None)).unwrap();
        assert_eq!(s.draft_get(&d.id).unwrap().unwrap(), d);
        assert_eq!(s.draft_for_conversation(7).unwrap().unwrap(), d);
        assert_eq!(s.draft_for_conversation(8).unwrap(), None);
        assert_eq!(s.message_for_eml("e1").unwrap(), Some(70));
        assert_eq!(s.draft_files().unwrap(), ["C:/x/nota.pdf", "C:/x/nota.pdf"]);
        let l = s.drafts_list().unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(
            (l[0].title.as_str(), l[0].conversation_id),
            ("Obra", Some(7))
        );
        assert_eq!(
            (l[1].title.as_str(), l[1].conversation_id),
            ("(sem assunto)", None)
        );
        assert_eq!(l[1].preview, "Olá tudo bem?");
        s.draft_delete(&d.id).unwrap();
        assert_eq!(s.draft_get(&d.id).unwrap(), None);
        assert_eq!(s.drafts_list().unwrap().len(), 1);
    }

    #[test]
    fn rejects_bad_id_mode_and_size() {
        let s = store();
        let mut d = draft(1, None);
        d.id = "../x".into();
        assert!(s.draft_save(&d).is_err());
        let mut d = draft(1, None);
        d.mode = "outro".into();
        assert!(s.draft_save(&d).is_err());
        let mut d = draft(1, None);
        d.body = "a".repeat(MAX_BODY + 1);
        assert!(s.draft_save(&d).is_err());
        assert!(s.drafts_list().unwrap().is_empty());
    }
}
