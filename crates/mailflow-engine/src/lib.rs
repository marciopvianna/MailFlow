//! Serviços de aplicação do MailFlow (Fase 2): contas, sincronização e fila
//! de envio. Junta armazenamento (`mailflow-storage`) e protocolos
//! (`mailflow-mail`) sem depender de Tauri: testável contra o GreenMail.
//!
//! Garantias (docs/MAIL_PROTOCOLS.md):
//! - mover e marcar no servidor só por ação do usuário (ADR 0019); remover,
//!   só pela política de retenção, desligada por padrão e com o backup
//!   provado antes (ADR 0022); o que some do servidor só vira `gone`;
//! - sincronizar de novo não duplica: `.eml` deduplicado por SHA-256 e
//!   localização por (pasta, UIDVALIDITY, UID) ou UIDL;
//! - o `.eml` é gravado antes da localização: se o app cair entre os dois,
//!   a próxima sincronização baixa de novo e só acrescenta a localização;
//! - envio incerto nunca é repetido sem decisão do usuário.

mod actions;
mod calendar;
mod export;
pub mod import;
mod index;
mod mbox;
mod received;
mod retention;
mod send;
mod sync;
mod watch;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use mailflow_core::CoreError;
use mailflow_core::account::{AccountSettings, IncomingProtocol, MailAccount};
use mailflow_mail::MailError;
use mailflow_mail::imap::ImapSession;
use mailflow_mail::pop3::Pop3Session;
use mailflow_storage::Store;
use serde::Serialize;

pub use actions::{ActionReport, Queued, QueuedMany, UNDO_SECS};
pub use export::{ExportReport, export_name};
pub use index::{IndexProgress, IndexReport};
pub use retention::{RetentionPlan, RetentionReport};
pub use send::{MAX_ATTACHMENTS_BYTES, OutgoingDraft, QueueReport, ReplyContext};
pub use sync::{SyncProgress, SyncReport};

/// De onde vêm as senhas (no app: o cofre do SO). Nunca guardadas aqui.
pub trait Secrets: Send + Sync {
    fn password(&self, account_id: &str) -> Result<String, EngineError>;
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error(transparent)]
    Mail(#[from] MailError),
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error("senha não encontrada no cofre")]
    MissingSecret,
    #[error("cofre de credenciais indisponível")]
    Vault,
    #[error("estado interno indisponível")]
    Poisoned,
    #[error("Nenhuma mensagem desta conversa está no servidor para esta ação.")]
    NotOnServer,
    #[error("Esta conta usa POP3, que não permite marcar nem mover mensagens no servidor.")]
    NotImap,
    #[error("Esta conta já está conectada.")]
    AlreadyConnected,
    #[error(
        "O servidor não informou qual é a pasta de destino. Indique em Configurações, na sua conta."
    )]
    NoServerFolder,
    #[error("A cópia neste computador não está íntegra, então nada foi movido para a Lixeira.")]
    LocalCopy,
    #[error("Não há espaço suficiente nesse lugar.")]
    NoSpace,
}

impl EngineError {
    pub fn code(&self) -> &'static str {
        match self {
            EngineError::Mail(e) => e.code(),
            EngineError::Core(e) => e.code(),
            EngineError::MissingSecret => "missing_secret",
            EngineError::Vault => "vault",
            EngineError::Poisoned => "poisoned",
            EngineError::NotOnServer => "not_on_server",
            EngineError::NotImap => "not_imap",
            EngineError::AlreadyConnected => "already_connected",
            EngineError::NoServerFolder => "no_server_folder",
            EngineError::LocalCopy => "local_copy",
            EngineError::NoSpace => "no_space",
        }
    }
}

#[derive(Clone)]
pub struct Engine {
    store: Arc<Mutex<Store>>,
    root: PathBuf,
    secrets: Arc<dyn Secrets>,
    /// Só em memória: o que os servidores já disseram nesta execução.
    seen: Arc<Mutex<sync::Seen>>,
}

/// Resultado do botão "testar conexão": cada lado separado.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ConnectionCheck {
    pub incoming: Result<(), String>,
    pub smtp: Result<(), String>,
}

/// A assinatura HTML é guardada já limpa (sem conteúdo ativo).
fn clean_signature(mut s: AccountSettings) -> AccountSettings {
    if !s.signature_html.is_empty() {
        s.signature_html = mailflow_mail::html::sanitize_signature(&s.signature_html);
    }
    s
}

impl Engine {
    pub fn new(store: Arc<Mutex<Store>>, root: PathBuf, secrets: Arc<dyn Secrets>) -> Engine {
        Engine {
            store,
            root,
            secrets,
            seen: Arc::default(),
        }
    }

    pub(crate) fn db(&self) -> Result<MutexGuard<'_, Store>, EngineError> {
        self.store.lock().map_err(|_| EngineError::Poisoned)
    }

    pub(crate) fn account(&self, id: &str) -> Result<MailAccount, EngineError> {
        Ok(self.db()?.mail_account(id)?.account)
    }

    /// Cria a conta, ou reativa a que já esteve conectada à mesma caixa (sem senha: o chamador guarda a senha no cofre com o id devolvido).
    pub fn create_account(
        &self,
        settings: &AccountSettings,
        now: i64,
    ) -> Result<MailAccount, EngineError> {
        let settings = clean_signature(settings.validate()?);
        let mut db = self.db()?;
        if db.mail_account_connected(&settings)? {
            return Err(EngineError::AlreadyConnected);
        }
        if let Some(back) = db.mail_account_reconnect(&settings)? {
            return Ok(back);
        }
        let account = MailAccount {
            id: uuid::Uuid::new_v4().hyphenated().to_string(),
            settings,
            enabled: true,
            created_at: now,
        };
        db.mail_account_insert(&account)?;
        Ok(account)
    }

    pub fn update_account(&self, id: &str, settings: &AccountSettings) -> Result<(), EngineError> {
        let s = clean_signature(settings.validate()?);
        let old = self.account(id)?.settings;
        let db = self.db()?;
        db.mail_account_update(id, &s)?;
        if (
            old.incoming_protocol,
            &old.incoming.host,
            &old.incoming.username,
        ) != (s.incoming_protocol, &s.incoming.host, &s.incoming.username)
        {
            // Pode ser outra caixa postal: a permissão de remover não a segue.
            db.retention_set(id, None)?;
        }
        Ok(())
    }

    /// Testa entrada e SMTP com a senha dada, sem gravar nada.
    pub async fn check_connection(
        settings: &AccountSettings,
        password: &str,
    ) -> Result<ConnectionCheck, EngineError> {
        let s = settings.validate()?;
        let incoming = match s.incoming_protocol {
            IncomingProtocol::Imap => match ImapSession::connect(&s.incoming, password).await {
                Ok(mut session) => {
                    let r = session.list_mailboxes().await.map(|_| ());
                    session.logout().await;
                    r
                }
                Err(e) => Err(e),
            },
            IncomingProtocol::Pop3 => match Pop3Session::connect(&s.incoming, password).await {
                Ok(mut session) => {
                    let r = session.stat().await.map(|_| ());
                    session.quit().await;
                    r
                }
                Err(e) => Err(e),
            },
        };
        let smtp = mailflow_mail::smtp::check(&s.smtp, password).await;
        Ok(ConnectionCheck {
            incoming: incoming.map_err(|e| e.code().to_string()),
            smtp: smtp.map_err(|e| e.code().to_string()),
        })
    }
}
