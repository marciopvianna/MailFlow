//! Ações do usuário no servidor (ADR 0019). Únicas escritas em mensagens que
//! já existem lá: `UID STORE` de `\Seen` e `UID MOVE`. Nunca EXPUNGE, DELETE
//! nem `\Deleted`.

use mailflow_core::ConversationAction;
use mailflow_core::account::IncomingProtocol;
use mailflow_mail::MailError;
use mailflow_mail::imap::ImapSession;
use mailflow_storage::actions::{ActionOp, ActionRow};
use serde::Serialize;

use crate::{Engine, EngineError};

/// Tempo para desfazer antes de mover algo no servidor.
pub const UNDO_SECS: i64 = 10;

/// O que ficou na fila depois de um clique.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Queued {
    pub batch: i64,
    pub account_id: String,
    pub messages: u32,
    /// Segundos até ir ao servidor.
    pub wait: i64,
}

/// Só contagens e código, para o evento da interface.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct ActionReport {
    pub done: u32,
    pub moved: u32,
    pub failed: u32,
    pub error: Option<&'static str>,
}

fn same_group(a: &ActionRow, b: &ActionRow) -> bool {
    a.mailbox_id == b.mailbox_id
        && a.uid_validity == b.uid_validity
        && a.op == b.op
        && a.destination == b.destination
}

impl Engine {
    /// Põe a ação na fila. Bloqueante: para a Lixeira, lê e confere os `.eml`.
    pub fn queue_action(
        &self,
        conversation_id: i64,
        action: ConversationAction,
        now: i64,
    ) -> Result<Queued, EngineError> {
        let plan = self
            .db()?
            .action_plan(conversation_id, action)?
            .ok_or(EngineError::NotOnServer)?;
        if self.account(&plan.account_id)?.settings.incoming_protocol != IncomingProtocol::Imap {
            return Err(EngineError::NotImap);
        }
        if plan.targets.is_empty() {
            return Err(EngineError::NotOnServer);
        }
        if plan.op == ActionOp::Move && plan.destination.is_none() {
            return Err(EngineError::NoServerFolder);
        }
        if action == ConversationAction::Trash {
            // O servidor costuma esvaziar a Lixeira sozinho: a cópia daqui
            // precisa estar inteira antes (hash conferido na leitura).
            for t in &plan.targets {
                let eml = self.db()?.eml_ref(&t.eml_id);
                eml.and_then(|r| r.read(&self.root))
                    .map_err(|_| EngineError::LocalCopy)?;
            }
        }
        let wait = if plan.op == ActionOp::Move {
            UNDO_SECS
        } else {
            0
        };
        let batch = self.db()?.actions_enqueue(&plan, now + wait)?;
        Ok(Queued {
            batch,
            account_id: plan.account_id,
            messages: plan.targets.len() as u32,
            wait,
        })
    }

    /// (quantas saíram da fila, conta). Zero: já foi ao servidor.
    pub fn undo_action(&self, batch: i64) -> Result<(u32, Option<String>), EngineError> {
        Ok(self.db()?.actions_cancel(batch)?)
    }

    pub fn has_due_actions(&self, account_id: &str, now: i64) -> Result<bool, EngineError> {
        Ok(self.db()?.actions_due(account_id, now)?)
    }

    /// Executa as ações vencidas da conta. Queda de conexão devolve o resto
    /// para a fila; repetir um UID que já saiu da pasta não tem efeito.
    pub async fn run_actions(
        &self,
        account_id: &str,
        now: i64,
    ) -> Result<ActionReport, EngineError> {
        let mut report = ActionReport::default();
        let rows = self.db()?.actions_claim(account_id, now)?;
        if rows.is_empty() {
            return Ok(report);
        }
        let opened = async {
            let account = self.account(account_id)?;
            let password = self.secrets.password(account_id)?;
            let mut s = ImapSession::connect(&account.settings.incoming, &password).await?;
            let server = format!(
                "{}:{}",
                account.settings.incoming.host, account.settings.incoming.port
            );
            let features = self.server_features(&server, &mut s).await?;
            Ok::<_, EngineError>((s, features.mv))
        }
        .await;
        let (mut session, can_move) = match opened {
            Ok(x) => x,
            Err(e) => {
                self.db()?.actions_retry(&rows, e.code())?;
                return Err(e);
            }
        };
        let mut left = rows.as_slice();
        while let Some(first) = left.first() {
            let n = left.iter().take_while(|r| same_group(first, r)).count();
            let group = &left[..n];
            match apply(&mut session, group, can_move).await {
                Ok(()) => {
                    self.db()?.actions_done(group)?;
                    report.done += n as u32;
                    if first.op == ActionOp::Move {
                        report.moved += n as u32;
                    }
                }
                Err(e) if e.is_transient() => {
                    self.db()?.actions_retry(left, e.code())?;
                    report.error = Some(e.code());
                    return Ok(report);
                }
                Err(e) => {
                    self.db()?.actions_fail(group, e.code())?;
                    report.failed += n as u32;
                    report.error = Some(e.code());
                }
            }
            left = &left[n..];
        }
        session.logout().await;
        Ok(report)
    }
}

async fn apply(
    session: &mut ImapSession,
    group: &[ActionRow],
    can_move: bool,
) -> Result<(), MailError> {
    let first = &group[0];
    if first.op == ActionOp::Move && !can_move {
        // COPY + \Deleted + EXPUNGE poderia apagar mensagens de terceiros.
        return Err(MailError::MoveUnsupported);
    }
    let state = session.select(&first.mailbox).await?;
    if state.uid_validity != first.uid_validity {
        // Os UIDs mudaram de dono: agir atingiria outra mensagem.
        return Err(MailError::StaleTarget);
    }
    let mut uids: Vec<u32> = group.iter().map(|r| r.uid).collect();
    if group.iter().any(|r| r.attempts > 0) {
        // A tentativa anterior pode ter chegado lá antes de a conexão cair.
        uids = session.existing(&uids).await?;
        if uids.is_empty() {
            return Ok(());
        }
    }
    match (first.op, &first.destination) {
        (ActionOp::Seen, _) => session.set_seen(&uids, true).await,
        (ActionOp::Unseen, _) => session.set_seen(&uids, false).await,
        (ActionOp::Move, Some((_, name))) => session.move_to(&uids, name).await,
        (ActionOp::Move, None) => Err(MailError::MailboxNotFound),
    }
}
