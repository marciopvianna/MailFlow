//! Chamadas à API: token de acesso, novas tentativas e classificação de erros.

use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mailflow_backup::Fault;
use serde::{Deserialize, Serialize};
use ureq::http::Response;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body};

/// Endereços do Google. Trocados só nos testes, por um servidor simulado.
#[derive(Debug, Clone)]
pub struct Urls {
    pub auth: String,
    pub token: String,
    /// Origem da API, sem barra no fim.
    pub api: String,
}

impl Default for Urls {
    fn default() -> Self {
        Urls {
            auth: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            api: "https://www.googleapis.com".into(),
        }
    }
}

/// Credencial do app no Google, do tipo "App para computador".
#[derive(Clone, Serialize, Deserialize)]
pub struct Client {
    pub(crate) client_id: String,
    pub(crate) client_secret: String,
}

impl Client {
    /// Lê o JSON baixado do Google Cloud. `None` = outro arquivo ou outro tipo
    /// de credencial.
    pub fn from_google_file(text: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct File {
            installed: Client,
        }
        let c = serde_json::from_str::<File>(text).ok()?.installed;
        let ok = c.client_id.ends_with(".apps.googleusercontent.com")
            && c.client_id.len() < 256
            && !c.client_secret.is_empty()
            && c.client_secret.len() < 256;
        ok.then_some(c)
    }

    /// Para o cofre do sistema.
    pub fn to_secret(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn from_secret(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

/// Acesso a uma conta do Drive. O token de acesso só fica na memória.
pub struct Session {
    pub(crate) urls: Urls,
    pub(crate) agent: Agent,
    client: Client,
    refresh: String,
    access: Mutex<Option<(String, Instant)>>,
    cancel: Arc<AtomicBool>,
    /// Primeira espera entre tentativas; dobra a cada falha seguida.
    pub(crate) wait: Duration,
}

const TRIES: u32 = 7;
const MAX_WAIT: Duration = Duration::from_secs(32);
const MAX_JSON: u64 = 16 * 1024 * 1024;

pub(crate) fn agent(urls: &Urls) -> Agent {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(provider)
        .build();
    Agent::config_builder()
        .tls_config(tls)
        .https_only(urls.api.starts_with("https://"))
        // 308 aqui quer dizer "continue o envio", e o token não segue desvios.
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .timeout_per_write(Some(Duration::from_secs(60)))
        .user_agent("MailFlow")
        .build()
        .into()
}

pub(crate) type Reply = Result<Response<Body>, ureq::Error>;

/// O que fazer com uma resposta.
pub(crate) enum Verdict {
    Use(Response<Body>),
    /// Vale tentar de novo.
    Again(io::Error),
    Renew,
    Stop(io::Error),
}

pub(crate) fn json<T: serde::de::DeserializeOwned>(r: Response<Body>) -> io::Result<T> {
    let mut v = Vec::new();
    r.into_body()
        .into_reader()
        .take(MAX_JSON)
        .read_to_end(&mut v)
        .map_err(|_| Fault::Offline)?;
    serde_json::from_slice(&v).map_err(|_| io::ErrorKind::InvalidData.into())
}

#[derive(Deserialize, Default)]
struct ApiErrors {
    error: ApiError,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct ApiError {
    errors: Vec<Reason>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Reason {
    reason: String,
}

pub(crate) fn judge(r: Reply) -> Verdict {
    let r = match r {
        Ok(r) => r,
        Err(_) => return Verdict::Again(Fault::Offline.into()),
    };
    match r.status().as_u16() {
        200..=299 | 308 | 404 | 410 => Verdict::Use(r),
        401 => Verdict::Renew,
        403 => {
            let reason = json::<ApiErrors>(r)
                .ok()
                .and_then(|e| e.error.errors.into_iter().next())
                .map(|e| e.reason)
                .unwrap_or_default();
            match reason.as_str() {
                "storageQuotaExceeded" => Verdict::Stop(io::ErrorKind::QuotaExceeded.into()),
                "accessNotConfigured" => Verdict::Stop(Fault::ApiDisabled.into()),
                "insufficientPermissions" => Verdict::Stop(Fault::SignIn.into()),
                "rateLimitExceeded" | "userRateLimitExceeded" => {
                    Verdict::Again(io::ErrorKind::ResourceBusy.into())
                }
                _ => Verdict::Stop(io::ErrorKind::PermissionDenied.into()),
            }
        }
        408 | 429 | 500..=599 => Verdict::Again(io::ErrorKind::ResourceBusy.into()),
        _ => Verdict::Stop(io::ErrorKind::InvalidData.into()),
    }
}

/// Conta falhas seguidas e espera cada vez mais, com variação.
pub(crate) struct Patience<'a> {
    s: &'a Session,
    failures: u32,
}

impl Patience<'_> {
    pub fn reset(&mut self) {
        self.failures = 0;
    }

    pub fn wait(&mut self, e: io::Error) -> io::Result<()> {
        self.failures += 1;
        if self.failures >= TRIES {
            return Err(e);
        }
        let base = (self.s.wait * 2u32.pow(self.failures - 1)).min(MAX_WAIT);
        let jitter = base.mul_f64(f64::from(uuid::Uuid::new_v4().as_bytes()[0]) / 512.0);
        let end = Instant::now() + base + jitter;
        while Instant::now() < end {
            self.s.check()?;
            std::thread::sleep((end - Instant::now()).min(Duration::from_millis(100)));
        }
        Ok(())
    }
}

impl Session {
    pub fn new(urls: Urls, client: Client, refresh: String, cancel: Arc<AtomicBool>) -> Self {
        Session {
            agent: agent(&urls),
            urls,
            client,
            refresh,
            access: Mutex::new(None),
            cancel,
            wait: Duration::from_secs(1),
        }
    }

    /// Espera menor entre tentativas, para os testes.
    pub fn with_wait(mut self, wait: Duration) -> Self {
        self.wait = wait;
        self
    }

    pub(crate) fn check(&self) -> io::Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(Fault::Cancelled.into())
        } else {
            Ok(())
        }
    }

    pub(crate) fn patience(&self) -> Patience<'_> {
        Patience {
            s: self,
            failures: 0,
        }
    }

