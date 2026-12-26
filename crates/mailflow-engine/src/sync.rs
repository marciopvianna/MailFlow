//! Sincronização de entrada (IMAP e POP3). Só leitura no servidor.

use std::collections::{HashMap, HashSet};
use std::sync::MutexGuard;
use std::time::{Duration, Instant};

use mailflow_core::account::IncomingProtocol;
use mailflow_mail::imap::{Features, ImapSession, MailboxState, RemoteMailbox, RemoteMeta};
use mailflow_mail::mime;
use mailflow_mail::pop3::Pop3Session;
use mailflow_storage::eml::no_faults;
use mailflow_storage::mail::{MailboxListing, MailboxRow, SummaryRow};
use serde::Serialize;

use crate::{Engine, EngineError};

/// Mensagens por FETCH e teto estimado de bytes por lote. O tamanho vem do
/// RFC822.SIZE, que é só estimativa (há servidores que informam errado).
const BATCH_MAX_COUNT: usize = 50;
const BATCH_MAX_BYTES: u64 = 16 * 1024 * 1024;
const UNKNOWN_SIZE_GUESS: u64 = 64 * 1024;

/// Papéis que são visões de outras pastas: baixá-los só repetiria tudo.
/// Exceção: no Gmail, "Todos os e-mails" (`all`) é a única pasta com as
/// mensagens arquivadas sem marcador. Ela é sincronizada por último e o que já
/// está guardado é só ligado pelo X-GM-MSGID, sem baixar de novo.
const VIRTUAL_ROLES: [&str; 2] = ["all", "flagged"];

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct SyncReport {
    pub mailboxes_synced: u32,
    pub mailboxes_skipped: u32,
    /// Sem mudança desde a última vez: nem foram abertas.
    pub mailboxes_unchanged: u32,
    /// `.eml` novos gravados.
    pub downloaded: u32,
    /// Baixadas, mas o conteúdo já estava guardado (outra pasta, reset de UIDVALIDITY).
    pub deduplicated: u32,
    /// Localizações novas registradas.
    pub new_locations: u32,
    /// Gmail: localizações ligadas a um `.eml` já guardado sem baixar (X-GM-MSGID).
    pub linked: u32,
    /// Mensagens com marca (lida, estrela…) mudada em outro lugar.
    pub flags_changed: u32,
    /// Mensagens que não aparecem mais no servidor (nada local removido).
    pub gone: u32,
    pub uidvalidity_resets: u32,
    /// Pastas que falharam sem derrubar a sincronização (código do erro).
    pub mailbox_errors: Vec<(String, String)>,
    pub pop3_uidl_unreliable: bool,
    /// Pasta aberta à toa: nada mudou, mas o resumo do servidor diferia do
    /// que ela mostra aberta. (mensagens, UIDNEXT) resumo menos aberta;
    /// `None` quando o resumo não veio. Só números, para diagnóstico.
    pub needless_open: Vec<Option<(i64, i64)>>,
    pub timing: SyncTiming,
}

/// Memória de uma execução do app, para perguntar menos aos servidores.
#[derive(Debug, Default)]
pub(crate) struct Seen {
    /// Extensões por "servidor:porta".
    features: HashMap<String, Features>,
    /// Resumo (STATUS) de cada pasta quando ela foi sincronizada por inteiro.
    summaries: HashMap<i64, Summary>,
}

#[derive(Debug, Clone, Copy)]
struct Summary {
    state: MailboxState,
    /// Localizações presentes guardadas naquele momento.
    stored: u32,
    at: Instant,
}

/// Depois disso, uma pasta cujo resumo difere da pasta aberta é conferida de novo.
const SUMMARY_TTL: Duration = Duration::from_secs(6 * 3600);

