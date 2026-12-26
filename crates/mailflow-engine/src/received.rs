//! Mensagens que chegam de outro dispositivo do usuário (ADR 0026). Só
//! guarda: nada daqui envia e-mail nem fala com o servidor.

use mailflow_storage::eml::no_faults;
use mailflow_storage::sync::Wanted;

use crate::sync::summary_row;
use crate::{Engine, EngineError};

impl Engine {
    /// Guarda uma mensagem cujo conteúdo já foi conferido. Repetir não duplica.
    pub fn receive_synced(&self, w: &Wanted, raw: &[u8]) -> Result<(), EngineError> {
        let summary = summary_row(raw);
        let mut db = self.db()?;
        let id = match db.sync_have(&w.account_id, &w.sha256)? {
            Some(id) => id,
            None => {
                db.eml_persist(&self.root, &w.account_id, &mut { raw }, &no_faults)?
                    .id
            }
        };
        self.link_synced(&mut db, w, &id, &summary)
    }

    /// A mensagem já está aqui (importada nos dois lados, por exemplo).
    pub fn have_synced(&self, w: &Wanted) -> Result<bool, EngineError> {
        let found = self.db()?.sync_have(&w.account_id, &w.sha256)?;
        let Some(id) = found else { return Ok(false) };
        let eml = self.db()?.eml_ref(&id)?;
        // Arquivo estragado aqui: baixa de novo.
        let Ok(raw) = eml.read(&self.root) else {
            return Ok(false);
        };
        let summary = summary_row(&raw);
        let mut db = self.db()?;
        self.link_synced(&mut db, w, &id, &summary)?;
        Ok(true)
    }

    fn link_synced(
        &self,
        db: &mut mailflow_storage::Store,
        w: &Wanted,
        id: &str,
        summary: &mailflow_storage::mail::SummaryRow,
    ) -> Result<(), EngineError> {
        match &w.meta.uidl {
            // Com o UIDL, este dispositivo pode assumir a conta sem baixar de novo.
            Some(uidl) => {
                db.mail_message_upsert(id, &w.account_id, summary)?;
                db.pop3_insert(&w.account_id, uidl, id)?;
            }
            None => {
                db.import_record(
                    id,
                    &w.account_id,
                    summary,
                    &w.meta.source,
                    w.meta.in_sent,
                    None,
                )?;
            }
        }
        db.sync_received(&w.entity)?;
        Ok(())
    }
}
