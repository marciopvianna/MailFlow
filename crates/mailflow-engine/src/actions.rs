//! Ações do usuário no servidor (ADR 0019). Únicas escritas em mensagens que
//! já existem lá: `UID STORE` de `\Seen` e `\Flagged` e `UID MOVE`. Nunca EXPUNGE, DELETE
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
    /// `None`: só mudou a lista daqui, nada vai ao servidor.
    pub batch: Option<i64>,
    pub account_id: Option<String>,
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
        to: Option<i64>,
        now: i64,
    ) -> Result<Queued, EngineError> {
        let server = self.queue_on_server(conversation_id, action, None, to, now);
        // Arquivar vale também para o que não está na Caixa de entrada, em
        // conta POP3 ou importado: aí muda só a lista.
        let local = match action {
            ConversationAction::Archive => {
                self.db()?.conversation_archive(conversation_id, true)?
            }
            ConversationAction::Restore => {
                self.db()?.conversation_archive(conversation_id, false)?
            }
            ConversationAction::Read | ConversationAction::Unread
                if matches!(server, Err(EngineError::NotImap)) =>
            {
                let seen = action == ConversationAction::Read;
                self.db()?.pop3_set_seen(conversation_id, seen)?
            }
            _ => false,
        };
        match server {
            Err(EngineError::NotOnServer | EngineError::NotImap | EngineError::NoServerFolder)
                if local =>
            {
                Ok(Queued {
                    batch: None,
                    account_id: None,
                    messages: 0,
                    wait: 0,
                })
            }
            other => other,
        }
    }

    /// Exclui uma mensagem só: vai para a Lixeira do servidor.
    pub fn queue_message_trash(&self, message_id: i64, now: i64) -> Result<Queued, EngineError> {
        let conversation = self.db()?.message_conversation(message_id)?;
        self.queue_on_server(
            conversation,
            ConversationAction::Trash,
            Some(message_id),
            None,
            now,
        )
    }

    fn queue_on_server(
        &self,
        conversation_id: i64,
        action: ConversationAction,
        message: Option<i64>,
        to: Option<i64>,
        now: i64,
    ) -> Result<Queued, EngineError> {
        let plan = self
            .db()?
            .action_plan(conversation_id, action, message, to)?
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
        // Desfazer só existe para o que tira algo do lugar.
        let wait = if matches!(
            action,
            ConversationAction::Trash | ConversationAction::Archive | ConversationAction::Move
        ) {
            UNDO_SECS
        } else {
            0
        };
        let batch = self.db()?.actions_enqueue(&plan, now + wait)?;
        Ok(Queued {
            batch: Some(batch),
            account_id: Some(plan.account_id),
            messages: plan.targets.len() as u32,
            wait,
        })
    }

    /// (desfeita, conta a reorganizar). Falso: já foi ao servidor.
    /// `archived`: a conversa a devolver à lista, ao desfazer "Arquivar".
    pub fn undo_action(
        &self,
        batch: Option<i64>,
        archived: Option<i64>,
    ) -> Result<(bool, Option<String>), EngineError> {
        let db = self.db()?;
        let (n, account) = match batch {
            Some(b) => db.actions_cancel(b)?,
            None => (1, None),
        };
        if n == 0 {
            return Ok((false, None));
        }
        if let Some(id) = archived {
            db.conversation_archive(id, false)?;
        }
        Ok((true, account))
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
        (ActionOp::Star, _) => session.set_star(&uids, true).await,
        (ActionOp::Unstar, _) => session.set_star(&uids, false).await,
        // Sair de "Todos os e-mails" para um marcador é só acrescentá-lo.
        (ActionOp::Move, Some((_, name))) if first.from_all && !first.to_trash => {
            session.add_label(&uids, name).await
        }
        (ActionOp::Move, Some((_, name))) => session.move_to(&uids, name).await,
        (ActionOp::Move, None) => Err(MailError::MailboxNotFound),
    }
}
