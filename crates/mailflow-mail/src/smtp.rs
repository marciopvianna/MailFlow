//! Envio SMTP (mail-send sobre rustls) com classificação honesta do resultado.
//!
//! SMTP não confirma entrega, só aceitação pelo servidor de envio. Regras:
//! - erro antes da resposta 354 ao DATA: [`SendOutcome::Failed`] (a mensagem
//!   não chegou a ser transmitida; pode tentar de novo);
//! - resposta 4xx/5xx explícita depois do ponto final: `Failed`;
//! - qualquer outra falha depois do 354 (queda, tempo esgotado, resposta
//!   ilegível): [`SendOutcome::Uncertain`]. O servidor pode ter aceitado; nunca
//!   reenviar automaticamente.

use std::time::Duration;

use mail_send::smtp::message::Parameters;
use mail_send::{Credentials, SmtpClient, SmtpClientBuilder};
use mailflow_core::account::{Security, ServerConfig, valid_email};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::{MAX_MESSAGE_BYTES, MailError, tls};

pub const SMTP_TIMEOUT: Duration = Duration::from_secs(60);
/// Nome anunciado no EHLO. Não usar o nome da máquina: ele iria para o
/// cabeçalho `Received` de toda mensagem enviada.
const HELO_NAME: &str = "[127.0.0.1]";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envelope {
    pub from: String,
    pub to: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Connect,
    MailFrom,
    RcptTo,
    Data,
    Message,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    /// O servidor respondeu 2xx ao fim do DATA.
    Accepted,
    /// Não foi aceito. `permanent` = 5xx (repetir igual não adianta).
    /// `recipient` = índice do destinatário recusado, se for o caso.
    Failed {
        stage: Stage,
        code: Option<u16>,
        permanent: bool,
        recipient: Option<usize>,
        error: Option<MailError>,
    },
    /// Pode ter sido aceito. Exige decisão do usuário.
    Uncertain { error: MailError },
}

impl SendOutcome {
    fn failed(stage: Stage, code: Option<u16>) -> SendOutcome {
        SendOutcome::fail(stage, code, None, None)
    }

    fn fail(
        stage: Stage,
        code: Option<u16>,
        recipient: Option<usize>,
        error: Option<MailError>,
    ) -> SendOutcome {
        SendOutcome::Failed {
            stage,
            code,
            permanent: code.is_some_and(|c| c >= 500),
            recipient,
            error,
        }
    }

    fn connect_failed(code: Option<u16>, error: MailError, permanent: bool) -> SendOutcome {
        SendOutcome::Failed {
            stage: Stage::Connect,
            code,
            permanent,
            recipient: None,
            error: Some(error),
        }
    }
}

fn smtp_err(e: mail_send::Error) -> MailError {
    use mail_send::Error as E;
    match e {
        E::Io(io) => MailError::io(io),
        E::Tls(t) => match *t {
            rustls::Error::InvalidCertificate(_) => MailError::Certificate,
            _ => MailError::Tls,
        },
        E::Timeout => MailError::Timeout,
        E::Auth(_) | E::AuthenticationFailed(_) => MailError::Auth,
        E::UnsupportedAuthMechanism => MailError::Protocol("smtp: sem mecanismo de autenticação"),
        E::MissingStartTls => MailError::StartTlsUnavailable,
        E::InvalidTLSName => MailError::InvalidConfig("servidor"),
        E::UnparseableReply => MailError::ConnectionLost,
        _ => MailError::Protocol("smtp"),
    }
}

fn reply_code(e: &mail_send::Error) -> Option<u16> {
    match e {
        mail_send::Error::UnexpectedReply(r) | mail_send::Error::AuthenticationFailed(r) => {
            Some(r.code)
        }
        _ => None,
    }
}

pub fn validate_envelope(env: &Envelope, raw: &[u8]) -> Result<(), MailError> {
    if !valid_email(&env.from) {
        return Err(MailError::InvalidConfig("remetente"));
    }
    if env.to.is_empty() || env.to.len() > 500 || !env.to.iter().all(|a| valid_email(a)) {
        return Err(MailError::InvalidConfig("destinatários"));
    }
    if raw.is_empty() {
        return Err(MailError::InvalidConfig("mensagem vazia"));
    }
    if raw.len() > MAX_MESSAGE_BYTES {
        return Err(MailError::TooLarge);
    }
    Ok(())
}

