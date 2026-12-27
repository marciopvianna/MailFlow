//! Login no navegador do sistema (OAuth 2.0 para apps instalados, com PKCE).
//!
//! Exceção aprovada à regra de não ter servidor HTTP local (ADR 0021): uma
//! escuta em 127.0.0.1, em porta sorteada, que atende só a volta do Google e
//! fecha ao recebê-la, ao cancelar ou após cinco minutos.

use mailflow_core::lang::tr;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::api::{Client, Urls, agent, json};

pub const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
pub const TIME_LIMIT: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LoginError {
    #[error("cancelado")]
    Cancelled,
    #[error("o login não foi concluído a tempo")]
    Timeout,
    #[error("a permissão não foi dada")]
    Denied,
    #[error("sem conexão com o Google")]
    Offline,
    #[error("o Google recusou a credencial")]
    Rejected,
    #[error("não foi possível esperar a volta do navegador")]
    Local,
}

/// Só o token que se guarda; o de acesso é pedido quando precisar.
pub struct Tokens {
    pub refresh: String,
}

pub struct Login {
    listener: TcpListener,
    redirect: String,
    state: String,
    verifier: String,
    client: Client,
    urls: Urls,
}

/// 244 bits aleatórios do sistema, em 64 letras e números.
fn random() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

const PAGE: &str = "<!doctype html><html lang=\"@L@\"><meta charset=\"utf-8\"><title>MailFlow</title><body style=\"font:18px system-ui;margin:15vh auto;max-width:26em;padding:0 1em\"><h1 style=\"font-size:24px\">@T@</h1><p>@P@</p></body></html>";

fn reply(s: &mut TcpStream, status: &str, title: &str) {
    let body = PAGE
        .replace("@L@", tr("pt-BR", "en", "es"))
        .replace("@T@", title)
        .replace(
            "@P@",
            tr(
                "Você já pode fechar esta aba e voltar ao MailFlow.",
                "You can close this tab and go back to MailFlow.",
                "Ya puedes cerrar esta pestaña y volver a MailFlow.",
            ),
        );
    let _ = write!(
        s,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = s.flush();
}

/// Primeira linha do pedido, com tamanho e tempo limitados.
fn request_target(s: &mut TcpStream) -> Option<String> {
    s.set_nonblocking(false).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(500))).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(5))).ok()?;
    let until = Instant::now() + Duration::from_secs(5);
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        if buf.len() > 16 * 1024 || Instant::now() > until {
            return None;
        }
        match s.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(_) => return None,
        }
    }
    let line = buf.split(|b| *b == b'\r').next()?;
    let line = std::str::from_utf8(line).ok()?;
    let target = line.strip_prefix("GET ")?.split(' ').next()?;
    Some(target.to_string())
}

enum Back {
    Code(String),
    Denied,
    NotOurs,
}

fn read_back(target: &str, state: &str) -> Back {
    let Some(query) = target.strip_prefix("/?") else {
        return Back::NotOurs;
    };
    let get = |k: &str| {
        query
            .split('&')
            .filter_map(|p| p.split_once('='))
            .find(|(n, _)| *n == k)
            .and_then(|(_, v)| decode(v))
    };
    // Sem o nosso `state`, o pedido veio de outro programa ou página.
    if get("state").as_deref() != Some(state) {
        return Back::NotOurs;
    }
    match get("code") {
        Some(c) if !c.is_empty() && c.len() < 2048 => Back::Code(c),
        _ => Back::Denied,
    }
}

