//! Exportação de `.eml` e devolução de mensagens de um backup (ADR 0023).

use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use mailflow_core::CoreError;
use mailflow_storage::eml::no_faults;
use mailflow_storage::export::{ExportRow, ExportScope};
use serde::Serialize;

use crate::sync::summary_row;
use crate::{Engine, EngineError};

pub const LIST_FILE: &str = "lista.csv";

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
pub struct ExportReport {
    pub messages: u32,
    /// Arquivo ausente ou diferente do registrado: não foi exportado.
    pub problems: u32,
    pub cancelled: bool,
}

fn io(e: std::io::Error) -> EngineError {
    if e.kind() == std::io::ErrorKind::StorageFull {
        return EngineError::NoSpace;
    }
    CoreError::Storage(e.kind().to_string()).into()
}

/// Data e pedaço do identificador; nada que venha do conteúdo do e-mail.
pub fn export_name(r: &ExportRow) -> String {
    let date = r.date.replace(' ', "_").replace(':', "");
    let id = r.eml_id.get(..8).unwrap_or(&r.eml_id);
    format!("{date}_{id}.eml")
}

/// Campo de CSV. O apóstrofo impede que um assunto vire fórmula na planilha.
fn field(s: &str) -> String {
    let s: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let guard = if s.starts_with(['=', '+', '-', '@']) {
        "'"
    } else {
        ""
    };
    format!("\"{guard}{}\"", s.replace('"', "\"\""))
}

impl Engine {
    pub fn export_rows(&self, scope: ExportScope) -> Result<Vec<ExportRow>, EngineError> {
        Ok(self.db()?.export_rows(scope)?)
    }

    /// Bytes originais, com o hash conferido.
    pub fn export_bytes(&self, eml_id: &str) -> Result<Vec<u8>, EngineError> {
        let r = self.db()?.eml_ref(eml_id)?;
        Ok(r.read(&self.root)?)
    }

    /// Copia as mensagens, com uma lista em CSV, para os arquivos que `create`
    /// abre pelo nome. Os bytes são os originais, conferidos um a um. `room` =
    /// espaço livre no destino, se conhecido.
    pub fn export(
        &self,
        rows: &[ExportRow],
        room: Option<u64>,
        create: &mut dyn FnMut(&str) -> std::io::Result<File>,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<ExportReport, EngineError> {
        let total: u64 = rows.iter().map(|r| r.size).sum();
        if room.is_some_and(|f| f < total + total / 20) {
            return Err(EngineError::NoSpace);
        }
        let mut list = BufWriter::new(create(LIST_FILE).map_err(io)?);
        list.write_all("\u{feff}arquivo;data;conta;de;assunto;sha256\r\n".as_bytes())
            .map_err(io)?;
        let mut rep = ExportReport::default();
        let mut done = 0;
        for r in rows {
            if cancel.load(Ordering::Relaxed) {
                rep.cancelled = true;
                break;
            }
            done += r.size;
            let Ok(raw) = self.export_bytes(&r.eml_id) else {
                rep.problems += 1;
                continue;
            };
            let name = export_name(r);
            create(&name)
                .and_then(|mut f| f.write_all(&raw))
                .map_err(io)?;
            let line = [
                &name,
                &r.date,
                &field(&r.account),
                &field(&r.from),
                &field(&r.subject),
                &r.sha256,
            ]
            .map(String::as_str)
            .join(";");
            write!(list, "{line}\r\n").map_err(io)?;
            rep.messages += 1;
            progress(done, total);
        }
        list.flush().map_err(io)?;
        Ok(rep)
    }

    /// Guarda uma mensagem vinda de um backup, se a conta não a tiver ou
    /// tiver perdido o arquivo. Nada é enviado ao servidor.
    pub fn take_back(&self, account: &str, raw: &[u8], in_sent: bool) -> Result<bool, EngineError> {
        let summary = summary_row(raw);
        let mut db = self.db()?;
        if db.import_known(account, &summary)? {
            return Ok(false);
        }
        let mut src = raw;
        let stored = db.eml_persist(&self.root, account, &mut src, &no_faults)?;
        let new = db.import_record(&stored.id, account, &summary, "Backup", in_sent, None)?;
        Ok(new || !stored.deduplicated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spreadsheet_never_runs_a_subject() {
        assert_eq!(field("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(field("a;b\r\nc"), "\"a;b  c\"");
    }
}
