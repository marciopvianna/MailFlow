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
    #[error("o acesso ao destino expirou ou foi retirado")]
    SignIn,
    #[error("a API do Google Drive não está ativada no projeto da credencial")]
    ApiDisabled,
    #[error("sem conexão com o destino")]
    Offline,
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
            BackupError::SignIn => "sign_in",
            BackupError::ApiDisabled => "api_disabled",
            BackupError::Offline => "offline",
            BackupError::Cancelled => "cancelled",
            BackupError::Local => "local_io",
            BackupError::Core(e) => e.code(),
        }
    }
}

/// Motivo que um destino remoto informa dentro de um `io::Error`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Fault {
    #[error("cancelado")]
    Cancelled,
    #[error("sem acesso")]
    SignIn,
    #[error("API desativada")]
    ApiDisabled,
    #[error("sem conexão")]
    Offline,
}

impl From<Fault> for io::Error {
    fn from(f: Fault) -> Self {
        io::Error::other(f)
    }
}

impl Fault {
    pub fn of(e: &io::Error) -> Option<Fault> {
        e.get_ref()?.downcast_ref::<Fault>().copied()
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
pub fn dest_err(e: io::Error) -> BackupError {
    match Fault::of(&e) {
        Some(Fault::Cancelled) => return BackupError::Cancelled,
        Some(Fault::SignIn) => return BackupError::SignIn,
        Some(Fault::ApiDisabled) => return BackupError::ApiDisabled,
        Some(Fault::Offline) => return BackupError::Offline,
        None => {}
    }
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
