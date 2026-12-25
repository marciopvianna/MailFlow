//! Remoção no servidor pela política de retenção (spec §9, ADR 0022).
//!
//! Ordem de cada rodada: escolher ([`Engine::retention_plan`]), provar no
//! backup (o chamador lê as cópias de volta), conferir a cópia local, conferir
//! a mensagem no servidor, gravar a autorização, apagar o alvo exato e
//! perguntar ao servidor se saiu. Na dúvida, a mensagem fica.

use std::collections::{HashMap, HashSet};

use mailflow_core::account::IncomingProtocol;
use mailflow_mail::MailError;
use mailflow_mail::imap::ImapSession;
use mailflow_mail::pop3::Pop3Session;
use mailflow_storage::retention::{Candidate, Place, RETRY, Removal};
use serde::Serialize;

use crate::{Engine, EngineError};

/// Tetos por rodada: limitam o estrago de um defeito e a leitura do backup.
const MAX_MESSAGES: u32 = 200;
const MAX_PACKS: usize = 4;

/// Marca (`Flags`): lida e nenhuma de estrela, apagada ou rascunho.
const FLAGS_MASK: u8 = 1 | 4 | 8 | 16;

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct RetentionReport {
    pub removed: u32,
    /// Ficaram no servidor por alguma conferência que não passou.
    pub kept: u32,
    pub error: Option<&'static str>,
}

/// (nome, UIDVALIDITY, mensagens com o UID).
type Folder = (String, u32, Vec<(u32, Candidate)>);

#[derive(Debug, Clone, Default)]
pub struct RetentionPlan {
    items: Vec<Candidate>,
}

impl RetentionPlan {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Conteúdos (SHA-256) que o backup precisa provar que consegue devolver.
    pub fn hashes(&self) -> HashSet<String> {
        self.items.iter().map(|c| c.sha256.clone()).collect()
    }
}

impl Engine {
    /// O que pode sair nesta rodada. Vazio com a política desligada ou com
    /// qualquer condição faltando; o motivo fica guardado para a tela.
    pub fn retention_plan(&self, account: &str, now: i64) -> Result<RetentionPlan, EngineError> {
        let db = self.db()?;
        if db.retention(account)?.days.is_none() {
            return Ok(RetentionPlan::default());
        }
        db.retention_note(account, db.retention_block(account)?)?;
        let mut items = db.retention_candidates(account, now, MAX_MESSAGES)?;
        let mut packs = HashSet::new();
        items.retain(|c| {
            packs.contains(&c.pack) || { packs.len() < MAX_PACKS && packs.insert(c.pack.clone()) }
        });
        Ok(RetentionPlan { items })
    }

    pub fn has_uncertain_removals(&self, account: &str) -> Result<bool, EngineError> {
        Ok(!self.db()?.retention_pending(account)?.is_empty())
    }

    /// Remove do servidor o que está no plano **e** em `proven`, os conteúdos
    /// que o chamador acabou de ler inteiros do backup. Antes, resolve o que
    /// uma rodada anterior deixou incerto.
    pub async fn retention_apply(
        &self,
        account: &str,
        plan: &RetentionPlan,
        proven: &HashSet<String>,
        now: i64,
    ) -> Result<RetentionReport, EngineError> {
        let mut report = RetentionReport::default();
        let result = self
            .retention_inner(account, plan, proven, now, &mut report)
            .await;
        if let Err(e) = &result {
            report.error = Some(e.code());
        }
        if let Some(code) = report.error {
            self.db()?.retention_note(account, Some(code))?;
        }
        Ok(report)
    }

    async fn retention_inner(
        &self,
        account: &str,
        plan: &RetentionPlan,
        proven: &HashSet<String>,
        now: i64,
        report: &mut RetentionReport,
    ) -> Result<(), EngineError> {
        let settings = self.account(account)?.settings;
        let password = self.secrets.password(account)?;
        let pending = self.db()?.retention_pending(account)?;
        match settings.incoming_protocol {
            IncomingProtocol::Imap => {
                let mut s = ImapSession::connect(&settings.incoming, &password).await?;
                let r = async {
                    self.settle_imap(account, &mut s, &pending, report).await?;
                    let features = s.features().await?;
                    // O que "apagar" faz no Gmail depende de uma opção da conta.
                    if features.gmail && !plan.is_empty() {
                        self.db()?
                            .retention_note(account, Some("retention_gmail"))?;
                        return Ok(());
                    }
                    let items = self.still_allowed(account, plan, proven, now, report)?;
                    if !items.is_empty() && !features.uidplus {
                        return Err(MailError::ExactRemovalUnsupported.into());
                    }
                    self.remove_imap(account, &mut s, items, report).await
                }
                .await;
                s.logout().await;
                r
            }
            IncomingProtocol::Pop3 => {
                let s = Pop3Session::connect(&settings.incoming, &password).await?;
                self.remove_pop3(account, s, &pending, plan, proven, now, report)
                    .await
            }
        }
    }

