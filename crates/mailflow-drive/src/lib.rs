//! Google Drive como destino de backup (ADR 0021).
//!
//! - Permissão `drive.file`: o MailFlow só enxerga os arquivos que ele criou.
//! - Login no navegador do usuário, com PKCE; a volta chega por uma escuta em
//!   127.0.0.1 que só existe durante o login.
//! - Nomes no Drive podem se repetir: arquivos são achados por propriedades
//!   privadas do app e conferidos pelo SHA-256 que o Google calcula.
//! - Nenhum endereço, token ou nome de arquivo vai para log ou erro.

mod api;
mod folder;
mod login;

pub use api::{Client, Session, Urls};
pub use folder::{DriveFolder, find_backups, find_ids};
pub use login::{Login, LoginError, TIME_LIMIT, Tokens};
