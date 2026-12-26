//! O que ficou guardado aqui sem conta conectada, e a volta de uma conta
//! desconectada (ADR 0025). Nada neste módulo apaga mensagem.

use mailflow_core::CoreError;
use mailflow_core::account::{AccountSettings, MailAccount};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::mail::now;
use crate::{Store, db_err};

/// Parte de `conversations.hidden` que diz "a conta está fora da lista".
const OFF_LIST: i64 = 2;

/// Conta sem conexão com mensagens guardadas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StoredAccount {
    pub id: String,
    pub name: String,
    pub email: String,
    /// Arquivo de importados; senão, conta desconectada.
    pub local: bool,
    pub messages: u32,
    pub on_list: bool,
}

fn json_err(_: serde_json::Error) -> CoreError {
    CoreError::Storage("configuração de conta ilegível".into())
}

/// A mesma caixa postal: protocolo, servidor de entrada e usuário.
fn same_mailbox(a: &AccountSettings, b: &AccountSettings) -> bool {
    a.incoming_protocol == b.incoming_protocol
        && a.incoming.host.eq_ignore_ascii_case(&b.incoming.host)
        && a.incoming
            .username
            .eq_ignore_ascii_case(&b.incoming.username)
}

fn set_on_list(c: &rusqlite::Connection, id: &str, on: bool) -> Result<(), CoreError> {
    c.execute(
        "UPDATE conversations SET hidden = CASE WHEN ?2 THEN hidden & ~?3 ELSE hidden | ?3 END
          WHERE account_id IN (SELECT id FROM accounts WHERE mail_account_id = ?1)",
        params![id, on, OFF_LIST],
    )
    .map(|_| ())
    .map_err(db_err)
}

impl Store {
    /// Já existe conta conectada para esta caixa postal?
    pub fn mail_account_connected(&self, s: &AccountSettings) -> Result<bool, CoreError> {
        Ok(self
            .mail_accounts()?
            .iter()
            .any(|a| same_mailbox(&a.account.settings, s)))
    }

    /// Se esta caixa postal já esteve conectada, volta a usar a conta de antes
    /// (a desconectada por último): as conversas continuam as mesmas, com
    /// pastas e fixadas, e nada é baixado de novo.
    pub fn mail_account_reconnect(
        &mut self,
        settings: &AccountSettings,
    ) -> Result<Option<MailAccount>, CoreError> {
        let at = now();
        let tx = self.conn.transaction().map_err(db_err)?;
        let old: Vec<(String, String, i64)> = tx
            .prepare(
                "SELECT id, settings_json, created_at FROM mail_accounts
                  WHERE removed_at IS NOT NULL AND local = 0 ORDER BY removed_at DESC, id",
            )
            .and_then(|mut q| {
                q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect()
            })
            .map_err(db_err)?;
        let mut found = None;
        for (id, raw, created_at) in old {
            let s: AccountSettings = serde_json::from_str(&raw).map_err(json_err)?;
            if same_mailbox(&s, settings) {
                found = Some((id, s, created_at));
                break;
            }
        }
        let Some((id, before, created_at)) = found else {
            return Ok(None);
        };
        let mut settings = settings.clone();
        // O formulário de conta nova não pede assinatura: a de antes continua.
        if settings.signature.is_empty() && settings.signature_html.is_empty() {
            settings.signature = before.signature;
            settings.signature_html = before.signature_html;
        }
        tx.execute(
            "UPDATE mail_accounts SET settings_json = ?2, removed_at = NULL, enabled = 1,
                    last_error = NULL, retention_days = NULL WHERE id = ?1",
            params![id, serde_json::to_string(&settings).map_err(json_err)?],
        )
        .map_err(db_err)?;
        // O que esperava na fila é de outra época: não age sozinho agora.
        tx.execute(
            "UPDATE server_actions SET state = 'cancelled', updated_at = ?2
              WHERE account_id = ?1 AND state IN ('pending', 'running')",
            params![id, at],
        )
        .map_err(db_err)?;
        tx.execute(
            "UPDATE outgoing_queue SET state = 'failed', last_error = 'disconnected', last_code = NULL,
                    next_attempt_at = NULL, updated_at = ?2
              WHERE account_id = ?1 AND state = 'queued'",
            params![id, at],
        )
        .map_err(db_err)?;
        // As marcas são conferidas por inteiro na primeira sincronização.
        tx.execute(
            "UPDATE mailboxes SET modseq = NULL WHERE account_id = ?1",
            [&id],
        )
        .map_err(db_err)?;
        set_on_list(&tx, &id, true)?;
        tx.commit().map_err(db_err)?;
        Ok(Some(MailAccount {
            id,
            settings,
            enabled: true,
            created_at,
        }))
    }