impl Summary {
    /// O servidor repete o mesmo resumo de quando a pasta estava completa, e o
    /// que temos guardado também é o mesmo? No Gmail, o resumo de "Todos os
    /// e-mails" nunca bate com a pasta aberta, e [`unchanged`] a reabriria sempre.
    fn still_holds(&self, remote: Option<&MailboxState>, stored: u32) -> bool {
        remote.is_some_and(|r| {
            // Marca mudada não é mensagem nova: tem caminho próprio.
            let modseq = self.state.modseq;
            MailboxState { modseq, ..*r } == self.state
        }) && self.state.uid_next.is_some()
            && stored == self.stored
            && self.at.elapsed() < SUMMARY_TTL
    }
}

/// Tempo por etapa, em milissegundos, para diagnóstico (só números).
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct SyncTiming {
    /// Conexão, TLS e login.
    pub connect: u64,
    /// LIST, capacidades e estado das pastas.
    pub check: u64,
    /// Soma das aberturas de pasta (EXAMINE) e a mais demorada.
    pub open: u64,
    pub open_max: u64,
    /// Soma das buscas de UIDs.
    pub search: u64,
    /// Metadados e mensagens baixadas.
    pub fetch: u64,
    pub total: u64,
}

fn ms(t: Instant) -> u64 {
    t.elapsed().as_millis() as u64
}

/// Progresso para a UI: só contagens, nunca conteúdo.
#[derive(Debug, Clone, Serialize)]
pub struct SyncProgress {
    pub mailbox_index: u32,
    pub mailbox_count: u32,
    pub downloaded: u32,
    pub pending: u32,
}

pub(crate) fn summary_row(raw: &[u8]) -> SummaryRow {
    let s = mime::summarize(raw);
    SummaryRow {
        message_id: s.message_id,
        in_reply_to: s.in_reply_to,
        subject: s.subject,
        from_addr: s.from.as_ref().map(|a| a.email.clone()),
        from_name: s.from.and_then(|a| a.name),
        sent_date: s.date,
        has_attachments: s.has_attachments,
    }
}

fn listing(m: &RemoteMailbox) -> MailboxListing {
    MailboxListing {
        name: m.name.clone(),
        delimiter: m.delimiter.clone(),
        role: m.role.map(|r| r.as_str().to_string()),
        selectable: m.selectable,
    }
}

/// Nada entrou nem saiu da pasta desde a última sincronização completa dela?
/// UIDNEXT igual = nenhuma mensagem nova (RFC 3501 §2.3.1.1); sem novas, a
/// mesma quantidade = nenhuma removida. Na dúvida (dado ausente, contagem
/// diferente, sincronização anterior interrompida), abre a pasta.
fn unchanged(mb: &MailboxRow, remote: Option<&MailboxState>, stored_present: u32) -> bool {
    remote.is_some_and(|r| {
        mb.uid_validity == Some(r.uid_validity)
            && mb.uid_next.is_some()
            && mb.uid_next == r.uid_next
            && stored_present == r.exists
    })
}

fn should_sync(m: &MailboxRow, gmail: bool) -> bool {
    m.present
        && m.selectable
        && m.sync_enabled
        && match m.role.as_deref() {
            Some("all") => gmail,
            Some(r) => !VIRTUAL_ROLES.contains(&r),
            None => true,
        }
}

/// (ligáveis com o id do `.eml` guardado, a baixar com o tamanho estimado).
type LinkSplit = (Vec<(RemoteMeta, String)>, Vec<(u32, Option<u32>)>);

/// Separa as mensagens novas em: ligáveis a um `.eml` já guardado (mesmo
/// X-GM-MSGID e mesmo tamanho) e a baixar. Na dúvida, baixa: a deduplicação
/// por conteúdo decide depois. Nunca pula uma mensagem sem ter a cópia.
fn split_linkable<F>(meta: Vec<RemoteMeta>, mut lookup: F) -> Result<LinkSplit, EngineError>
where
    F: FnMut(u64) -> Result<Option<(String, u64)>, EngineError>,
{
    let mut link = Vec::new();
    let mut fetch = Vec::new();
    for m in meta {
        let found = match m.gm_msgid {
            Some(gm) => lookup(gm)?,
            None => None,
        };
        match found {
            Some((eml, size)) if m.size.map(u64::from) == Some(size) => link.push((m, eml)),
            _ => fetch.push((m.uid, m.size)),
        }
    }
    Ok((link, fetch))
}