    /// Relê a política e as condições no último momento e confere o `.eml`
    /// daqui (hash) de cada mensagem provada no backup.
    fn still_allowed(
        &self,
        account: &str,
        plan: &RetentionPlan,
        proven: &HashSet<String>,
        now: i64,
        report: &mut RetentionReport,
    ) -> Result<Vec<Candidate>, EngineError> {
        if plan.is_empty() {
            return Ok(Vec::new());
        }
        let current = self
            .db()?
            .retention_candidates(account, now, MAX_MESSAGES)?;
        let mut out = Vec::new();
        for c in plan.items.iter().filter(|c| current.contains(c)) {
            if !proven.contains(&c.sha256) {
                self.db()?.retention_skip(account, &[c], "backup")?;
                report.kept += 1;
            } else if self.local_bytes(c).is_err() {
                self.db()?.retention_skip(account, &[c], "local_copy")?;
                report.kept += 1;
            } else {
                out.push(c.clone());
            }
        }
        Ok(out)
    }

    fn local_bytes(&self, c: &Candidate) -> Result<Vec<u8>, EngineError> {
        let eml = self.db()?.eml_ref(&c.eml_id)?;
        Ok(eml.read(&self.root)?)
    }

    async fn remove_imap(
        &self,
        account: &str,
        s: &mut ImapSession,
        items: Vec<Candidate>,
        report: &mut RetentionReport,
    ) -> Result<(), EngineError> {
        let mut folders: Vec<Folder> = Vec::new();
        for c in items {
            let Place::Imap {
                mailbox,
                uid_validity,
                uid,
                ..
            } = &c.place
            else {
                continue;
            };
            let (name, validity, uid) = (mailbox.clone(), *uid_validity, *uid);
            match folders.iter_mut().find(|f| f.0 == name && f.1 == validity) {
                Some(f) => f.2.push((uid, c)),
                None => folders.push((name, validity, vec![(uid, c)])),
            }
        }
        for (mailbox, validity, rows) in folders {
            if s.select(&mailbox).await?.uid_validity != validity {
                // Os UIDs mudaram de dono: a sincronização refaz a lista.
                report.kept += rows.len() as u32;
                continue;
            }
            let uids: Vec<u32> = rows.iter().map(|r| r.0).collect();
            let meta: HashMap<u32, _> = s
                .fetch_meta(&uids, false)
                .await?
                .into_iter()
                .map(|m| (m.uid, m))
                .collect();
            let mut go: Vec<&Candidate> = Vec::new();
            for (uid, c) in &rows {
                // Já não está lá: a sincronização registra.
                let Some(m) = meta.get(uid) else { continue };
                let same = m.flags.0 & FLAGS_MASK == 1
                    && (m.size.map(u64::from) == Some(c.size) || {
                        // O tamanho informado é só estimativa: compara os bytes.
                        let remote = s.fetch_messages(&[*uid], false).await?;
                        remote.len() == 1 && remote[0].raw == self.local_bytes(c)?
                    });
                if same {
                    go.push(c);
                } else {
                    self.db()?.retention_skip(account, &[c], "changed")?;
                    report.kept += 1;
                }
            }
            if go.is_empty() {
                continue;
            }
            let opened = self.db()?.retention_open(account, &go)?;
            let targets: Vec<u32> = opened.iter().filter_map(|r| uid_of(&r.place)).collect();
            let sent = s.remove_exact(&targets).await;
            if let Err(e) = &sent
                && e.is_transient()
            {
                // Fica em aberto: a próxima rodada pergunta ao servidor.
                return Err(e.clone().into());
            }
            self.settle_folder(account, s, &opened, report).await?;
            sent?;
        }
        Ok(())
    }

