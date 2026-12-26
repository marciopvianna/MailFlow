//! Aviso de versão nova (ADR 0028): lê a lista pública de versões no GitHub.
//! Nada é baixado nem instalado.

use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const RELEASES: &str = "https://api.github.com/repos/marciopvianna/MailFlow/releases?per_page=10";
/// Página que o app abre; o endereço nunca vem da resposta.
pub const RELEASES_PAGE: &str = "https://github.com/marciopvianna/MailFlow/releases";
const MAX_BODY: u64 = 1024 * 1024;

/// O GitHub não respondeu, ou respondeu algo que não é uma lista de versões.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unavailable;

/// "v0.2.0" ou "0.2.0" → (0, 2, 0). Outros formatos são ignorados.
fn parse(tag: &str) -> Option<(u32, u32, u32)> {
    let mut it = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let v = (
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    );
    it.next().is_none().then_some(v)
}

fn newest(json: &str) -> Option<(u32, u32, u32)> {
    let list: serde_json::Value = serde_json::from_str(json).ok()?;
    list.as_array()?
        .iter()
        .filter(|r| r["draft"] != true)
        .filter_map(|r| parse(r["tag_name"].as_str()?))
        .max()
}

/// Versão publicada mais nova que `current`; `Ok(None)` = já é a última.
pub fn check(current: &str) -> Result<Option<String>, Unavailable> {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(crate::tls::provider())
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(20)))
        // Sem versão nem sistema: a consulta não identifica a instalação.
        .user_agent("MailFlow")
        .build()
        .into();
    let mut resp = agent.get(RELEASES).call().map_err(|_| Unavailable)?;
    let body = resp
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_string()
        .map_err(|_| Unavailable)?;
    let (last, here) = (
        newest(&body).ok_or(Unavailable)?,
        parse(current).ok_or(Unavailable)?,
    );
    Ok((last > here).then(|| format!("{}.{}.{}", last.0, last.1, last.2)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_ignores_drafts_and_odd_tags_and_compares_numbers() {
        let json = r#"[{"tag_name":"v0.9.0","draft":false},{"tag_name":"v0.10.1","draft":false},
            {"tag_name":"v9.0.0","draft":true},{"tag_name":"nightly"},{"tag_name":"v1.0.0-beta"},{}]"#;
        assert_eq!(newest(json), Some((0, 10, 1)));
        assert_eq!(newest("[]"), None);
        assert_eq!(newest(r#"{"message":"rate limit"}"#), None);
    }

    /// Consulta o GitHub de verdade: `cargo test -p mailflow-mail update -- --ignored`.
    #[test]
    #[ignore = "usa a internet"]
    fn reads_the_public_list() {
        assert!(check("0.0.1").unwrap().is_some());
        assert_eq!(check("999.0.0"), Ok(None));
    }
}
