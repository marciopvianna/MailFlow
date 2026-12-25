//! Cofre de credenciais (spec §12, ADR 0008).
//!
//! Senhas e tokens ficam **somente** no cofre do SO: Gerenciador de
//! Credenciais no Windows, Secret Service no Linux, Keystore no Android. Nada é gravado em
//! arquivo, banco, log ou backup. Se o cofre não estiver disponível, o
//! MailFlow pede nova autenticação; nunca cai para texto puro.
//!
//! Erros não carregam segredos nem o identificador da credencial.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use keyring_core::{CredentialStore, Entry, Error as KError};
use serde::Serialize;

/// Serviço sob o qual todas as credenciais do MailFlow são gravadas.
pub const SERVICE: &str = "app.mailflow.desktop";
/// Maior segredo aceito (tokens OAuth cabem com folga).
pub const MAX_SECRET_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    Password,
    OAuthRefresh,
    /// Chave de recuperação do backup; o UUID é o do backup.
    BackupKey,
    /// Credencial do app no Google (client_id e client_secret), em JSON.
    OAuthClient,
}

impl SecretKind {
    fn as_str(self) -> &'static str {
        match self {
            SecretKind::Password => "password",
            SecretKind::OAuthRefresh => "oauth-refresh",
            SecretKind::BackupKey => "backup-key",
            SecretKind::OAuthClient => "oauth-client",
        }
    }
}

/// Referência a uma credencial: conta (UUID) + tipo. Nunca o endereço de e-mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretRef {
    user: String,
}

impl SecretRef {
    pub fn new(account_uuid: &str, kind: SecretKind) -> Result<Self, VaultError> {
        if !is_uuid(account_uuid) {
            return Err(VaultError::Invalid);
        }
        Ok(SecretRef {
            user: format!("{}:{}", account_uuid.to_ascii_lowercase(), kind.as_str()),
        })
    }
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    WindowsCredentialManager,
    SecretService,
    AndroidKeystore,
    /// Só em testes: memória, sem persistência.
    Memory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultError {
    #[error("cofre do sistema indisponível")]
    Unavailable,
    #[error("cofre do sistema bloqueado")]
    Locked,
    #[error("falha no cofre do sistema")]
    Platform,
    #[error("credencial inválida")]
    Invalid,
}

impl VaultError {
    pub fn code(self) -> &'static str {
        match self {
            VaultError::Unavailable => "vault_unavailable",
            VaultError::Locked => "vault_locked",
            VaultError::Platform => "vault_failure",
            VaultError::Invalid => "invalid_input",
        }
    }
}

fn map_err(e: KError) -> VaultError {
    match e {
        KError::NoStorageAccess(_) => VaultError::Locked,
        KError::NoDefaultStore => VaultError::Unavailable,
        KError::Invalid(..) | KError::TooLong(..) | KError::BadEncoding(_) => VaultError::Invalid,
        _ => VaultError::Platform,
    }
}

/// Resultado do teste de ida e volta no cofre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VaultStatus {
    pub backend: Option<Backend>,
    pub available: bool,
    pub error: Option<VaultError>,
}

pub struct Vault {
    store: Arc<CredentialStore>,
    backend: Backend,
}

