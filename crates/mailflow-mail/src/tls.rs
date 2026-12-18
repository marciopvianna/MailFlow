//! TLS com rustls (provedor `ring`). Nunca há modo "aceitar inválido".
//!
//! - [`TlsTrust::Platform`]: repositório de certificados do SO
//!   (`rustls-platform-verifier`), com verificação de nome.
//! - [`TlsTrust::Pinned`]: só o certificado com o SHA-256 dado. As
//!   assinaturas do handshake continuam verificadas normalmente.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use mailflow_core::account::TlsTrust;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use rustls_platform_verifier::BuilderVerifierExt;
use sha2::{Digest, Sha256};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::MailError;

/// Tempo máximo para conectar (TCP + TLS).
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

/// `ring` em vez de `aws-lc-rs`: compila sem CMake/NASM no Windows. A partir
/// da 0.23.48 o rustls marca o provedor `ring` como obsoleto por não ter troca
/// de chaves pós-quântica; risco registrado no ADR 0010.
#[allow(deprecated)]
pub(crate) fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

pub fn sha256_hex(der: &[u8]) -> String {
    Sha256::digest(der)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Debug)]
struct PinnedVerifier {
    sha256: String,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if sha256_hex(end_entity) == self.sha256 {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::ApplicationVerificationFailure,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Sonda: guarda a impressão digital e sempre recusa (o handshake não termina).
#[derive(Debug)]
struct CaptureVerifier {
    seen: Mutex<Option<String>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for CaptureVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if let Ok(mut g) = self.seen.lock() {
            *g = Some(sha256_hex(end_entity));
        }
        Err(rustls::Error::InvalidCertificate(
            rustls::CertificateError::ApplicationVerificationFailure,
        ))
    }

    fn verify_tls12_signature(
        &self,
        _m: &[u8],
        _c: &CertificateDer<'_>,
        _d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("sonda".into()))
    }

    fn verify_tls13_signature(
        &self,
        _m: &[u8],
        _c: &CertificateDer<'_>,
        _d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("sonda".into()))
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

pub fn client_config(trust: &TlsTrust) -> Result<Arc<ClientConfig>, MailError> {
    let provider = provider();
    let builder = ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()
        .map_err(|_| MailError::Tls)?;
    let config = match trust {
        TlsTrust::Platform => builder
            .with_platform_verifier()
            .map_err(|_| MailError::Tls)?
            .with_no_client_auth(),
        TlsTrust::Pinned { sha256 } => builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedVerifier {
                sha256: sha256.to_ascii_lowercase(),
                provider,
            }))
            .with_no_client_auth(),
    };
    Ok(Arc::new(config))
}

pub fn connector(trust: &TlsTrust) -> Result<TlsConnector, MailError> {
    Ok(TlsConnector::from(client_config(trust)?))
}

pub fn server_name(host: &str) -> Result<ServerName<'static>, MailError> {
    ServerName::try_from(host.to_string()).map_err(|_| MailError::InvalidConfig("servidor"))
}

pub async fn tcp(host: &str, port: u16) -> Result<TcpStream, MailError> {
    let s = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host, port)))
        .await
        .map_err(|_| MailError::Timeout)?
        .map_err(MailError::connect)?;
    let _ = s.set_nodelay(true);
    Ok(s)
}

/// Faz o handshake TLS sobre um stream já conectado.
pub async fn upgrade<S>(stream: S, host: &str, trust: &TlsTrust) -> Result<TlsStream<S>, MailError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let name = server_name(host)?;
    tokio::time::timeout(CONNECT_TIMEOUT, connector(trust)?.connect(name, stream))
        .await
        .map_err(|_| MailError::Timeout)?
        .map_err(MailError::tls_io)
}

/// TLS implícito (porta dedicada).
pub async fn connect(
    host: &str,
    port: u16,
    trust: &TlsTrust,
) -> Result<TlsStream<TcpStream>, MailError> {
    let tcp = tcp(host, port).await?;
    upgrade(tcp, host, trust).await
}

/// Lê a impressão digital SHA-256 do certificado do servidor sem concluir o
/// handshake (TLS implícito). Para mostrar ao usuário antes de fixar e nos testes.
pub async fn probe_fingerprint(host: &str, port: u16) -> Result<String, MailError> {
    let provider = provider();
    let capture = Arc::new(CaptureVerifier {
        seen: Mutex::new(None),
        provider: Arc::clone(&provider),
    });
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| MailError::Tls)?
        .dangerous()
        .with_custom_certificate_verifier(capture.clone())
        .with_no_client_auth();
    let tcp = tcp(host, port).await?;
    let _ = tokio::time::timeout(
        CONNECT_TIMEOUT,
        TlsConnector::from(Arc::new(config)).connect(server_name(host)?, tcp),
    )
    .await;
    capture
        .seen
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .ok_or(MailError::Tls)
}
