//! Imagens externas de e-mail, carregadas **pelo backend** depois da
//! confirmação do usuário (Fase 3, ADR 0009 adendo). O WebView continua sem
//! rede: as imagens viram `data:` dentro do documento isolado.
//!
//! Defesas:
//! - só http/https, até 3 redirecionamentos, 10 s por imagem e 20 s no total;
//! - nada de rede local: o resolvedor descarta loopback, privados,
//!   link-local, CGNAT, multicast etc. (vale também para redirecionamentos);
//! - sem cookies, sem Referer, User-Agent genérico;
//! - só bitmaps reconhecidos pelos bytes (PNG, JPEG, GIF, WebP, BMP, ICO);
//!   SVG e o resto são recusados; até 5 MiB por imagem e 25 MiB no total;
//! - nenhuma URL ou conteúdo vai para log.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

const MAX_IMAGE: u64 = 5 * 1024 * 1024;
const MAX_TOTAL: usize = 25 * 1024 * 1024;
const MAX_URLS: usize = 100;
const PER_IMAGE: Duration = Duration::from_secs(10);
const TOTAL: Duration = Duration::from_secs(20);
const WORKERS: usize = 6;

/// Endereço que pode ser contatado: só internet pública.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                || o[0] == 0
                || (o[0] == 100 && (o[1] & 0xC0) == 64) // 100.64/10 CGNAT
                || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0/24
                || (o[0] == 198 && (o[1] & 0xFE) == 18) // 198.18/15
                || o[0] >= 240)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public(IpAddr::V4(v4));
            }
            let s = v6.segments();
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s[0] & 0xFE00) == 0xFC00 // fc00::/7 ULA
                || (s[0] & 0xFFC0) == 0xFE80 // fe80::/10 link-local
                || (s[0] == 0x2001 && s[1] == 0x0DB8)) // documentação
        }
    }
}

/// Resolve como o padrão e descarta endereços não públicos.
#[derive(Debug)]
struct PublicOnly(DefaultResolver);

impl Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let all = self.0.resolve(uri, config, timeout)?;
        let mut out = self.empty();
        for a in all.iter().filter(|a| is_public(a.ip())) {
            out.push(*a);
        }
        if out.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(out)
    }
}

fn agent() -> ureq::Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(crate::tls::provider())
        .build();
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .proxy(None)
        .max_redirects(3)
        .timeout_global(Some(PER_IMAGE))
        .user_agent("Mozilla/5.0 (compatible; MailFlow)")
        .accept("image/*")
        .build();
    ureq::Agent::with_parts(
        config,
        DefaultConnector::default(),
        PublicOnly(DefaultResolver::default()),
    )
}

/// Tipo da imagem pelos primeiros bytes (o Content-Type do servidor não vale).
pub fn sniff_image(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else if b.starts_with(b"BM") && b.len() > 26 {
        Some("image/bmp")
    } else if b.starts_with(&[0, 0, 1, 0]) {
        Some("image/x-icon")
    } else {
        None
    }
}

fn fetch_one(agent: &ureq::Agent, url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return None;
    }
    let mut resp = agent.get(url).call().ok()?;
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_IMAGE)
        .read_to_vec()
        .ok()?;
    let mime = sniff_image(&bytes)?;
    Some(format!("data:{mime};base64,{}", B64.encode(&bytes)))
}

/// Baixa as imagens em paralelo. Devolve URL → URI `data:` das que deram
/// certo; as que falharem ficam de fora (continuam bloqueadas).
pub fn fetch_images(urls: &[String]) -> HashMap<String, String> {
    let mut uniq: Vec<String> = Vec::new();
    for u in urls {
        if !uniq.contains(u) {
            uniq.push(u.clone());
        }
        if uniq.len() >= MAX_URLS {
            break;
        }
    }
    let queue = Arc::new(Mutex::new(uniq));
    let out = Arc::new(Mutex::new((HashMap::new(), 0usize)));
    let deadline = Instant::now() + TOTAL;
    let agent = agent();
    let workers: Vec<_> = (0..WORKERS)
        .map(|_| {
            let (queue, out, agent) = (queue.clone(), out.clone(), agent.clone());
            std::thread::spawn(move || {
                loop {
                    if Instant::now() >= deadline {
                        return;
                    }
                    let Some(url) = queue.lock().ok().and_then(|mut q| q.pop()) else {
                        return;
                    };
                    if let Some(data) = fetch_one(&agent, &url)
                        && let Ok(mut o) = out.lock()
                        && o.1 + data.len() <= MAX_TOTAL
                    {
                        o.1 += data.len();
                        o.0.insert(url, data);
                    }
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
    Arc::try_unwrap(out)
        .ok()
        .and_then(|m| m.into_inner().ok())
        .map(|(m, _)| m)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_and_local_addresses_are_refused() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.1.1",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:192.168.0.1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "1.1.1.1", "2606:4700:4700::1111"] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn only_known_bitmaps_pass() {
        assert_eq!(sniff_image(b"\x89PNG\r\n\x1a\nxxxx"), Some("image/png"));
        assert_eq!(sniff_image(b"\xff\xd8\xff\xe0"), Some("image/jpeg"));
        assert_eq!(sniff_image(b"GIF89a.."), Some("image/gif"));
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(
            sniff_image(b"<svg xmlns=\"http://www.w3.org/2000/svg\">"),
            None
        );
        assert_eq!(sniff_image(b"<html>"), None);
    }

    #[test]
    fn non_http_urls_and_local_hosts_are_not_fetched() {
        let a = agent();
        assert!(fetch_one(&a, "file:///c:/x.png").is_none());
        assert!(fetch_one(&a, "http://127.0.0.1:1/x.png").is_none());
        assert!(fetch_one(&a, "http://localhost:1/x.png").is_none());
    }

    /// Rede real (fora do CI): PNG público vira `data:`; SVG e local, não.
    #[test]
    #[ignore]
    fn network_fetches_public_bitmaps_only() {
        let png =
            "https://www.google.com/images/branding/googlelogo/2x/googlelogo_color_272x92dp.png";
        let svg = "https://www.rust-lang.org/static/images/rust-logo-blk.svg";
        let local = "http://127.0.0.1/x.png";
        let got = fetch_images(&[png.into(), svg.into(), local.into()]);
        assert!(
            got.get(png)
                .is_some_and(|d| d.starts_with("data:image/png;base64,"))
        );
        assert!(!got.contains_key(svg));
        assert!(!got.contains_key(local));
    }
}
