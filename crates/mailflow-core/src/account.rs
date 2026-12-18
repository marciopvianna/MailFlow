//! Contas de e-mail reais (Fase 2). Ver docs/MAIL_PROTOCOLS.md.
//!
//! A identidade da conta é um UUID gerado localmente, nunca o endereço
//! digitado. Senhas não aparecem aqui: ficam só no cofre do SO.

use serde::{Deserialize, Serialize};

use crate::CoreError;

pub const MAX_HOST_LEN: usize = 253;
pub const MAX_USER_LEN: usize = 320;
pub const MAX_NAME_LEN: usize = 80;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IncomingProtocol {
    Imap,
    Pop3,
}

/// Segurança do transporte. Não existe opção sem TLS (spec §5).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Security {
    /// TLS desde a conexão (IMAPS 993, POP3S 995, SMTPS 465).
    Tls,
    /// Conexão em texto e STARTTLS/STLS obrigatório antes de autenticar (143, 110, 587).
    StartTls,
}

/// Em quem confiar no certificado do servidor.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TlsTrust {
    /// Repositório de certificados do SO, com verificação de nome.
    #[default]
    Platform,
    /// Somente o certificado com este SHA-256 (hex minúsculo). Exige
    /// confirmação explícita do usuário; usado também nos testes locais.
    Pinned { sha256: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub username: String,
    #[serde(default)]
    pub trust: TlsTrust,
}

/// Cópia da mensagem enviada na pasta Enviados do servidor (só IMAP).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SentCopy {
    /// O provedor já guarda sozinho (ex.: Gmail): não fazer APPEND.
    ServerSaves,
    /// Fazer APPEND na pasta \Sent depois do envio aceito.
    Append,
    /// Não guardar cópia no servidor (só o `.eml` local).
    None,
}

/// Configuração completa, como a UI envia ao criar ou editar a conta.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccountSettings {
    pub display_name: String,
    pub email: String,
    pub incoming_protocol: IncomingProtocol,
    pub incoming: ServerConfig,
    pub smtp: ServerConfig,
    pub sent_copy: SentCopy,
}

/// Conta como aparece para a UI (sem segredos).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MailAccount {
    pub id: String,
    pub settings: AccountSettings,
    pub enabled: bool,
    pub created_at: i64,
}

fn bad(what: &str) -> CoreError {
    CoreError::InvalidInput(what.into())
}

fn valid_host(h: &str) -> bool {
    !h.is_empty()
        && h.len() <= MAX_HOST_LEN
        && h.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

/// Validação mínima de endereço: local@domínio, sem espaços nem controles.
pub fn valid_email(e: &str) -> bool {
    let Some((local, domain)) = e.rsplit_once('@') else {
        return false;
    };
    !local.is_empty()
        && local.len() <= 64
        && e.len() <= MAX_USER_LEN
        && !e
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '<' || c == '>')
        && valid_host(domain)
        && domain.contains('.')
}

impl ServerConfig {
    pub fn validate(&self) -> Result<ServerConfig, CoreError> {
        let host = self.host.trim().trim_end_matches('.').to_ascii_lowercase();
        if !valid_host(&host) {
            return Err(bad("servidor"));
        }
        if self.port == 0 {
            return Err(bad("porta"));
        }
        let username = self.username.trim().to_string();
        if username.is_empty()
            || username.len() > MAX_USER_LEN
            || username.chars().any(char::is_control)
        {
            return Err(bad("usuário"));
        }
        if let TlsTrust::Pinned { sha256 } = &self.trust
            && (sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(bad("impressão digital do certificado"));
        }
        Ok(ServerConfig {
            host,
            port: self.port,
            security: self.security,
            username,
            trust: match &self.trust {
                TlsTrust::Pinned { sha256 } => TlsTrust::Pinned {
                    sha256: sha256.to_ascii_lowercase(),
                },
                t => t.clone(),
            },
        })
    }
}

impl AccountSettings {
    /// Normaliza e valida; devolve a versão normalizada.
    pub fn validate(&self) -> Result<AccountSettings, CoreError> {
        let display_name = self.display_name.trim().to_string();
        if display_name.chars().count() > MAX_NAME_LEN || display_name.chars().any(char::is_control)
        {
            return Err(bad("nome"));
        }
        let email = self.email.trim().to_string();
        if !valid_email(&email) {
            return Err(bad("endereço de e-mail"));
        }
        let sent_copy = if self.incoming_protocol == IncomingProtocol::Pop3 {
            // POP3 não tem pastas no servidor.
            SentCopy::None
        } else {
            self.sent_copy
        };
        Ok(AccountSettings {
            display_name,
            email,
            incoming_protocol: self.incoming_protocol,
            incoming: self.incoming.validate()?,
            smtp: self.smtp.validate()?,
            sent_copy,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(host: &str) -> ServerConfig {
        ServerConfig {
            host: host.into(),
            port: 993,
            security: Security::Tls,
            username: "teste@example.org".into(),
            trust: TlsTrust::Platform,
        }
    }

    fn settings() -> AccountSettings {
        AccountSettings {
            display_name: " Teste ".into(),
            email: "teste@example.org".into(),
            incoming_protocol: IncomingProtocol::Imap,
            incoming: server("IMAP.Example.org."),
            smtp: server("smtp.example.org"),
            sent_copy: SentCopy::Append,
        }
    }

    #[test]
    fn normalizes_valid_settings() {
        let s = settings().validate().unwrap();
        assert_eq!(s.display_name, "Teste");
        assert_eq!(s.incoming.host, "imap.example.org");
    }

    #[test]
    fn rejects_bad_hosts_emails_and_pins() {
        for h in ["", "a b.org", "-x.org", "x..org", "http://x.org", "x.org/a"] {
            assert!(server(h).validate().is_err(), "{h}");
        }
        for e in ["", "a", "a@", "@x.org", "a@x", "a b@x.org", "<a@x.org>"] {
            let mut s = settings();
            s.email = e.into();
            assert!(s.validate().is_err(), "{e}");
        }
        let mut s = server("x.org");
        s.trust = TlsTrust::Pinned {
            sha256: "zz".into(),
        };
        assert!(s.validate().is_err());
        s.trust = TlsTrust::Pinned {
            sha256: "AB".repeat(32),
        };
        assert_eq!(
            s.validate().unwrap().trust,
            TlsTrust::Pinned {
                sha256: "ab".repeat(32)
            }
        );
    }

    #[test]
    fn pop3_never_appends_sent_copy() {
        let mut s = settings();
        s.incoming_protocol = IncomingProtocol::Pop3;
        assert_eq!(s.validate().unwrap().sent_copy, SentCopy::None);
    }
}
