//! Adaptadores de protocolo do MailFlow: TLS, IMAP, POP3, SMTP e MIME.
//!
//! Não acessa banco nem cofre: recebe configuração e senha, devolve bytes e
//! metadados. Erros nunca carregam senha, corpo, assunto ou destinatários; o
//! texto devolvido pelo servidor também não é repassado (pode ecoar dados).

pub mod clean;
pub mod compose;
pub mod designed;
pub mod html;
pub mod ical;
pub mod imap;
pub mod mime;
pub mod pop3;
pub mod remote;
pub mod signature;
pub mod smtp;
pub mod tls;
pub mod update;

use std::io;

/// Tamanho máximo aceito para uma mensagem baixada (igual ao limite do armazenamento).
pub const MAX_MESSAGE_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum MailError {
    #[error("configuração inválida: {0}")]
    InvalidConfig(&'static str),
    #[error("não foi possível conectar ao servidor ({0})")]
    Connect(String),
    #[error("tempo esgotado esperando o servidor")]
    Timeout,
    #[error("o certificado do servidor não é confiável")]
    Certificate,
    #[error("falha na negociação TLS")]
    Tls,
    #[error("o servidor não oferece STARTTLS; a conexão não segue sem criptografia")]
    StartTlsUnavailable,
    #[error("usuário ou senha recusados pelo servidor")]
    Auth,
    #[error("resposta inesperada do servidor ({0})")]
    Protocol(&'static str),
    #[error("a conexão caiu")]
    ConnectionLost,
    #[error("mensagem maior que o limite")]
    TooLarge,
    #[error("pasta não encontrada no servidor")]
    MailboxNotFound,
    #[error("o servidor não permite mover mensagens com segurança")]
    MoveUnsupported,
    #[error("a pasta mudou no servidor; sincronize e tente de novo")]
    StaleTarget,
    #[error("o servidor não permite apagar uma mensagem sem arriscar outras")]
    ExactRemovalUnsupported,
}

impl MailError {
    /// Código estável para a UI e para logs.
    pub fn code(&self) -> &'static str {
        match self {
            MailError::InvalidConfig(_) => "invalid_config",
            MailError::Connect(_) => "connect",
            MailError::Timeout => "timeout",
            MailError::Certificate => "certificate",
            MailError::Tls => "tls",
            MailError::StartTlsUnavailable => "starttls_unavailable",
            MailError::Auth => "auth",
            MailError::Protocol(_) => "protocol",
            MailError::ConnectionLost => "connection_lost",
            MailError::TooLarge => "too_large",
            MailError::MailboxNotFound => "mailbox_not_found",
            MailError::MoveUnsupported => "move_unsupported",
            MailError::StaleTarget => "stale_target",
            MailError::ExactRemovalUnsupported => "exact_removal_unsupported",
        }
    }

    /// Vale tentar de novo mais tarde sem mudar nada na configuração.
    pub fn is_transient(&self) -> bool {
        matches!(
            self,
            MailError::Connect(_) | MailError::Timeout | MailError::ConnectionLost
        )
    }

    pub(crate) fn connect(e: io::Error) -> MailError {
        MailError::Connect(io_kind(&e).into())
    }

    pub(crate) fn tls_io(e: io::Error) -> MailError {
        let cert = e
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<rustls::Error>())
            .is_some_and(|r| matches!(r, rustls::Error::InvalidCertificate(_)));
        if cert {
            MailError::Certificate
        } else if is_disconnect(&e) {
            MailError::ConnectionLost
        } else {
            MailError::Tls
        }
    }

    pub(crate) fn io(e: io::Error) -> MailError {
        if e.kind() == io::ErrorKind::TimedOut {
            MailError::Timeout
        } else {
            MailError::ConnectionLost
        }
    }
}

fn is_disconnect(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::UnexpectedEof
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::BrokenPipe
    )
}

fn io_kind(e: &io::Error) -> &'static str {
    match e.kind() {
        io::ErrorKind::ConnectionRefused => "recusada",
        io::ErrorKind::TimedOut => "tempo esgotado",
        io::ErrorKind::NotFound => "servidor não encontrado",
        io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted => "interrompida",
        io::ErrorKind::HostUnreachable | io::ErrorKind::NetworkUnreachable => "sem rota",
        _ => "erro de rede",
    }
}
