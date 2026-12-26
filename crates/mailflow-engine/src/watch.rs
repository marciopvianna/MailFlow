//! Aviso imediato de mensagem nova (IMAP IDLE, RFC 2177).

use std::time::Duration;

use mailflow_core::account::IncomingProtocol;
use mailflow_mail::imap::ImapSession;

use crate::{Engine, EngineError};

/// O padrão pede para refazer o comando antes de 29 minutos.
const ROUND: Duration = Duration::from_secs(25 * 60);

impl Engine {
    /// Ouve a caixa de entrada numa conexão só para isso, até ela cair. Chama
    /// `news` ao conectar, pelo que chegou antes, e a cada mudança avisada.
    /// `Ok(false)` = o servidor não oferece o recurso.
    pub async fn watch_inbox(
        &self,
        account_id: &str,
        news: &(dyn Fn() + Send + Sync),
    ) -> Result<bool, EngineError> {
        let account = self.account(account_id)?;
        if account.settings.incoming_protocol != IncomingProtocol::Imap {
            return Ok(false);
        }
        let password = self.secrets.password(account_id)?;
        let mut session = ImapSession::connect(&account.settings.incoming, &password).await?;
        drop(password);
        if !session.features().await?.idle {
            session.logout().await;
            return Ok(false);
        }
        session.examine("INBOX").await?;
        news();
        loop {
            let (back, changed) = session.wait_change(ROUND).await?;
            session = back;
            if changed {
                news();
            }
        }
    }
}