    /// Com a pasta aberta: o que sumiu saiu mesmo; o resto volta ao normal.
    async fn settle_folder(
        &self,
        account: &str,
        s: &mut ImapSession,
        rows: &[Removal],
        report: &mut RetentionReport,
    ) -> Result<(), EngineError> {
        let uids: Vec<u32> = rows.iter().filter_map(|r| uid_of(&r.place)).collect();
        let left: HashSet<u32> = s.existing(&uids).await?.into_iter().collect();
        let (kept, done): (Vec<&Removal>, Vec<&Removal>) = rows
            .iter()
            .partition(|r| uid_of(&r.place).is_some_and(|u| left.contains(&u)));
        if !kept.is_empty() {
            let uids: Vec<u32> = left.into_iter().collect();
            s.keep(&uids).await?;
            self.db()?.retention_close(&kept, false, RETRY)?;
            report.kept += kept.len() as u32;
        }
        self.db()?.retention_done(account, &done)?;
        report.removed += done.len() as u32;
        Ok(())
    }

    async fn settle_imap(
        &self,
        account: &str,
        s: &mut ImapSession,
        pending: &[Removal],
        report: &mut RetentionReport,
    ) -> Result<(), EngineError> {
        let key = |r: &Removal| match &r.place {
            Place::Imap {
                mailbox,
                uid_validity,
                ..
            } => (mailbox.clone(), *uid_validity),
            Place::Pop3 { .. } => (String::new(), 0),
        };
        let mut left = pending;
        while let Some(first) = left.first() {
            let k = key(first);
            let n = left.iter().take_while(|r| key(r) == k).count();
            let (group, rest) = left.split_at(n);
            left = rest;
            match s.select(&k.0).await {
                Ok(st) if st.uid_validity == k.1 => {
                    self.settle_folder(account, s, group, report).await?;
                }
                Err(e) if e.is_transient() => return Err(e.into()),
                // Pasta sumiu ou foi renumerada: não há como saber.
                _ => {
                    let all: Vec<&Removal> = group.iter().collect();
                    self.db()?.retention_close(&all, true, "stale_target")?;
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn remove_pop3(
        &self,
        account: &str,
        mut s: Pop3Session,
        pending: &[Removal],
        plan: &RetentionPlan,
        proven: &HashSet<String>,
        now: i64,
        report: &mut RetentionReport,
    ) -> Result<(), EngineError> {
        let list = s.uidl().await?;
        if !list.reliable {
            let db = self.db()?;
            db.mail_account_mark_uidl_unreliable(account)?;
            db.retention_close(&pending.iter().collect::<Vec<_>>(), true, "uidl_unreliable")?;
            return Ok(());
        }
        let numbers: HashMap<&str, u32> = list
            .entries
            .iter()
            .map(|e| (e.uidl.as_str(), e.msgno))
            .collect();
        let there = |p: &Place| match p {
            Place::Pop3 { uidl } => numbers.get(uidl.as_str()).copied(),
            Place::Imap { .. } => None,
        };
        let (kept, done): (Vec<&Removal>, Vec<&Removal>) =
            pending.iter().partition(|r| there(&r.place).is_some());
        {
            let mut db = self.db()?;
            db.retention_close(&kept, false, RETRY)?;
            db.retention_done(account, &done)?;
        }
        report.kept += kept.len() as u32;
        report.removed += done.len() as u32;

        let items = self.still_allowed(account, plan, proven, now, report)?;
        if items.is_empty() {
            s.quit().await;
            return Ok(());
        }
        let sizes: HashMap<u32, u64> = s.list().await?.into_iter().collect();
        let mut go: Vec<(u32, &Candidate)> = Vec::new();
        for c in &items {
            let Some(n) = there(&c.place) else { continue };
            // UIDL igual e tamanho igual, ou os mesmos bytes.
            if sizes.get(&n) == Some(&c.size) || s.retr(n).await? == self.local_bytes(c)? {
                go.push((n, c));
            } else {
                self.db()?.retention_skip(account, &[c], "changed")?;
                report.kept += 1;
            }
        }
        if go.is_empty() {
            s.quit().await;
            return Ok(());
        }
        let chosen: Vec<&Candidate> = go.iter().map(|g| g.1).collect();
        let opened = self.db()?.retention_open(account, &chosen)?;
        // Falha antes do QUIT: a sessão cai e nada é apagado; mesmo assim a
        // próxima rodada confere pelo UIDL.
        for (n, _) in &go {
            s.dele(*n).await?;
        }
        s.commit().await?;
        self.db()?
            .retention_done(account, &opened.iter().collect::<Vec<_>>())?;
        report.removed += opened.len() as u32;
        Ok(())
    }
}

fn uid_of(p: &Place) -> Option<u32> {
    match p {
        Place::Imap { uid, .. } => Some(*uid),
        Place::Pop3 { .. } => None,
    }
}