impl Vault {
    /// Cofre nativo do SO.
    pub fn native() -> Result<Self, VaultError> {
        #[cfg(windows)]
        {
            let store = windows_native_keyring_store::Store::new().map_err(map_err)?;
            Ok(Vault {
                store,
                backend: Backend::WindowsCredentialManager,
            })
        }
        #[cfg(target_os = "linux")]
        {
            let store = zbus_secret_service_keyring_store::Store::new().map_err(map_err)?;
            Ok(Vault {
                store,
                backend: Backend::SecretService,
            })
        }
        #[cfg(target_os = "android")]
        {
            let store = android_native_keyring_store::Store::new().map_err(map_err)?;
            Ok(Vault {
                store,
                backend: Backend::AndroidKeystore,
            })
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
        {
            Err(VaultError::Unavailable)
        }
    }

    /// Cofre em memória para testes.
    pub fn memory() -> Self {
        Vault {
            store: keyring_core::mock::Store::new().expect("mock store"),
            backend: Backend::Memory,
        }
    }

    pub fn backend(&self) -> Backend {
        self.backend
    }

    fn entry(&self, user: &str) -> Result<Entry, VaultError> {
        Entry::new_in_store(&self.store, SERVICE, user).map_err(map_err)
    }

    pub fn set(&self, r: &SecretRef, secret: &str) -> Result<(), VaultError> {
        if secret.is_empty() || secret.len() > MAX_SECRET_BYTES {
            return Err(VaultError::Invalid);
        }
        self.entry(&r.user)?.set_password(secret).map_err(map_err)
    }

    pub fn get(&self, r: &SecretRef) -> Result<Option<String>, VaultError> {
        match self.entry(&r.user)?.get_password() {
            Ok(s) => Ok(Some(s)),
            Err(KError::NoEntry) => Ok(None),
            Err(e) => Err(map_err(e)),
        }
    }

    /// Apaga a credencial. Devolve falso se ela não existia.
    pub fn delete(&self, r: &SecretRef) -> Result<bool, VaultError> {
        match self.entry(&r.user)?.delete_credential() {
            Ok(()) => Ok(true),
            Err(KError::NoEntry) => Ok(false),
            Err(e) => Err(map_err(e)),
        }
    }

    /// Grava, lê e apaga uma credencial de teste com valor aleatório.
    pub fn probe(&self) -> VaultStatus {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let user = format!("probe:{}-{nonce}", std::process::id());
        let value = format!("mf-probe-{nonce:x}");
        let run = || -> Result<(), VaultError> {
            let e = self.entry(&user)?;
            e.set_password(&value).map_err(map_err)?;
            let back = e.get_password().map_err(map_err);
            let del = e.delete_credential().map_err(map_err);
            if back? != value {
                return Err(VaultError::Platform);
            }
            del
        };
        match run() {
            Ok(()) => VaultStatus {
                backend: Some(self.backend),
                available: true,
                error: None,
            },
            Err(e) => VaultStatus {
                backend: Some(self.backend),
                available: false,
                error: Some(e),
            },
        }
    }
}

/// Estado quando nem o cofre nativo pôde ser criado.
pub fn unavailable_status(error: VaultError) -> VaultStatus {
    VaultStatus {
        backend: None,
        available: false,
        error: Some(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACC: &str = "6f1c2a4e-8b3d-4c5e-9f70-112233445566";

    #[test]
    fn refs_only_accept_uuids() {
        assert!(SecretRef::new(ACC, SecretKind::Password).is_ok());
        for bad in [
            "",
            "a@b.com",
            "../x",
            "6f1c2a4e8b3d4c5e9f70112233445566",
            "6f1c2a4e-8b3d-4c5e-9f70-11223344556z",
        ] {
            assert_eq!(
                SecretRef::new(bad, SecretKind::Password),
                Err(VaultError::Invalid),
                "{bad}"
            );
        }
    }

    #[test]
    fn memory_roundtrip() {
        let v = Vault::memory();
        let r = SecretRef::new(ACC, SecretKind::Password).unwrap();
        assert_eq!(v.get(&r), Ok(None));
        v.set(&r, "s3nh4").unwrap();
        assert_eq!(v.get(&r).unwrap().as_deref(), Some("s3nh4"));
        assert_eq!(v.delete(&r), Ok(true));
        assert_eq!(v.delete(&r), Ok(false));
        assert_eq!(v.set(&r, ""), Err(VaultError::Invalid));
        assert_eq!(
            v.set(&r, &"x".repeat(MAX_SECRET_BYTES + 1)),
            Err(VaultError::Invalid)
        );
        assert!(v.probe().available);
    }

    #[test]
    fn errors_never_contain_secrets() {
        let msg = VaultError::Platform.to_string() + VaultError::Locked.code();
        assert!(!msg.contains("s3nh4"));
    }
}