    /// Contas desconectadas e arquivo de importados que ainda têm mensagens.
    pub fn stored_accounts(&self) -> Result<Vec<StoredAccount>, CoreError> {
        self.conn
            .prepare(
                "SELECT ma.id, a.name, a.address, ma.local,
                        (SELECT count(*) FROM messages m WHERE m.account_id = a.id) AS n,
                        NOT EXISTS (SELECT 1 FROM conversations c
                                     WHERE c.account_id = a.id AND (c.hidden & ?1) <> 0)
                   FROM mail_accounts ma
                   JOIN accounts a ON a.mail_account_id = ma.id
                  WHERE (ma.removed_at IS NOT NULL OR ma.local = 1) AND n > 0
                  ORDER BY ma.local, ma.created_at, ma.id",
            )
            .and_then(|mut q| {
                q.query_map([OFF_LIST], |r| {
                    Ok(StoredAccount {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        email: r.get(2)?,
                        local: r.get(3)?,
                        messages: r.get(4)?,
                        on_list: r.get(5)?,
                    })
                })?
                .collect()
            })
            .map_err(db_err)
    }

    /// Tira da lista, da busca e dos contatos, ou põe de volta. Os arquivos e
    /// o backup continuam iguais. Não vale para conta conectada.
    pub fn stored_account_set(&mut self, id: &str, on_list: bool) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        let local: Option<bool> = tx
            .query_row(
                "SELECT local FROM mail_accounts WHERE id = ?1 AND (removed_at IS NOT NULL OR local = 1)",
                [id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let local = local.ok_or(CoreError::NotFound)?;
        if local {
            // Fora da lista, o arquivo de importados também não é reorganizado:
            // a reorganização devolveria as conversas à lista.
            tx.execute(
                "UPDATE mail_accounts SET removed_at = CASE WHEN ?2 THEN NULL ELSE ?3 END WHERE id = ?1",
                params![id, on_list, now()],
            )
            .map_err(db_err)?;
        }
        set_on_list(&tx, id, on_list)?;
        tx.commit().map_err(db_err)
    }

    /// O arquivo de importados recebeu algo: volta para a lista.
    pub(crate) fn local_account_show(&self, id: &str) -> Result<(), CoreError> {
        self.conn
            .execute(
                "UPDATE mail_accounts SET removed_at = NULL WHERE id = ?1 AND local = 1",
                [id],
            )
            .map_err(db_err)?;
        set_on_list(&self.conn, id, true)
    }

    /// Indica a pasta que faz o papel (`trash` ou `archive`), ou desfaz a
    /// indicação com `None`. Recusa se o servidor já disser qual é.
    pub fn mailbox_set_role(
        &mut self,
        account: &str,
        role: &str,
        mailbox: Option<i64>,
    ) -> Result<(), CoreError> {
        if !matches!(role, "trash" | "archive") {
            return Err(CoreError::InvalidInput(
                "papel de pasta desconhecido".into(),
            ));
        }
        let tx = self.conn.transaction().map_err(db_err)?;
        tx.execute(
            "UPDATE mailboxes SET role = NULL, user_role = NULL WHERE account_id = ?1 AND user_role = ?2
                AND (role IS NULL OR role = user_role)",
            params![account, role],
        )
        .map_err(db_err)?;
        if let Some(id) = mailbox {
            let informed: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM mailboxes WHERE account_id = ?1 AND role = ?2 AND present = 1)",
                    params![account, role],
                    |r| r.get(0),
                )
                .map_err(db_err)?;
            if informed {
                return Err(CoreError::InvalidInput(
                    "o servidor já informa esta pasta".into(),
                ));
            }
            let n = tx
                .execute(
                    "UPDATE mailboxes SET role = ?3, user_role = ?3
                      WHERE id = ?1 AND account_id = ?2 AND role IS NULL AND present = 1 AND selectable = 1",
                    params![id, account, role],
                )
                .map_err(db_err)?;
            if n == 0 {
                return Err(CoreError::InvalidInput(
                    "esta pasta não pode ser usada".into(),
                ));
            }
        }
        tx.commit().map_err(db_err)
    }
}

/// Depois de cada listagem: a indicação do usuário vale onde o servidor nada diz.
pub(crate) fn apply_user_roles(
    tx: &rusqlite::Transaction<'_>,
    account: &str,
) -> Result<(), CoreError> {
    tx.execute(
        "UPDATE mailboxes SET role = user_role
          WHERE account_id = ?1 AND user_role IS NOT NULL AND role IS NULL AND present = 1
            AND NOT EXISTS (SELECT 1 FROM mailboxes o WHERE o.account_id = ?1
                               AND o.role = mailboxes.user_role AND o.present = 1)",
        [account],
    )
    .map(|_| ())
    .map_err(db_err)
}
