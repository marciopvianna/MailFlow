//! Chave de recuperação (ADR 0017).
//!
//! É uma identidade `age` pós-quântica: com ela e a ferramenta pública `age`
//! o backup abre sem o MailFlow. A mesma chave gera, por HKDF, a chave do
//! HMAC que autentica o manifesto: o formato `age` garante integridade, mas
//! não quem escreveu o arquivo.

use std::io::{self, BufReader, Read, Write};
use std::str::FromStr;

use age::secrecy::ExposeSecret;
use age::stream::{StreamReader, StreamWriter};
use age::{DecryptError, Decryptor, Encryptor, pq};
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use crate::error::{BackupError, Res};

const PREFIX: &str = "AGE-SECRET-KEY-";

pub struct BackupKey {
    identity: pq::Identity,
    recipient: pq::Recipient,
    mac: [u8; 32],
}

impl BackupKey {
    pub fn generate() -> Self {
        Self::from_identity(pq::Identity::generate())
    }

    /// Lê a chave digitada, colada ou vinda do arquivo salvo (com comentários).
    pub fn parse(text: &str) -> Res<Self> {
        if text.len() > 4096 {
            return Err(BackupError::InvalidKey);
        }
        let token = text
            .split_whitespace()
            .find(|w| w.to_ascii_uppercase().starts_with(PREFIX))
            .ok_or(BackupError::InvalidKey)?;
        pq::Identity::from_str(&token.to_ascii_uppercase())
            .map(Self::from_identity)
            .map_err(|_| BackupError::InvalidKey)
    }

    fn from_identity(identity: pq::Identity) -> Self {
        let recipient = identity.to_public();
        let text = identity.to_string();
        let mut mac = [0u8; 32];
        Hkdf::<Sha256>::new(None, text.expose_secret().as_bytes())
            .expand(b"mailflow-backup/v1 manifest", &mut mac)
            .expect("32 bytes cabem no HKDF-SHA256");
        BackupKey {
            identity,
            recipient,
            mac,
        }
    }

    /// Texto da chave, para o cofre do SO e para o usuário guardar.
    pub fn secret_text(&self) -> String {
        self.identity.to_string().expose_secret().to_string()
    }

    pub fn same_as(&self, other: &BackupKey) -> bool {
        self.secret_text() == other.secret_text()
    }

    pub(crate) fn encrypt<W: Write>(&self, out: W) -> io::Result<StreamWriter<W>> {
        Encryptor::with_recipients(std::iter::once(&self.recipient as &dyn age::Recipient))
            .map_err(|_| io::Error::other("cifra"))?
            .wrap_output(out)
    }

    pub(crate) fn decrypt<R: Read>(&self, input: R) -> Res<StreamReader<BufReader<R>>> {
        Decryptor::new_buffered(BufReader::with_capacity(64 * 1024, input))
            .and_then(|d| d.decrypt(std::iter::once(&self.identity as &dyn age::Identity)))
            .map_err(|e| match e {
                DecryptError::NoMatchingKeys => BackupError::WrongKey,
                DecryptError::Io(e) if e.kind() != io::ErrorKind::UnexpectedEof => {
                    BackupError::Destination
                }
                _ => BackupError::Damaged,
            })
    }

    fn hmac(&self, name: &str, bytes: &[u8]) -> Hmac<Sha256> {
        let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(&self.mac)
            .expect("HMAC aceita qualquer tamanho de chave");
        // O nome entra na conta: um manifesto não pode passar por outro.
        m.update(&(name.len() as u64).to_le_bytes());
        m.update(name.as_bytes());
        m.update(bytes);
        m
    }

    pub(crate) fn sign(&self, name: &str, bytes: &[u8]) -> String {
        crate::hex(&self.hmac(name, bytes).finalize().into_bytes())
    }

    /// Comparação em tempo constante.
    pub(crate) fn check(&self, name: &str, bytes: &[u8], mac: &str) -> bool {
        crate::unhex(mac.trim())
            .is_some_and(|raw| self.hmac(name, bytes).verify_slice(&raw).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_survives_text_and_rejects_noise() {
        let k = BackupKey::generate();
        let saved = format!("# guarde bem\r\n{}\r\n", k.secret_text());
        assert!(BackupKey::parse(&saved).unwrap().same_as(&k));
        assert!(
            BackupKey::parse(&k.secret_text().to_lowercase())
                .unwrap()
                .same_as(&k)
        );
        let mut typo = k.secret_text();
        let last = typo.pop().unwrap();
        typo.push(if last == 'Q' { 'P' } else { 'Q' });
        for bad in ["", "senha", typo.as_str(), "AGE-SECRET-KEY-PQ-1"] {
            assert!(matches!(
                BackupKey::parse(bad),
                Err(BackupError::InvalidKey)
            ));
        }
    }

    #[test]
    fn mac_binds_name_content_and_key() {
        let (k, other) = (BackupKey::generate(), BackupKey::generate());
        let m = k.sign("a", b"x");
        assert!(k.check("a", b"x", &m));
        assert!(!k.check("b", b"x", &m));
        assert!(!k.check("a", b"y", &m));
        assert!(!other.check("a", b"x", &m));
        assert!(!k.check("a", b"x", "zz"));
    }
}