/// Transmite uma mensagem numa sessão já autenticada.
pub async fn deliver<T: AsyncRead + AsyncWrite + Unpin>(
    client: &mut SmtpClient<T>,
    env: &Envelope,
    raw: &[u8],
) -> SendOutcome {
    let none = Parameters::default();
    if let Err(e) = client.mail_from(&env.from, &none).await {
        let code = reply_code(&e);
        let error = code.is_none().then(|| smtp_err(e));
        return SendOutcome::fail(Stage::MailFrom, code, None, error);
    }
    for (i, rcpt) in env.to.iter().enumerate() {
        if let Err(e) = client.rcpt_to(rcpt, &none).await {
            let code = reply_code(&e);
            let error = code.is_none().then(|| smtp_err(e));
            let _ = client.rset().await;
            return SendOutcome::fail(Stage::RcptTo, code, Some(i), error);
        }
    }
    match client.cmd(b"DATA\r\n").await {
        Ok(r) if r.code == 354 => {}
        Ok(r) => {
            let _ = client.rset().await;
            return SendOutcome::failed(Stage::Data, Some(r.code));
        }
        Err(e) => {
            // O corpo nunca foi enviado: não pode ter sido aceito.
            return SendOutcome::fail(Stage::Data, None, None, Some(smtp_err(e)));
        }
    }
    // Daqui em diante, qualquer falha sem resposta explícita é incerta.
    let timeout = client.timeout;
    // `write_message` sempre acrescenta CRLF antes do ponto: tirar o CRLF final
    // para os bytes transmitidos serem exatamente os do `.eml` guardado.
    let body = raw.strip_suffix(b"\r\n").unwrap_or(raw);
    let result = tokio::time::timeout(timeout, async {
        client
            .write_message(body)
            .await
            .map_err(mail_send::Error::Io)?;
        client.read().await
    })
    .await;
    match result {
        Err(_) => SendOutcome::Uncertain {
            error: MailError::Timeout,
        },
        Ok(Err(e)) => SendOutcome::Uncertain { error: smtp_err(e) },
        Ok(Ok(r)) if r.is_positive_completion() => SendOutcome::Accepted,
        Ok(Ok(r)) if (400..600).contains(&r.code) => {
            SendOutcome::failed(Stage::Message, Some(r.code))
        }
        Ok(Ok(_)) => SendOutcome::Uncertain {
            error: MailError::Protocol("smtp: resposta inesperada ao fim do DATA"),
        },
    }
}

fn builder<'a>(
    cfg: &'a ServerConfig,
    password: &'a str,
) -> Result<SmtpClientBuilder<&'a str>, MailError> {
    Ok(SmtpClientBuilder::new_with_tls_connector(
        cfg.host.as_str(),
        cfg.port,
        tls::connector(&cfg.trust)?,
    )
    .implicit_tls(cfg.security == Security::Tls)
    .helo_host(HELO_NAME)
    .timeout(SMTP_TIMEOUT)
    .credentials(Credentials::new(cfg.username.as_str(), password)))
}

/// Conecta, autentica e encerra. Para o botão "testar conexão".
pub async fn check(cfg: &ServerConfig, password: &str) -> Result<(), MailError> {
    let client = builder(cfg, password)?.connect().await.map_err(smtp_err)?;
    let _ = tokio::time::timeout(Duration::from_secs(5), client.quit()).await;
    Ok(())
}

