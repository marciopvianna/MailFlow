use std::io;

use mailflow_core::CoreError;

/// Erros com código estável; nunca carregam caminho, conteúdo ou chave.
#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("o destino do backup não está acessível")]
    Destination,
    #[error("não há espaço suficiente")]
    NoSpace,
    #[error("a chave de recuperação não é a deste backup")]
    WrongKey,
    #[error("isto não é uma chave de recuperação do MailFlow")]
    InvalidKey,
    #[error("o backup está danificado ou foi alterado")]
    Damaged,
    #[error("o backup foi feito por uma versão mais nova do MailFlow")]
    Newer,
    #[error("nenhum backup do MailFlow nesta pasta")]
    NotFound,
    #[error("cancelado")]
    Cancelled,
    #[error("falha de leitura ou gravação neste computador")]
    Local,
    #[error(transparent)]
    Core(#[from] CoreError),
}

impl BackupError {
    pub fn code(&self) -> &'static str {
        match self {
            BackupError::Destination => "destination",
            BackupError::NoSpace => "no_space",
            BackupError::WrongKey => "wrong_key",
            BackupError::InvalidKey => "invalid_key",
            BackupError::Damaged => "damaged",
            BackupError::Newer => "newer_format",
            BackupError::NotFound => "not_found",
            BackupError::Cancelled => "cancelled",
            BackupError::Local => "local_io",
            BackupError::Core(e) => e.code(),
        }
    }
}

pub type Res<T> = Result<T, BackupError>;

fn no_space(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
    )
}

/// Erro ao falar com o destino.
pub(crate) fn dest_err(e: io::Error) -> BackupError {
    if no_space(&e) {
        BackupError::NoSpace
    } else {
        BackupError::Destination
    }
}

/// Erro em arquivo deste computador.
pub(crate) fn local_err(e: io::Error) -> BackupError {
    if no_space(&e) {
        BackupError::NoSpace
    } else {
        BackupError::Local
    }
}
