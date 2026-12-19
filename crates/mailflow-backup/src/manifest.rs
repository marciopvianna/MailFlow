//! Manifesto: a lista do que um ponto de restauração contém.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{BackupError, Res};

/// Versão do formato em disco (docs/BACKUP_RESTORE.md).
pub const FORMAT: u32 = 1;

/// Arquivo em claro na raiz do backup; não revela nada além de que é um.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Marker {
    pub format: u32,
    pub backup_id: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub backup_id: String,
    pub created_at: i64,
    pub app_version: String,
    pub schema_version: i64,
    pub database: Blob,
    pub packs: Vec<PackEntry>,
    pub objects: Vec<ObjectEntry>,
    /// Mensagens registradas que não puderam ser copiadas (arquivo ausente ou
    /// alterado fora do app). Só a contagem.
    pub problems: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Blob {
    pub name: String,
    /// Tamanho e hash do conteúdo em claro.
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackEntry {
    /// SHA-256 do arquivo criptografado, que também é o nome dele.
    pub name: String,
    pub size: u64,
    /// Bytes do tar, para limitar a expansão.
    pub raw_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectEntry {
    pub path: String,
    pub sha256: String,
    pub size: u64,
    /// Posição em `packs`.
    pub pack: u32,
}

pub(crate) fn is_sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `accounts/<uuid>/messages/AAAA/MM/<uuid>.eml`, e nada além disso.
pub(crate) fn valid_path(p: &str) -> bool {
    let uuid = |s: &str| Uuid::parse_str(s).is_ok_and(|u| u.hyphenated().to_string() == s);
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = p.split('/').collect();
    matches!(parts.as_slice(), [a, acc, m, y, mm, file]
        if *a == "accounts" && uuid(acc) && *m == "messages" && digits(y, 4) && digits(mm, 2)
            && file.strip_suffix(".eml").is_some_and(uuid))
}

impl Manifest {
    /// O manifesto já foi autenticado; isto barra versões e formas inesperadas.
    pub(crate) fn validate(&self, backup_id: &str) -> Res<()> {
        if self.format > FORMAT || self.schema_version > mailflow_storage::backup::latest_schema() {
            return Err(BackupError::Newer);
        }
        let mut paths = HashSet::with_capacity(self.objects.len());
        let ok = self.backup_id == backup_id
            && is_sha(&self.database.sha256)
            && self.packs.iter().all(|p| is_sha(&p.name))
            && self.objects.iter().all(|o| {
                is_sha(&o.sha256)
                    && valid_path(&o.path)
                    && (o.pack as usize) < self.packs.len()
                    && o.size <= mailflow_storage::eml::MAX_EML_BYTES
                    && paths.insert(o.path.as_str())
            });
        if ok {
            Ok(())
        } else {
            Err(BackupError::Damaged)
        }
    }

    /// Objetos de cada pacote: conteúdo → onde ele vai.
    pub(crate) fn by_pack(&self) -> Vec<HashMap<&str, (u64, Vec<&str>)>> {
        let mut v = vec![HashMap::new(); self.packs.len()];
        for o in &self.objects {
            v[o.pack as usize]
                .entry(o.sha256.as_str())
                .or_insert((o.size, Vec::new()))
                .1
                .push(o.path.as_str());
        }
        v
    }

    pub fn message_bytes(&self) -> u64 {
        self.objects.iter().map(|o| o.size).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_message_paths_are_accepted() {
        let a = "6f1c1f0e-1111-4111-8111-111111111111";
        assert!(valid_path(&format!(
            "accounts/{a}/messages/2026/12/{a}.eml"
        )));
        for bad in [
            format!("accounts/{a}/messages/2026/12/../{a}.eml"),
            format!("accounts/../messages/2026/12/{a}.eml"),
            format!("/accounts/{a}/messages/2026/12/{a}.eml"),
            format!("accounts/{a}/messages/2026/12/{a}.exe"),
            format!("accounts/{a}/messages/2026/12/x.eml"),
            format!("accounts\\{a}\\messages\\2026\\12\\{a}.eml"),
            format!("accounts/{a}/messages/2026/12/{a}.eml/x"),
            "database/mailflow.sqlite3".into(),
        ] {
            assert!(!valid_path(&bad), "{bad}");
        }
    }
}
