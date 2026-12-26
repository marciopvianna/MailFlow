//! Backup incremental criptografado e restauração (spec §10, ADR 0017,
//! formato em docs/BACKUP_RESTORE.md).
//!
//! Backup é recuperação histórica, não sincronização: nada aqui apaga ou
//! altera mensagens do perfil, e apagar uma mensagem não mexe nas cópias.
//!
//! ```text
//! <destino>/<backup-id>/
//!   backup.json                       marcador em claro
//!   packs/<sha256>.tar.zst.age        mensagens, imutáveis
//!   snapshots/<data>.sqlite3.zst.age  banco (sem o índice de busca)
//!   snapshots/<data>.json.zst.age     manifesto, publicado por último
//!   snapshots/<data>.mac              HMAC do manifesto
//! ```

mod destination;
mod error;
mod key;
mod manifest;
mod pack;
mod restore;
mod run;

/// Arquivos criptografados e pacotes de mensagens, usados também pela
/// sincronização entre dispositivos. O formato é o mesmo; os lugares, não.
pub mod container {
    pub use crate::destination::Sent;
    pub use crate::pack::{PackWriter, Sealed, Source, pack_name, read_pack, unseal};
}

pub use destination::{Destination, LocalFolder};
pub use error::{BackupError, Fault, Res, dest_err, local_err};
pub use key::BackupKey;
pub use manifest::{FORMAT, Manifest, Marker};
pub use restore::{
    Extracted, Preview, RestoreReport, Snapshot, VerifyReport, extract, extract_database,
    find_backups, load_manifest, preview, read_marker, restore, snapshots, verify,
};
pub use run::{Job, RunReport, create, run};

use serde::Serialize;

/// Pasta criada dentro da que o usuário escolhe; cada backup tem a sua.
pub const FOLDER: &str = "MailFlow-backup";

/// Andamento, só com contagens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

/// `AAAAMMDDTHHMMSSZ` em UTC.
pub fn stamp(ts: i64) -> String {
    let (d, s) = (ts.div_euclid(86_400), ts.rem_euclid(86_400));
    // Howard Hinnant, civil_from_days.
    let z = d + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}{m:02}{day:02}T{:02}{:02}{:02}Z",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_is_utc() {
        assert_eq!(stamp(0), "19700101T000000Z");
        assert_eq!(stamp(1_709_210_096), "20240229T123456Z");
    }

    #[test]
    fn hex_round_trip() {
        assert_eq!(unhex(&hex(&[0, 255, 16])), Some(vec![0, 255, 16]));
        assert_eq!(unhex("0"), None);
        assert_eq!(unhex("é0"), None);
    }
}