/// Divide UIDs em lotes pelo número e pelo tamanho estimado.
fn batches(uids_sizes: &[(u32, Option<u32>)]) -> Vec<Vec<u32>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    let mut bytes = 0u64;
    for (uid, size) in uids_sizes {
        let sz = size.map(u64::from).unwrap_or(UNKNOWN_SIZE_GUESS);
        if !cur.is_empty() && (cur.len() >= BATCH_MAX_COUNT || bytes + sz > BATCH_MAX_BYTES) {
            out.push(std::mem::take(&mut cur));
            bytes = 0;
        }
        cur.push(*uid);
        bytes += sz;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

impl Engine {
    /// Grava o `.eml` e devolve (id, era novo).
    fn store_message(&self, account: &str, raw: &[u8]) -> Result<(String, bool), EngineError> {
        let mut db = self.db()?;
        let mut src = raw;
        let stored = db.eml_persist(&self.root, account, &mut src, &no_faults)?;
        db.mail_message_upsert(&stored.id, account, &summary_row(raw))?;
        Ok((stored.id, !stored.deduplicated))
    }

    /// Sincroniza a conta inteira. Progresso parcial fica salvo mesmo com erro.
    pub async fn sync_account(
        &self,
        account_id: &str,
        progress: &(dyn Fn(SyncProgress) + Send + Sync),
    ) -> Result<SyncReport, EngineError> {
        let result = self.sync_inner(account_id, progress).await;
        let code = result.as_ref().err().map(|e| e.code());
        self.db()?.mail_account_sync_result(account_id, code)?;
        result
    }

    async fn sync_inner(
        &self,
        account_id: &str,
        progress: &(dyn Fn(SyncProgress) + Send + Sync),
    ) -> Result<SyncReport, EngineError> {
        let account = self.account(account_id)?;
        let password = self.secrets.password(account_id)?;
        match account.settings.incoming_protocol {
            IncomingProtocol::Imap => {
                let start = Instant::now();
                let mut session =
                    ImapSession::connect(&account.settings.incoming, &password).await?;
                drop(password);
                let connect = ms(start);
                let mut r = self
                    .sync_imap(
                        account_id,
                        &format!(
                            "{}:{}",
                            account.settings.incoming.host, account.settings.incoming.port
                        ),
                        &mut session,
                        progress,
                    )
                    .await;
                session.logout().await;
                if let Ok(r) = &mut r {
                    r.timing.connect = connect;
                    r.timing.total = ms(start);
                }
                r
            }
            // Outro dispositivo recebe esta conta: os e-mails vêm dele.
            IncomingProtocol::Pop3 if self.db()?.sync_pop3_elsewhere(account_id)? => {
                Ok(SyncReport::default())
            }
            IncomingProtocol::Pop3 => {
                let mut session =
                    Pop3Session::connect(&account.settings.incoming, &password).await?;
                drop(password);
                let r = self.sync_pop3(account_id, &mut session, progress).await;
                session.quit().await;
                r
            }
        }
    }

    pub(crate) async fn refresh_mailboxes(
        &self,
        account_id: &str,
        session: &mut ImapSession,
    ) -> Result<Vec<MailboxRow>, EngineError> {
        let remote = session.list_mailboxes().await?;
        self.save_listing(account_id, &remote)
    }

    fn save_listing(
        &self,
        account_id: &str,
        remote: &[RemoteMailbox],
    ) -> Result<Vec<MailboxRow>, EngineError> {
        let rows: Vec<MailboxListing> = remote.iter().map(listing).collect();
        let mut db = self.db()?;
        db.mailboxes_sync_listing(account_id, &rows)?;
        Ok(db.mailboxes(account_id)?)
    }

    pub(crate) async fn server_features(
        &self,
        server: &str,
        session: &mut ImapSession,
    ) -> Result<Features, EngineError> {
        let known = self.seen()?.features.get(server).copied();
        if let Some(f) = known {
            return Ok(f);
        }
        let f = session.features().await?;
        self.seen()?.features.insert(server.to_string(), f);
        Ok(f)
    }

    fn seen(&self) -> Result<MutexGuard<'_, Seen>, EngineError> {
        self.seen.lock().map_err(|_| EngineError::Poisoned)
    }

    async fn sync_imap(
        &self,
        account_id: &str,
        server: &str,
        session: &mut ImapSession,
        progress: &(dyn Fn(SyncProgress) + Send + Sync),
    ) -> Result<SyncReport, EngineError> {
        let mut report = SyncReport::default();
        let start = Instant::now();
        let features = self.server_features(server, session).await?;
        let (boxes, states) = match session.list_with_states(features).await? {
            Some((remote, states)) => (self.save_listing(account_id, &remote)?, Some(states)),
            None => (self.refresh_mailboxes(account_id, session).await?, None),
        };
        let gmail = features.gmail;
        let mut targets: Vec<&MailboxRow> =
            boxes.iter().filter(|m| should_sync(m, gmail)).collect();
        report.mailboxes_skipped = (boxes.len() - targets.len()) as u32;
        let states = match states {
            Some(s) => s,
            None => {
                // Pasta nunca concluída vai ser aberta de qualquer jeito.
                let names: Vec<&str> = targets
                    .iter()
                    .filter(|m| m.uid_next.is_some())
                    .map(|m| m.name.as_str())
                    .collect();
                if names.is_empty() {
                    HashMap::new()
                } else {
                    session.statuses(&names, features).await?
                }
            }
        };
        let all_targets = targets.clone();
        targets = self.changed_only(targets, &states, gmail, &mut report)?;
        report.timing.check = ms(start);
        // Caixa de entrada primeiro. "Todos os e-mails" por último: os
        // marcadores já terão gravado os X-GM-MSGID.
        targets.sort_by_key(|m| match m.role.as_deref() {
            Some("inbox") => 0,
            Some("all") => 2,
            _ => 1,
        });
        let count = targets.len() as u32;
        for (i, mb) in targets.into_iter().enumerate() {
            match self
                .sync_mailbox(
                    account_id,
                    session,
                    mb,
                    states.get(&mb.name),
                    gmail,
                    &mut report,
                    i as u32,
                    count,
                    progress,
                )
                .await
            {
                Ok(()) => report.mailboxes_synced += 1,
                // Pasta removida entre o LIST e o EXAMINE: segue para as outras.
                Err(EngineError::Mail(e))
                    if !e.is_transient() && e != mailflow_mail::MailError::Auth =>
                {
                    report
                        .mailbox_errors
                        .push((mb.name.clone(), e.code().to_string()));
                }
                Err(e) => return Err(e),
            }
        }
        match self
            .sync_flags(session, &all_targets, &states, features)
            .await
        {
            Ok(n) => report.flags_changed = n,
            // As mensagens já estão guardadas; as marcas ficam para a próxima.
            Err(EngineError::Mail(e)) => report
                .mailbox_errors
                .push(("(marcas)".into(), e.code().to_string())),
            Err(e) => return Err(e),
        }
        Ok(report)
    }

    /// Traz lida, estrela e respondida mudadas em outro aparelho.
    /// Com CONDSTORE, só o que mudou desde a última vez; no Gmail, só por
    /// "Todos os e-mails", porque a marca é da mensagem. Sem CONDSTORE,
    /// confere as mensagens mais novas da Caixa de entrada.
    async fn sync_flags(
        &self,
        session: &mut ImapSession,
        targets: &[&MailboxRow],
        states: &HashMap<String, MailboxState>,
        features: Features,
    ) -> Result<u32, EngineError> {
        const CHUNK: usize = 5000;
        const RECENT: usize = 500;
        let role = |m: &MailboxRow, r: &str| m.role.as_deref() == Some(r);
        if features.gmail && !features.condstore {
            return Ok(0);
        }
        let only = if !features.condstore {
            Some("inbox")
        } else if features.gmail && targets.iter().any(|m| role(m, "all")) {
            Some("all")
        } else {
            None
        };
        let mut changed = 0;
        for mb in targets.iter().filter(|m| only.is_none_or(|r| role(m, r))) {
            let remote = states.get(&mb.name);
            let modseq = remote.and_then(|s| s.modseq);
            // Pasta baixada agora: as marcas vieram junto com as mensagens.
            let fresh = mb.uid_next.is_none()
                || remote.is_some_and(|s| mb.uid_validity != Some(s.uid_validity));
            if features.condstore {
                let Some(m) = modseq else { continue };
                if fresh {
                    self.db()?.mailbox_set_modseq(mb.id, m)?;
                    continue;
                }
                if mb.modseq == Some(m) {
                    continue;
                }
            } else if fresh {
                continue;
            }
            let state = session.examine(&mb.name).await?;
            if mb.uid_validity != Some(state.uid_validity) {
                continue;
            }
            let since = mb.modseq.filter(|p| modseq.is_some_and(|m| *p < m));
            let mut flags = Vec::new();
            if since.is_some() {
                flags = session.fetch_flags(None, since).await?;
            } else {
                let mut uids: Vec<u32> = self
                    .db()?
                    .known_uids(mb.id, state.uid_validity)?
                    .into_iter()
                    .collect();
                uids.sort_unstable();
                if !features.condstore {
                    uids.drain(..uids.len().saturating_sub(RECENT));
                }
                for c in uids.chunks(CHUNK) {
                    flags.extend(session.fetch_flags(Some(c), None).await?);
                }
            }
            let mut db = self.db()?;
            changed += db.flags_apply(mb.id, state.uid_validity, &flags, features.gmail)?;
            // O valor é de antes da leitura: mudança no meio volta na próxima.
            if let Some(m) = modseq {
                db.mailbox_set_modseq(mb.id, m)?;
            }
        }
        Ok(changed)
    }

    /// Tira da lista as pastas que o servidor diz não terem mudado.
    fn changed_only<'a>(
        &self,
        targets: Vec<&'a MailboxRow>,
        remote: &HashMap<String, MailboxState>,
        gmail: bool,
        report: &mut SyncReport,
    ) -> Result<Vec<&'a MailboxRow>, EngineError> {
        let db = self.db()?;
        let seen = self.seen()?;
        let mut out = Vec::new();
        for mb in targets {
            let validity = mb.uid_validity.unwrap_or_default();
            let state = remote.get(&mb.name);
            let stored = db.locations_present(mb.id, validity)?;
            let same = unchanged(mb, state, stored)
                || (mb.uid_next.is_some()
                    && mb.uid_validity == state.map(|s| s.uid_validity)
                    && seen
                        .summaries
                        .get(&mb.id)
                        .is_some_and(|s| s.still_holds(state, stored)));
            if same && !(gmail && !db.locations_missing_gm(mb.id, validity)?.is_empty()) {
                report.mailboxes_unchanged += 1;
            } else {
                out.push(mb);
            }
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    async fn sync_mailbox(
        &self,
        account_id: &str,
        session: &mut ImapSession,
        mb: &MailboxRow,
        summary: Option<&MailboxState>,
        gmail: bool,
        report: &mut SyncReport,
        index: u32,
        count: u32,
        progress: &(dyn Fn(SyncProgress) + Send + Sync),
    ) -> Result<(), EngineError> {
        let t = Instant::now();
        let state = session.examine(&mb.name).await?;
        let opened = ms(t);
        report.timing.open += opened;
        report.timing.open_max = report.timing.open_max.max(opened);
        if mb.uid_validity.is_some_and(|v| v != state.uid_validity) {
            // Os UIDs antigos não valem mais. Tudo será baixado de novo e
            // deduplicado pelo conteúdo; as localizações antigas viram 'gone'.
            report.uidvalidity_resets += 1;
        }
        let known = self.db()?.known_uids(mb.id, state.uid_validity)?;
        let t = Instant::now();
        // Caminho curto: só os UIDs a partir do último UIDNEXT. Vale se a conta
        // fechar com o total da pasta; senão (algo saiu, ou ficou faltando
        // antes), compara a lista inteira.
        let mut new: Option<Vec<u32>> = None;
        if let Some(next) = mb
            .uid_next
            .filter(|_| mb.uid_validity == Some(state.uid_validity))
        {
            let tail: Vec<u32> = if state.uid_next == Some(next) {
                Vec::new()
            } else {
                session
                    .uids_from(next)
                    .await?
                    .into_iter()
                    .filter(|u| !known.contains(u))
                    .collect()
            };
            let stored = self.db()?.locations_present(mb.id, state.uid_validity)?;
            if u64::from(stored) + tail.len() as u64 == u64::from(state.exists) {
                new = Some(tail);
            }
        }
        // `None` no caminho curto: nada sumiu, não há o que conciliar.
        let mut present: Option<HashSet<u32>> = None;
        let new = match new {
            Some(v) => v,
            None => {
                let remote = session.uids_from(1).await?;
                present = Some(remote.iter().copied().collect());
                remote.into_iter().filter(|u| !known.contains(u)).collect()
            }
        };
        report.timing.search += ms(t);
        let t = Instant::now();

        if gmail {
            // Localizações gravadas antes do X-GM-MSGID existir no banco.
            let missing: Vec<u32> = self
                .db()?
                .locations_missing_gm(mb.id, state.uid_validity)?
                .into_iter()
                .filter(|u| present.as_ref().is_none_or(|p| p.contains(u)))
                .collect();
            if !missing.is_empty() {
                let ids = session.fetch_gm_ids(&missing).await?;
                self.db()?
                    .locations_set_gm(mb.id, state.uid_validity, &ids)?;
            }
        }

        let meta = session.fetch_meta(&new, gmail).await?;
        let (link, sizes) = if gmail {
            let db = self.db()?;
            split_linkable(meta, |gm| Ok(db.eml_by_gm(account_id, gm)?))?
        } else {
            (Vec::new(), meta.iter().map(|m| (m.uid, m.size)).collect())
        };
        if !link.is_empty() {
            let db = self.db()?;
            for (m, eml_id) in &link {
                if db.location_insert(
                    mb.id,
                    state.uid_validity,
                    m.uid,
                    eml_id,
                    m.flags.0,
                    None,
                    m.gm_msgid,
                )? {
                    report.new_locations += 1;
                    report.linked += 1;
                }
            }
        }
        let mut pending = sizes.len() as u32;
        let mut done_here = 0;
        progress(SyncProgress {
            mailbox_index: index,
            mailbox_count: count,
            downloaded: 0,
            pending,
        });
        for batch in batches(&sizes) {
            let messages = session.fetch_messages(&batch, gmail).await?;
            for m in &messages {
                let (eml_id, fresh) = self.store_message(account_id, &m.raw)?;
                if fresh {
                    report.downloaded += 1;
                } else {
                    report.deduplicated += 1;
                }
                if self.db()?.location_insert(
                    mb.id,
                    state.uid_validity,
                    m.uid,
                    &eml_id,
                    m.flags.0,
                    m.internal_date,
                    m.gm_msgid,
                )? {
                    report.new_locations += 1;
                }
                done_here += 1;
            }
            pending = pending.saturating_sub(batch.len() as u32);
            progress(SyncProgress {
                mailbox_index: index,
                mailbox_count: count,
                downloaded: done_here,
                pending,
            });
        }
        report.timing.fetch += ms(t);
        let mut db = self.db()?;
        if let Some(present) = &present {
            report.gone += db.locations_reconcile(mb.id, state.uid_validity, present)?;
        }
        db.mailbox_set_state(mb.id, state.uid_validity, state.uid_next)?;
        let stored = db.locations_present(mb.id, state.uid_validity)?;
        drop(db);
        // Aberta sem motivo: o estado é o mesmo da última vez.
        if unchanged(mb, Some(&state), stored) && new.is_empty() && present.is_none() {
            report.needless_open.push(summary.map(|s| {
                (
                    i64::from(s.exists) - i64::from(state.exists),
                    i64::from(s.uid_next.unwrap_or(0)) - i64::from(state.uid_next.unwrap_or(0)),
                )
            }));
        }
        // O resumo é de antes da abertura: se algo entrou no meio, o próximo
        // resumo vem diferente e a pasta é aberta de novo.
        let mut seen = self.seen()?;
        match summary {
            Some(s) if stored == state.exists => {
                seen.summaries.insert(
                    mb.id,
                    Summary {
                        state: *s,
                        stored,
                        at: Instant::now(),
                    },
                );
            }
            _ => {
                seen.summaries.remove(&mb.id);
            }
        }
        Ok(())
    }

    async fn sync_pop3(
        &self,
        account_id: &str,
        session: &mut Pop3Session,
        progress: &(dyn Fn(SyncProgress) + Send + Sync),
    ) -> Result<SyncReport, EngineError> {
        let mut report = SyncReport::default();
        let list = session.uidl().await?;
        if !list.reliable {
            report.pop3_uidl_unreliable = true;
            self.db()?.mail_account_mark_uidl_unreliable(account_id)?;
        }
        let known = self.db()?.pop3_known(account_id)?;
        // UIDL repetido não identifica a mensagem: baixar sempre e deixar a
        // deduplicação por conteúdo decidir. Nunca pular pelo UIDL ambíguo.
        let mut seen = HashSet::new();
        let dup: HashSet<&str> = list
            .entries
            .iter()
            .filter(|e| !seen.insert(e.uidl.as_str()))
            .map(|e| e.uidl.as_str())
            .collect();
        let todo: Vec<_> = list
            .entries
            .iter()
            .filter(|e| dup.contains(e.uidl.as_str()) || !known.contains(&e.uidl))
            .collect();
        let total = todo.len() as u32;
        for (i, e) in todo.into_iter().enumerate() {
            let raw = session.retr(e.msgno).await?;
            let (eml_id, fresh) = self.store_message(account_id, &raw)?;
            if fresh {
                report.downloaded += 1;
            } else {
                report.deduplicated += 1;
            }
            if self.db()?.pop3_insert(account_id, &e.uidl, &eml_id)? {
                report.new_locations += 1;
            }
            let done = i as u32 + 1;
            progress(SyncProgress {
                mailbox_index: 0,
                mailbox_count: 1,
                downloaded: done,
                pending: total - done,
            });
        }
        let present: HashSet<String> = list.entries.iter().map(|e| e.uidl.clone()).collect();
        report.gone = self.db()?.pop3_reconcile(account_id, &present)?;
        report.mailboxes_synced = 1;
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batches_split_by_count_and_size() {
        let many: Vec<(u32, Option<u32>)> = (1..=120).map(|u| (u, Some(1000))).collect();
        let b = batches(&many);
        assert_eq!(b.iter().map(Vec::len).collect::<Vec<_>>(), vec![50, 50, 20]);

        let big = vec![(1, Some(10_000_000)), (2, Some(10_000_000)), (3, None)];
        let b = batches(&big);
        assert_eq!(b, vec![vec![1], vec![2, 3]]);
        // Uma mensagem maior que o teto vai sozinha, nunca é pulada.
        assert_eq!(batches(&[(9, Some(u32::MAX))]), vec![vec![9]]);
        assert!(batches(&[]).is_empty());
    }

    #[test]
    fn virtual_and_unselectable_mailboxes_are_skipped() {
        let row = |role: Option<&str>, selectable: bool| MailboxRow {
            modseq: None,
            id: 1,
            name: "x".into(),
            delimiter: None,
            role: role.map(str::to_string),
            selectable,
            user_role: None,
            sync_enabled: true,
            uid_validity: None,
            uid_next: None,
            present: true,
            last_sync_at: None,
        };
        for gmail in [false, true] {
            assert!(should_sync(&row(Some("inbox"), true), gmail));
            assert!(should_sync(&row(Some("trash"), true), gmail));
            assert!(should_sync(&row(None, true), gmail));
            assert!(!should_sync(&row(Some("flagged"), true), gmail));
            assert!(!should_sync(&row(None, false), gmail));
        }
        // "Todos os e-mails" só no Gmail, onde há X-GM-MSGID para não baixar de novo.
        assert!(!should_sync(&row(Some("all"), true), false));
        assert!(should_sync(&row(Some("all"), true), true));
    }

    #[test]
    fn only_a_provably_identical_mailbox_is_skipped() {
        let mb = |validity, next| MailboxRow {
            modseq: None,
            id: 1,
            name: "x".into(),
            delimiter: None,
            role: None,
            selectable: true,
            user_role: None,
            sync_enabled: true,
            uid_validity: validity,
            uid_next: next,
            present: true,
            last_sync_at: None,
        };
        let remote = |uid_validity, uid_next, exists| MailboxState {
            modseq: None,
            uid_validity,
            uid_next,
            exists,
        };
        let done = mb(Some(7), Some(10));
        assert!(unchanged(&done, Some(&remote(7, Some(10), 5)), 5));
        assert!(!unchanged(&done, Some(&remote(7, Some(11), 6)), 5), "nova");
        assert!(
            !unchanged(&done, Some(&remote(7, Some(11), 5)), 5),
            "entrou e saiu"
        );
        assert!(
            !unchanged(&done, Some(&remote(7, Some(10), 4)), 5),
            "removida"
        );
        assert!(
            !unchanged(&done, Some(&remote(7, Some(10), 5)), 4),
            "falta baixar"
        );
        assert!(
            !unchanged(&done, Some(&remote(8, Some(10), 5)), 5),
            "UIDVALIDITY"
        );
        assert!(!unchanged(&done, None, 5), "sem resposta");
        assert!(
            !unchanged(&done, Some(&remote(7, None, 5)), 5),
            "sem UIDNEXT"
        );
        assert!(!unchanged(&mb(Some(7), None), Some(&remote(7, None, 0)), 0));
        assert!(!unchanged(&mb(None, None), Some(&remote(7, Some(1), 0)), 0));

        // Resumo que não bate com a pasta aberta, mas é sempre o mesmo.
        let seen = Summary {
            state: remote(7, Some(10), 6),
            stored: 5,
            at: Instant::now(),
        };
        assert!(seen.still_holds(Some(&remote(7, Some(10), 6)), 5));
        assert!(!seen.still_holds(Some(&remote(7, Some(11), 7)), 5), "nova");
        assert!(
            !seen.still_holds(Some(&remote(7, Some(10), 5)), 5),
            "removida"
        );
        assert!(
            !seen.still_holds(Some(&remote(7, Some(10), 6)), 4),
            "falta baixar"
        );
        assert!(!seen.still_holds(Some(&remote(8, Some(10), 6)), 5));
        assert!(!seen.still_holds(None, 5), "sem resposta");
    }

    #[test]
    fn gmail_links_only_same_id_and_same_size() {
        let meta = |uid, size, gm| RemoteMeta {
            uid,
            size,
            flags: Default::default(),
            gm_msgid: gm,
        };
        let stored = |gm: u64| -> Result<Option<(String, u64)>, EngineError> {
            Ok(match gm {
                10 => Some(("a".into(), 500)),
                11 => Some(("b".into(), 700)),
                _ => None,
            })
        };
        let (link, fetch) = split_linkable(
            vec![
                meta(1, Some(500), Some(10)), // guardada, mesmo tamanho: liga
                meta(2, Some(701), Some(11)), // tamanho diferente: baixa
                meta(3, Some(100), Some(12)), // id desconhecido: baixa
                meta(4, Some(500), None),     // sem id: baixa
                meta(5, None, Some(10)),      // sem tamanho: baixa
            ],
            stored,
        )
        .unwrap();
        assert_eq!(
            link.iter()
                .map(|(m, e)| (m.uid, e.as_str()))
                .collect::<Vec<_>>(),
            vec![(1, "a")]
        );
        assert_eq!(
            fetch.iter().map(|f| f.0).collect::<Vec<_>>(),
            vec![2, 3, 4, 5]
        );
    }
}