/// Conecta, autentica e envia uma mensagem.
pub async fn send(cfg: &ServerConfig, password: &str, env: &Envelope, raw: &[u8]) -> SendOutcome {
    if let Err(e) = validate_envelope(env, raw) {
        return SendOutcome::connect_failed(None, e, true);
    }
    let b = match builder(cfg, password) {
        Ok(b) => b,
        Err(e) => {
            return SendOutcome::connect_failed(None, e, true);
        }
    };
    let mut client = match b.connect().await {
        Ok(c) => c,
        Err(e) => {
            let code = reply_code(&e);
            let err = smtp_err(e);
            let permanent = matches!(
                err,
                MailError::Auth | MailError::Certificate | MailError::StartTlsUnavailable
            );
            return SendOutcome::connect_failed(code, err, permanent);
        }
    };
    let outcome = deliver(&mut client, env, raw).await;
    let _ = tokio::time::timeout(Duration::from_secs(5), client.quit()).await;
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};

    fn env() -> Envelope {
        Envelope {
            from: "a@example.org".into(),
            to: vec!["b@example.org".into(), "c@example.org".into()],
        }
    }

    /// Servidor de mentira: lê uma linha por comando e responde com o roteiro.
    /// `None` no roteiro = fechar a conexão naquele ponto.
    async fn fake_server(mut s: DuplexStream, script: Vec<Option<&'static str>>) -> Vec<u8> {
        let mut seen = Vec::new();
        let mut in_data = false;
        for reply in script {
            // Lê até o fim do comando (ou do corpo, depois do 354).
            loop {
                let mut b = [0u8; 1];
                if s.read(&mut b).await.unwrap_or(0) == 0 {
                    return seen;
                }
                seen.push(b[0]);
                let end: &[u8] = if in_data { b"\r\n.\r\n" } else { b"\r\n" };
                if seen.ends_with(end) {
                    break;
                }
            }
            match reply {
                Some(r) => {
                    in_data = r.starts_with("354");
                    s.write_all(r.as_bytes()).await.unwrap();
                }
                None => return seen,
            }
        }
        seen
    }

    async fn run(script: Vec<Option<&'static str>>, raw: &'static [u8]) -> (SendOutcome, String) {
        let (a, b) = duplex(1 << 16);
        let srv = tokio::spawn(fake_server(b, script));
        let mut client = SmtpClient {
            stream: a,
            timeout: Duration::from_secs(2),
        };
        let out = deliver(&mut client, &env(), raw).await;
        drop(client);
        let seen = srv.await.unwrap();
        (out, String::from_utf8_lossy(&seen).into_owned())
    }

    const OK: Option<&str> = Some("250 ok\r\n");

    #[tokio::test]
    async fn accepted_after_final_dot() {
        let (out, seen) = run(
            vec![OK, OK, OK, Some("354 go\r\n"), Some("250 queued\r\n")],
            b"Subject: t\r\n\r\n.ponto\r\n",
        )
        .await;
        assert_eq!(out, SendOutcome::Accepted);
        assert!(
            seen.ends_with("DATA\r\nSubject: t\r\n\r\n..ponto\r\n.\r\n"),
            "dot-stuffing sem linha extra: {seen:?}"
        );
    }

    #[tokio::test]
    async fn drop_after_dot_is_uncertain() {
        let (out, _) = run(vec![OK, OK, OK, Some("354 go\r\n"), None], b"x\r\n").await;
        assert!(matches!(out, SendOutcome::Uncertain { .. }), "{out:?}");
    }

    #[tokio::test]
    async fn drop_before_354_is_failed() {
        let (out, _) = run(vec![OK, OK, OK, None], b"x\r\n").await;
        assert!(
            matches!(
                out,
                SendOutcome::Failed {
                    stage: Stage::Data,
                    permanent: false,
                    ..
                }
            ),
            "{out:?}"
        );
    }

    #[tokio::test]
    async fn explicit_reject_after_dot_is_failed() {
        let (out, _) = run(
            vec![OK, OK, OK, Some("354 go\r\n"), Some("554 spam\r\n")],
            b"x\r\n",
        )
        .await;
        assert_eq!(out, SendOutcome::failed(Stage::Message, Some(554)));
    }

    #[tokio::test]
    async fn rejected_recipient_reports_index() {
        let (out, _) = run(vec![OK, OK, Some("550 no such user\r\n"), OK], b"x\r\n").await;
        assert!(
            matches!(
                out,
                SendOutcome::Failed {
                    stage: Stage::RcptTo,
                    code: Some(550),
                    permanent: true,
                    recipient: Some(1),
                    ..
                }
            ),
            "{out:?}"
        );
    }

    #[tokio::test]
    async fn timeout_after_dot_is_uncertain() {
        let (a, b) = duplex(1 << 16);
        // Servidor que aceita tudo até o 354 e depois fica mudo.
        let srv = tokio::spawn(async move {
            let mut s = b;
            let _ = fake_server_hold(&mut s).await;
        });
        let mut client = SmtpClient {
            stream: a,
            timeout: Duration::from_millis(300),
        };
        let out = deliver(&mut client, &env(), b"x\r\n").await;
        assert_eq!(
            out,
            SendOutcome::Uncertain {
                error: MailError::Timeout
            }
        );
        srv.abort();
    }

    async fn fake_server_hold(s: &mut DuplexStream) -> std::io::Result<()> {
        for r in ["250 ok\r\n", "250 ok\r\n", "250 ok\r\n", "354 go\r\n"] {
            let mut line = Vec::new();
            while !line.ends_with(b"\r\n") {
                let mut b = [0u8; 1];
                s.read_exact(&mut b).await?;
                line.push(b[0]);
            }
            s.write_all(r.as_bytes()).await?;
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
        Ok(())
    }

    #[test]
    fn envelope_validation() {
        assert!(validate_envelope(&env(), b"x").is_ok());
        let mut e = env();
        e.to.push("x@y.org>\r\nRCPT TO:<z@w.org".into());
        assert!(validate_envelope(&e, b"x").is_err());
        let mut e = env();
        e.to.clear();
        assert!(validate_envelope(&e, b"x").is_err());
        assert!(validate_envelope(&env(), b"").is_err());
    }
}