impl Login {
    /// Abre a escuta e devolve o endereço para abrir no navegador.
    pub fn begin(urls: Urls, client: Client) -> Result<(Login, String), LoginError> {
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| LoginError::Local)?;
        listener
            .set_nonblocking(true)
            .map_err(|_| LoginError::Local)?;
        let port = listener.local_addr().map_err(|_| LoginError::Local)?.port();
        let l = Login {
            listener,
            redirect: format!("http://127.0.0.1:{port}"),
            state: random(),
            verifier: random(),
            client,
            urls,
        };
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(l.verifier.as_bytes()));
        let query: Vec<String> = [
            ("client_id", l.client.client_id.as_str()),
            ("redirect_uri", &l.redirect),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", &l.state),
            ("access_type", "offline"),
            ("prompt", "consent"),
        ]
        .iter()
        .map(|(k, v)| format!("{k}={}", encode(v)))
        .collect();
        let url = format!("{}?{}", l.urls.auth, query.join("&"));
        Ok((l, url))
    }

    /// Espera a volta do navegador, fecha a escuta e troca o código pelo token.
    pub fn finish(self, cancel: &AtomicBool, limit: Duration) -> Result<Tokens, LoginError> {
        let code = self.wait_code(cancel, limit)?;
        let Login {
            listener,
            redirect,
            verifier,
            client,
            urls,
            ..
        } = self;
        drop(listener);

        #[derive(Deserialize)]
        struct Granted {
            refresh_token: Option<String>,
            #[serde(default)]
            scope: String,
        }
        let r = agent(&urls)
            .post(&urls.token)
            .send_form([
                ("client_id", client.client_id.as_str()),
                ("client_secret", client.client_secret.as_str()),
                ("code", code.as_str()),
                ("code_verifier", verifier.as_str()),
                ("grant_type", "authorization_code"),
                ("redirect_uri", redirect.as_str()),
            ])
            .map_err(|_| LoginError::Offline)?;
        if r.status().is_server_error() {
            return Err(LoginError::Offline);
        }
        if !r.status().is_success() {
            return Err(LoginError::Rejected);
        }
        let g: Granted = json(r).map_err(|_| LoginError::Rejected)?;
        // O usuário pode concluir o login sem marcar a permissão do Drive.
        if !g.scope.split(' ').any(|s| s == SCOPE) {
            return Err(LoginError::Denied);
        }
        let refresh = g.refresh_token.ok_or(LoginError::Rejected)?;
        Ok(Tokens { refresh })
    }

    fn wait_code(&self, cancel: &AtomicBool, limit: Duration) -> Result<String, LoginError> {
        let until = Instant::now() + limit;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(LoginError::Cancelled);
            }
            if Instant::now() > until {
                return Err(LoginError::Timeout);
            }
            let mut s = match self.listener.accept() {
                Ok((s, _)) => s,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                Err(_) => return Err(LoginError::Local),
            };
            let Some(target) = request_target(&mut s) else {
                continue;
            };
            match read_back(&target, &self.state) {
                Back::Code(c) => {
                    reply(
                        &mut s,
                        "200 OK",
                        tr(
                            "Login recebido",
                            "Sign-in received",
                            "Inicio de sesión recibido",
                        ),
                    );
                    return Ok(c);
                }
                Back::Denied => {
                    reply(
                        &mut s,
                        "200 OK",
                        tr(
                            "A permissão não foi dada",
                            "Permission was not given",
                            "No se dio el permiso",
                        ),
                    );
                    return Err(LoginError::Denied);
                }
                Back::NotOurs => reply(
                    &mut s,
                    "404 Not Found",
                    tr("Nada aqui", "Nothing here", "Nada aquí"),
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_the_rfc_example() {
        // RFC 7636, apêndice B.
        let v = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            URL_SAFE_NO_PAD.encode(Sha256::digest(v)),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(random().len(), 64);
        assert_ne!(random(), random());
    }

    #[test]
    fn only_our_state_is_heard() {
        assert!(matches!(read_back("/?state=a&code=4%2Fx", "a"), Back::Code(c) if c == "4/x"));
        assert!(matches!(
            read_back("/?error=access_denied&state=a", "a"),
            Back::Denied
        ));
        for t in ["/?state=b&code=x", "/?code=x", "/favicon.ico", "/", "/?"] {
            assert!(matches!(read_back(t, "a"), Back::NotOurs), "{t}");
        }
    }
}
