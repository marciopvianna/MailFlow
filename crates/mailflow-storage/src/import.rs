//! Mensagens importadas de arquivos (ADR 0018).

use mailflow_core::CoreError;
use mailflow_core::account::{AccountSettings, IncomingProtocol, Security, SentCopy, ServerConfig};
use rusqlite::{OptionalExtension, params};

use crate::mail::{SummaryRow, now};
use crate::{Store, db_err};

/// Nome da conta sem servidor, como aparece no filtro de contas.
pub const LOCAL_NAME: &str = "Arquivo importado";

/// Localização no servidor fora de Rascunhos (o compositor cuida deles).
const ON_SERVER: &str = "EXISTS(SELECT 1 FROM message_locations l
    JOIN mailboxes b ON b.id = l.mailbox_id
   WHERE l.eml_id = e.id AND coalesce(b.role, '') <> 'drafts')";

fn json_err(_: serde_json::Error) -> CoreError {
    CoreError::Storage("conta local".into())
}

fn local_settings() -> AccountSettings {
    let none = ServerConfig {
        host: String::new(),
        port: 0,
        security: Security::Tls,
        username: String::new(),
        trust: Default::default(),
    };
    AccountSettings {
        display_name: LOCAL_NAME.into(),
        email: String::new(),
        incoming_protocol: IncomingProtocol::Imap,
        incoming: none.clone(),
        smtp: none,
        sent_copy: SentCopy::None,
        signature: String::new(),
        signature_html: String::new(),
    }
}

impl Store {
    /// Conta sem servidor para o que foi importado; criada na primeira vez.
    /// `email` (opcional) diz quais mensagens são do próprio usuário.
    pub fn local_account_ensure(&self, email: &str) -> Result<String, CoreError> {
        let found: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT id, settings_json FROM mail_accounts WHERE local = 1
                  ORDER BY removed_at IS NOT NULL, removed_at DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_err)?;
        let (id, mut settings) = match found {
            Some((id, raw)) => (id, serde_json::from_str(&raw).map_err(json_err)?),
            None => (
                uuid::Uuid::new_v4().hyphenated().to_string(),
                local_settings(),
            ),
        };
        if !email.is_empty() {
            settings.email = email.into();
        }
        let raw = serde_json::to_string(&settings).map_err(json_err)?;
        self.conn
            .execute(
                "INSERT INTO mail_accounts(id, settings_json, enabled, created_at, local)
                 VALUES (?1, ?2, 0, ?3, 1)
                 ON CONFLICT(id) DO UPDATE SET settings_json = excluded.settings_json",
                params![id, raw, now()],
            )
            .map_err(db_err)?;
        self.local_account_show(&id)?;
        Ok(id)
    }

    /// Contas com conversas a organizar: as conectadas e a local.
    pub fn indexable_accounts(&self) -> Result<Vec<String>, CoreError> {
        self.conn
            .prepare(
                "SELECT id FROM mail_accounts WHERE removed_at IS NULL ORDER BY created_at, id",
            )
            .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
            .map_err(db_err)
    }

    /// A conta já tem esta mensagem, visível e com o arquivo no lugar? Vale o
    /// mesmo Message-ID, remetente e data: os bytes mudam entre o servidor e o
    /// arquivo (cabeçalhos acrescentados, fim de linha). Sem Message-ID, só
    /// bytes iguais contam, em `eml_persist`.
    pub fn import_known(&self, account: &str, s: &SummaryRow) -> Result<bool, CoreError> {
        let Some(mid) = &s.message_id else {
            return Ok(false);
        };
        self.conn
            .prepare_cached(&format!(
                "SELECT EXISTS(SELECT 1 FROM mail_messages mm
                   JOIN eml_objects e ON e.id = mm.eml_id AND e.availability = 'complete'
                  WHERE mm.account_id = ?1 AND mm.message_id = ?2
                    AND lower(mm.from_addr) IS lower(?3) AND mm.sent_date IS ?4
                    AND (EXISTS(SELECT 1 FROM imported_messages i WHERE i.eml_id = e.id)
                      OR EXISTS(SELECT 1 FROM outgoing_queue o
                                 WHERE o.eml_id = e.id AND o.state <> 'cancelled')
                      OR {ON_SERVER}))"
            ))
            .and_then(|mut q| {
                q.query_row(params![account, mid, s.from_addr, s.sent_date], |r| {
                    r.get(0)
                })
            })
            .map_err(db_err)
    }

    /// Registra a mensagem importada e o seu resumo. Devolve se é nova aqui.
    pub fn import_record(
        &mut self,
        eml_id: &str,
        account: &str,
        summary: &SummaryRow,
        source: &str,
        in_sent: bool,
        folder_id: Option<i64>,
    ) -> Result<bool, CoreError> {
        self.mail_message_upsert(eml_id, account, summary)?;
        let n = self
            .conn
            .execute(
                &format!(
                    "INSERT INTO imported_messages(eml_id, source, in_sent, folder_id, imported_at)
                     SELECT e.id, ?2, ?3, ?4, ?5 FROM eml_objects e
                      WHERE e.id = ?1 AND NOT {ON_SERVER}
                     ON CONFLICT(eml_id) DO NOTHING"
                ),
                params![eml_id, source, in_sent, folder_id, now()],
            )
            .map_err(db_err)?;
        Ok(n > 0)
    }

    /// Põe as conversas importadas na pasta pedida. Quem já está numa pasta fica.
    pub fn import_apply_folders(&mut self, ui_account: i64) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        tx.execute(
            "UPDATE conversations SET folder_id = x.folder_id
               FROM (SELECT m.conversation_id AS cid, max(i.folder_id) AS folder_id
                       FROM imported_messages i JOIN messages m ON m.eml_id = i.eml_id
                      WHERE i.folder_id IS NOT NULL GROUP BY m.conversation_id) x
              WHERE conversations.id = x.cid AND conversations.account_id = ?1
                AND conversations.folder_id IS NULL",
            [ui_account],
        )
        .map_err(db_err)?;
        tx.execute(
            "UPDATE imported_messages SET folder_id = NULL
              WHERE folder_id IS NOT NULL AND eml_id IN
                    (SELECT m.eml_id FROM messages m JOIN conversations c ON c.id = m.conversation_id
                      WHERE c.account_id = ?1)",
            [ui_account],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)
    }
}