    pub(crate) fn forget_token(&self) {
        if let Ok(mut g) = self.access.lock() {
            *g = None;
        }
    }

    /// Token de acesso válido, renovado quando falta pouco.
    pub(crate) fn token(&self) -> io::Result<String> {
        let mut g = self.access.lock().map_err(|_| io::ErrorKind::Other)?;
        if let Some((t, until)) = g.as_ref()
            && Instant::now() < *until
        {
            return Ok(t.clone());
        }
        #[derive(Deserialize)]
        struct Fresh {
            access_token: String,
            expires_in: u64,
        }
        #[derive(Deserialize)]
        struct Refused {
            error: String,
        }
        let mut patience = self.patience();
        loop {
            self.check()?;
            let r = self.agent.post(&self.urls.token).send_form([
                ("client_id", self.client.client_id.as_str()),
                ("client_secret", self.client.client_secret.as_str()),
                ("refresh_token", self.refresh.as_str()),
                ("grant_type", "refresh_token"),
            ]);
            match r {
                Ok(r) if r.status().is_success() => {
                    let f: Fresh = json(r)?;
                    let life = Duration::from_secs(f.expires_in.clamp(1, 86_400));
                    let until = Instant::now() + life.saturating_sub(Duration::from_secs(60));
                    *g = Some((f.access_token.clone(), until));
                    return Ok(f.access_token);
                }
                Ok(r) if r.status().as_u16() == 429 || r.status().is_server_error() => {
                    patience.wait(io::ErrorKind::ResourceBusy.into())?;
                }
                // Expirado, retirado pelo usuário ou credencial apagada.
                Ok(r) => {
                    let _ = json::<Refused>(r).map(|r| r.error);
                    return Err(Fault::SignIn.into());
                }
                Err(_) => patience.wait(Fault::Offline.into())?,
            }
        }
    }

    /// Repete uma chamada até valer. 404 e 410 voltam para quem chamou.
    pub(crate) fn call(
        &self,
        make: &mut dyn FnMut(&Agent, &str) -> Reply,
    ) -> io::Result<Response<Body>> {
        let mut patience = self.patience();
        let mut renewed = false;
        loop {
            self.check()?;
            let bearer = format!("Bearer {}", self.token()?);
            match judge(make(&self.agent, &bearer)) {
                Verdict::Use(r) => return Ok(r),
                Verdict::Stop(e) => return Err(e),
                Verdict::Again(e) => patience.wait(e)?,
                Verdict::Renew if renewed => return Err(Fault::SignIn.into()),
                Verdict::Renew => {
                    renewed = true;
                    self.forget_token();
                }
            }
        }
    }

    /// (endereço da conta, bytes livres). Livre ausente = sem limite.
    pub fn about(&self) -> io::Result<(String, Option<u64>)> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct About {
            user: User,
            #[serde(default)]
            storage_quota: Quota,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct User {
            #[serde(default)]
            email_address: String,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Quota {
            limit: Option<String>,
            usage: Option<String>,
        }
        let url = format!("{}/drive/v3/about", self.urls.api);
        let a: About = json(self.call(&mut |agent, bearer| {
            agent
                .get(&url)
                .query("fields", "user(emailAddress),storageQuota(limit,usage)")
                .header("Authorization", bearer)
                .call()
        })?)?;
        let num = |s: Option<String>| s.and_then(|s| s.parse::<u64>().ok());
        let used = num(a.storage_quota.usage).unwrap_or(0);
        let free = num(a.storage_quota.limit).map(|l| l.saturating_sub(used));
        Ok((a.user.email_address, free))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_desktop_credentials_are_accepted() {
        let ok = r#"{"installed":{"client_id":"1-a.apps.googleusercontent.com","project_id":"p","client_secret":"s"}}"#;
        let c = Client::from_google_file(ok).unwrap();
        assert_eq!(
            Client::from_secret(&c.to_secret()).unwrap().client_id,
            c.client_id
        );
        for bad in [
            r#"{"web":{"client_id":"1-a.apps.googleusercontent.com","client_secret":"s"}}"#,
            r#"{"installed":{"client_id":"outro","client_secret":"s"}}"#,
            r#"{"type":"service_account"}"#,
            "",
        ] {
            assert!(Client::from_google_file(bad).is_none(), "{bad}");
        }
    }
}
