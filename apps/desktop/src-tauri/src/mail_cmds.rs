//! Commands das contas reais (Fase 2): cadastro, teste de conexão,
//! sincronização e envio. A senha atravessa o IPC só no cadastro/teste
//! (digitada pelo usuário) e vai direto para o cofre do SO; nunca é
//! devolvida à UI, gravada em arquivo ou registrada em log.
//!
//! Eventos são só contagens e códigos (`mail_sync_progress`, `mail_sync_done`,
//! `mail_queue_done`, `mail_outgoing_recovered`, `mail_accounts_changed`,
//! `mail_actions_done`, `mail_index_progress`, `conversations_changed`).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mailflow_core::ConversationAction;
use mailflow_core::account::{AccountSettings, IncomingProtocol, MailAccount};
use mailflow_engine::{
    ActionReport, ConnectionCheck, Engine, EngineError, IndexProgress, OutgoingDraft, QueueReport,
    Queued, QueuedMany, Secrets, SyncReport,
};
use mailflow_storage::mail::{AccountCounts, MailboxRow, OutgoingRow};
use mailflow_storage::stored::StoredAccount;
use mailflow_vault::{SecretKind, SecretRef, Vault, VaultError};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;
use crate::commands::CmdError;

/// Repetição automática da fila e sincronização periódica.
const QUEUE_TICK: Duration = Duration::from_secs(60);
const SYNC_EVERY_SECS: i64 = 15 * 60;

pub type VaultCell = Arc<OnceLock<Result<Vault, VaultError>>>;

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Senhas lidas do cofre do SO no momento do uso.
pub struct VaultSecrets(pub VaultCell);

impl VaultSecrets {
    fn vault(&self) -> Result<&Vault, EngineError> {
        self.0
            .get_or_init(Vault::native)
            .as_ref()
            .map_err(|_| EngineError::Vault)
    }
}

impl Secrets for VaultSecrets {
    fn password(&self, account_id: &str) -> Result<String, EngineError> {
        let r = SecretRef::new(account_id, SecretKind::Password).map_err(|_| EngineError::Vault)?;
        self.vault()?
            .get(&r)
            .map_err(|_| EngineError::Vault)?
            .ok_or(EngineError::MissingSecret)
    }
}

impl From<EngineError> for CmdError {
    fn from(e: EngineError) -> Self {
        let message = match &e {
            EngineError::Core(c) => return CmdError::from_core(c),
            EngineError::Mail(m) => m.to_string(),
            EngineError::MissingSecret => {
                "A senha desta conta não está no cofre do sistema. Edite a conta e informe a senha de novo.".into()
            }
            EngineError::Vault => "O cofre de credenciais do sistema não está disponível.".into(),
            EngineError::Poisoned => "Estado interno indisponível. Reinicie o MailFlow.".into(),
            other => other.to_string(),
        };
        CmdError::new(e.code(), message)
    }
}

fn vault_err(e: VaultError) -> CmdError {
    CmdError::new(e.code(), e.to_string())
}

type Res<T> = Result<T, CmdError>;

/// Contas com sincronização em andamento (evita duas ao mesmo tempo).
#[derive(Default, Clone)]
pub struct Busy(Arc<Mutex<HashSet<String>>>);

pub struct BusyGuard(Busy, String);

impl Busy {
    fn try_take(&self, id: &str) -> Option<BusyGuard> {
        let mut g = self.0.lock().ok()?;
        g.insert(id.to_string())
            .then(|| BusyGuard(self.clone(), id.to_string()))
    }

    /// Reserva a conta: sincronização e ações do usuário esperam.
    pub fn take_account(&self, id: &str) -> Option<BusyGuard> {
        self.try_take(id)
    }

    fn contains(&self, id: &str) -> bool {
        self.0.lock().map(|g| g.contains(id)).unwrap_or(false)
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        if let Ok(mut g) = self.0.0.lock() {
            g.remove(&self.1);
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AccountView {
    #[serde(flatten)]
    account: MailAccount,
    last_sync_at: Option<i64>,
    last_error: Option<String>,
    pop3_uidl_reliable: bool,
    counts: AccountCounts,
    syncing: bool,
}

#[derive(Debug, Clone, Serialize)]
struct SyncDone<'a> {
    account_id: &'a str,
    error: Option<&'static str>,
    report: Option<&'a SyncReport>,
}

#[derive(Debug, Clone, Serialize)]
struct ProgressEvent<'a> {
    account_id: &'a str,
    #[serde(flatten)]
    progress: mailflow_engine::SyncProgress,
}

fn engine(state: &State<'_, AppState>) -> Engine {
    state.engine.clone()
}

fn secrets<'a>(state: &'a State<'_, AppState>) -> Res<&'a Vault> {
    state
        .vault
        .get_or_init(Vault::native)
        .as_ref()
        .map_err(|e| vault_err(*e))
}

fn check_password(p: &str) -> Res<()> {
    if p.is_empty() || p.len() > 1024 || p.contains(['\r', '\n', '\0']) {
        return Err(CmdError::new("invalid_input", "Senha inválida.".into()));
    }
    Ok(())
}

/// Lê a impressão digital SHA-256 do certificado de um servidor TLS, para o
/// usuário decidir se confia nele (servidor próprio, autoassinado). Só a
/// confirmação explícita na UI grava `TlsTrust::Pinned`.
#[tauri::command]
pub async fn mail_certificate_probe(host: String, port: u16) -> Res<String> {
    let cfg = mailflow_core::account::ServerConfig {
        host,
        port,
        security: mailflow_core::account::Security::Tls,
        username: "x".into(),
        trust: mailflow_core::account::TlsTrust::Platform,
    }
    .validate()?;
    mailflow_mail::tls::probe_fingerprint(&cfg.host, cfg.port)
        .await
        .map_err(|e| CmdError::from(EngineError::Mail(e)))
}

#[tauri::command]
pub async fn mail_accounts(state: State<'_, AppState>) -> Res<Vec<AccountView>> {
    let store = state
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?;
    let rows = store.mail_accounts()?;
    rows.into_iter()
        .map(|r| {
            let counts = store.mail_account_counts(&r.account.id)?;
            let syncing = state.mail_busy.contains(&r.account.id);
            Ok(AccountView {
                account: r.account,
                last_sync_at: r.last_sync_at,
                last_error: r.last_error,
                pop3_uidl_reliable: r.pop3_uidl_reliable,
                counts,
                syncing,
            })
        })
        .collect()
}

/// Páginas do Google para criar a senha de app. Endereços fixos: a interface
/// só diz qual das duas.
#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountHelp {
    Security,
    AppPasswords,
}

#[tauri::command]
pub async fn mail_account_help(page: AccountHelp) -> Res<()> {
    let url = match page {
        AccountHelp::Security => "https://myaccount.google.com/security",
        AccountHelp::AppPasswords => "https://myaccount.google.com/apppasswords",
    };
    if crate::drive_cmds::open_browser(url) {
        Ok(())
    } else {
        Err(crate::drive_cmds::no_browser())
    }
}

#[tauri::command]
pub async fn mail_account_check(
    settings: AccountSettings,
    password: String,
) -> Res<ConnectionCheck> {
    check_password(&password)?;
    Ok(Engine::check_connection(&settings, &password).await?)
}

/// Cria a conta e guarda a senha no cofre. Se o cofre falhar, a conta não fica.
#[tauri::command]
pub async fn mail_account_add(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AccountSettings,
    password: String,
) -> Res<MailAccount> {
    check_password(&password)?;
    let vault = secrets(&state)?;
    let account = engine(&state).create_account(&settings, now())?;
    let r = SecretRef::new(&account.id, SecretKind::Password).map_err(vault_err)?;
    if let Err(e) = vault.set(&r, &password) {
        let _ = state
            .store
            .lock()
            .map(|s| s.mail_account_remove(&account.id));
        return Err(vault_err(e));
    }
    let _ = app.emit("mail_accounts_changed", ());
    Ok(account)
}

/// Atualiza a configuração; `password` só quando o usuário digitou uma nova.
#[tauri::command]
pub async fn mail_account_update(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    settings: AccountSettings,
    password: Option<String>,
) -> Res<()> {
    if let Some(p) = &password {
        check_password(p)?;
    }
    engine(&state).update_account(&id, &settings)?;
    if let Some(p) = password {
        let r = SecretRef::new(&id, SecretKind::Password).map_err(vault_err)?;
        secrets(&state)?.set(&r, &p).map_err(vault_err)?;
    }
    let _ = app.emit("mail_accounts_changed", ());
    Ok(())
}

/// Desconecta a conta e apaga a senha do cofre. Mensagens locais ficam.
#[tauri::command]
pub async fn mail_account_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Res<()> {
    state
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?
        .mail_account_remove(&id)?;
    let r = SecretRef::new(&id, SecretKind::Password).map_err(vault_err)?;
    secrets(&state)?.delete(&r).map_err(vault_err)?;
    let _ = app.emit("mail_accounts_changed", ());
    Ok(())
}

#[tauri::command]
pub async fn mail_mailboxes(state: State<'_, AppState>, id: String) -> Res<Vec<MailboxRow>> {
    let store = state
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?;
    Ok(store.mailboxes(&id)?)
}

#[derive(Debug, Clone, Serialize)]
pub struct FolderChoice {
    pub id: i64,
    pub label: String,
}

/// Pasta que faz um papel na conta e quem disse isso.
#[derive(Debug, Clone, Serialize)]
pub struct FolderRole {
    pub id: i64,
    pub label: String,
    /// Indicada pelo usuário; senão, informada pelo servidor.
    pub chosen: bool,
}

/// Lixeira e Arquivo da conta, e as pastas que podem ser indicadas.
#[derive(Debug, Clone, Serialize)]
pub struct AccountFolders {
    pub trash: Option<FolderRole>,
    pub archive: Option<FolderRole>,
    pub options: Vec<FolderChoice>,
}

fn account_folders(rows: &[MailboxRow]) -> AccountFolders {
    let label = |m: &MailboxRow| mailflow_mail::imap::decode_mailbox_name(&m.name);
    let find = |role: &str| {
        rows.iter()
            .find(|m| m.present && m.selectable && m.role.as_deref() == Some(role))
            .map(|m| FolderRole {
                id: m.id,
                label: label(m),
                chosen: m.user_role.as_deref() == Some(role),
            })
    };
    AccountFolders {
        trash: find("trash"),
        // No Gmail, arquivar é ficar só em "Todos os e-mails".
        archive: find("archive").or_else(|| find("all")),
        options: rows
            .iter()
            .filter(|m| m.present && m.selectable && m.role.is_none())
            .map(|m| FolderChoice {
                id: m.id,
                label: label(m),
            })
            .collect(),
    }
}

#[tauri::command]
pub async fn mail_account_folders(state: State<'_, AppState>, id: String) -> Res<AccountFolders> {
    let store = state
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?;
    Ok(account_folders(&store.mailboxes(&id)?))
}

/// Indica (ou desfaz, com `mailbox_id` nulo) a pasta de Lixeira ou de Arquivo.
#[tauri::command]
pub async fn mail_folder_role_set(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    role: String,
    mailbox_id: Option<i64>,
) -> Res<()> {
    state
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?
        .mailbox_set_role(&id, &role, mailbox_id)?;
    // Conversa que só está na Lixeira sai da lista.
    spawn_index_soon(&app, &engine(&state), &state.mail_busy, &id);
    let _ = app.emit("mail_accounts_changed", ());
    Ok(())
}

/// Contas desconectadas e importados que continuam guardados aqui.
#[tauri::command]
pub async fn stored_accounts(state: State<'_, AppState>) -> Res<Vec<StoredAccount>> {
    let store = state
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?;
    Ok(store.stored_accounts()?)
}

/// Tira da lista ou põe de volta; nenhum arquivo é apagado.
#[tauri::command]
pub async fn stored_account_set(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    on_list: bool,
) -> Res<()> {
    state
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?
        .stored_account_set(&id, on_list)?;
    let _ = app.emit("mail_accounts_changed", ());
    let _ = app.emit("conversations_changed", ());
    Ok(())
}

/// Uma linha por sincronização em `logs/sync.log`: só horário, contagens e
/// tempos. Nunca conta, pasta ou conteúdo.
fn log_sync(app: &AppHandle, r: &SyncReport) {
    use std::io::Write;
    const MAX_LOG: u64 = 256 * 1024;
    let path = app
        .state::<AppState>()
        .profile
        .location
        .root
        .join("logs")
        .join("sync.log");
    let full = std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG);
    let t = &r.timing;
    let line = format!(
        "{} abertas={} sem_mudanca={} novas={} ligadas={} marcas={} sumiram={} erros={} a_toa={} ms: total={} conexao={} estado={} abrir={} abrir_max={} buscar={} baixar={}\n",
        now(),
        r.mailboxes_synced,
        r.mailboxes_unchanged,
        r.new_locations,
        r.linked,
        r.flags_changed,
        r.gone,
        r.mailbox_errors.len(),
        if r.needless_open.is_empty() {
            "0".to_string()
        } else {
            // Diferença (mensagens/UIDNEXT) entre o resumo e a pasta aberta.
            r.needless_open
                .iter()
                .map(|d| d.map_or("sem_resumo".into(), |(m, n)| format!("{m}/{n}")))
                .collect::<Vec<_>>()
                .join(",")
        },
        t.total,
        t.connect,
        t.check,
        t.open,
        t.open_max,
        t.search,
        t.fetch
    );
    // Diagnóstico: falhar aqui não pode atrapalhar a sincronização.
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(!full)
        .truncate(full)
        .open(path)
        .and_then(|mut f| f.write_all(line.as_bytes()));
}

pub async fn run_sync(
    app: &AppHandle,
    engine: &Engine,
    busy: &Busy,
    id: &str,
) -> Result<SyncReport, CmdError> {
    let Some(guard) = busy.try_take(id) else {
        return Err(CmdError::new(
            "busy",
            "Esta conta já está sincronizando.".into(),
        ));
    };
    let progress_app = app.clone();
    let pid = id.to_string();
    let result = engine
        .sync_account(id, &move |p| {
            let _ = progress_app.emit(
                "mail_sync_progress",
                ProgressEvent {
                    account_id: &pid,
                    progress: p,
                },
            );
        })
        .await;
    // Libera a conta antes do evento: quem recarrega a lista ao ouvir
    // `mail_sync_done` não pode mais vê-la como sincronizando.
    drop(guard);
    let _ = app.emit(
        "mail_sync_done",
        SyncDone {
            account_id: id,
            error: result.as_ref().err().map(|e| e.code()),
            report: result.as_ref().ok(),
        },
    );
    if let Ok(r) = &result {
        log_sync(app, r);
        spawn_index(app, engine, busy, id);
    }
    Ok(result?)
}

#[derive(Debug, Clone, Serialize)]
struct IndexProgressEvent<'a> {
    account_id: &'a str,
    #[serde(flatten)]
    progress: IndexProgress,
}

#[derive(Debug, Clone, Serialize)]
struct IndexDone<'a> {
    account_id: &'a str,
    error: Option<&'static str>,
    conversations: u32,
    messages: u32,
    unreadable: u32,
}

/// Atualiza as conversas da conta numa thread de trabalho (lê arquivos).
/// Se já estiver rodando para a conta, não enfileira outra: a próxima
/// sincronização pega o que faltar.
pub fn spawn_index(app: &AppHandle, engine: &Engine, busy: &Busy, id: &str) {
    let Some(guard) = busy.try_take(&format!("index:{id}")) else {
        return;
    };
    let (app, engine, id) = (app.clone(), engine.clone(), id.to_string());
    tauri::async_runtime::spawn_blocking(move || {
        let progress_app = app.clone();
        let pid = id.clone();
        let result = engine.index_account(&id, &move |p| {
            let _ = progress_app.emit(
                "mail_index_progress",
                IndexProgressEvent {
                    account_id: &pid,
                    progress: p,
                },
            );
        });
        drop(guard);
        let done = match &result {
            Ok(r) => IndexDone {
                account_id: &id,
                error: None,
                conversations: r.apply.conversations,
                messages: r.apply.messages,
                unreadable: r.unreadable,
            },
            Err(e) => IndexDone {
                account_id: &id,
                error: Some(e.code()),
                conversations: 0,
                messages: 0,
                unreadable: 0,
            },
        };
        let _ = app.emit("conversations_changed", done);
    });
}

/// Conta com erro de senha ou certificado não fica tentando sozinha.
pub fn needs_user(error: Option<&str>) -> bool {
    matches!(error, Some("auth" | "missing_secret" | "certificate"))
}

/// Espera as conversas da conta ficarem prontas, até 2 min.
#[cfg(target_os = "android")]
pub async fn index_finished(busy: &Busy, id: &str) {
    let key = format!("index:{id}");
    for _ in 0..600 {
        if !busy.contains(&key) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Organiza as conversas assim que a conta estiver livre (ex.: logo depois
/// de um envio, para a mensagem aparecer na conversa). Espera até 2 min.
pub fn spawn_index_soon(app: &AppHandle, engine: &Engine, busy: &Busy, id: &str) {
    let (app, engine, busy, id) = (app.clone(), engine.clone(), busy.clone(), id.to_string());
    tauri::async_runtime::spawn(async move {
        let key = format!("index:{id}");
        for _ in 0..240 {
            if !busy.contains(&key) {
                spawn_index(&app, &engine, &busy, &id);
                return;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    });
}

#[tauri::command]
pub async fn mail_sync(app: AppHandle, state: State<'_, AppState>, id: String) -> Res<SyncReport> {
    run_sync(&app, &engine(&state), &state.mail_busy, &id).await
}

#[derive(Debug, Clone, Serialize)]
struct ActionsDone<'a> {
    account_id: &'a str,
    error: Option<&'static str>,
    report: &'a ActionReport,
}

/// Executa as ações vencidas da conta. Se algo mudou de pasta, sincroniza em
/// seguida para saber onde a mensagem ficou.
async fn run_actions(app: &AppHandle, engine: &Engine, busy: &Busy, id: &str) {
    let Some(guard) = busy.try_take(id) else {
        // Sincronizando: o laço de fundo tenta de novo em até um minuto.
        return;
    };
    let result = engine.run_actions(id, now()).await;
    drop(guard);
    let (report, error) = match result {
        Ok(r) => {
            let e = r.error;
            (r, e)
        }
        Err(e) => (ActionReport::default(), Some(e.code())),
    };
    if report == ActionReport::default() && error.is_none() {
        return;
    }
    let _ = app.emit(
        "mail_actions_done",
        ActionsDone {
            account_id: id,
            error,
            report: &report,
        },
    );
    if report.moved > 0 {
        let _ = run_sync(app, engine, busy, id).await;
    } else if report.failed > 0 {
        spawn_index_soon(app, engine, busy, id);
    }
}

/// Marcar, arquivar, mover para a Lixeira ou restaurar no servidor. Só entra
/// na fila; mover espera o tempo de desfazer.
#[tauri::command]
pub async fn conversation_action(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    action: ConversationAction,
    mailbox_id: Option<i64>,
) -> Res<Queued> {
    let worker = engine(&state);
    let queued = tauri::async_runtime::spawn_blocking(move || {
        worker.queue_action(id, action, mailbox_id, now())
    })
    .await
    .map_err(|_| CmdError::from(EngineError::Poisoned))??;
    run_actions_later(&app, &state, &queued);
    Ok(queued)
}

pub(crate) fn check_bulk(ids: &[i64]) -> Res<()> {
    if ids.len() > mailflow_core::MAX_BULK {
        return Err(CmdError::new("invalid", "Seleção grande demais.".into()));
    }
    Ok(())
}

/// A mesma ação em todas as conversas selecionadas.
#[tauri::command]
pub async fn conversations_action(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<i64>,
    action: ConversationAction,
) -> Res<QueuedMany> {
    check_bulk(&ids)?;
    let worker = engine(&state);
    let queued =
        tauri::async_runtime::spawn_blocking(move || worker.queue_actions(&ids, action, now))
            .await
            .map_err(|_| CmdError::from(EngineError::Poisoned))??;
    for account in &queued.accounts {
        run_account_later(&app, &state, account.clone(), queued.wait);
    }
    Ok(queued)
}

/// Quantos lotes já tinham ido ao servidor; zero: tudo desfeito.
#[tauri::command]
pub async fn conversations_action_undo(
    app: AppHandle,
    state: State<'_, AppState>,
    batches: Vec<i64>,
    archived: Vec<i64>,
) -> Res<u32> {
    check_bulk(&batches)?;
    check_bulk(&archived)?;
    let worker = engine(&state);
    let (late, accounts) =
        tauri::async_runtime::spawn_blocking(move || worker.undo_actions(&batches, &archived))
            .await
            .map_err(|_| CmdError::from(EngineError::Poisoned))??;
    for id in &accounts {
        spawn_index_soon(&app, &engine(&state), &state.mail_busy, id);
    }
    Ok(late)
}

/// Pastas e marcadores do servidor para onde a conversa pode ir. Vazio se a
/// conta não é IMAP ou não está conectada.
#[tauri::command]
pub async fn conversation_move_targets(
    state: State<'_, AppState>,
    id: i64,
) -> Res<Vec<FolderChoice>> {
    let store = state
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?;
    let mut v: Vec<(bool, FolderChoice)> = store
        .move_targets(id)?
        .into_iter()
        .map(|m| {
            let label = mailflow_mail::imap::mailbox_label(
                &m.name,
                m.delimiter.as_deref(),
                m.role.as_deref(),
            );
            (m.role.is_none(), FolderChoice { id: m.id, label })
        })
        .collect();
    v.sort_by_key(|(plain, f)| (*plain, f.label.to_lowercase()));
    Ok(v.into_iter().map(|(_, f)| f).collect())
}

/// Exclui uma mensagem da conversa: vai para a Lixeira do servidor.
#[tauri::command]
pub async fn message_trash(app: AppHandle, state: State<'_, AppState>, id: i64) -> Res<Queued> {
    let worker = engine(&state);
    let queued =
        tauri::async_runtime::spawn_blocking(move || worker.queue_message_trash(id, now()))
            .await
            .map_err(|_| CmdError::from(EngineError::Poisoned))??;
    if let Some(account) = &queued.account_id {
        // Tira a mensagem da conversa já, sem esperar o servidor.
        spawn_index_soon(&app, &engine(&state), &state.mail_busy, account);
    }
    run_actions_later(&app, &state, &queued);
    Ok(queued)
}

/// Vai ao servidor depois do tempo de desfazer. As marcas esperam um pouco
/// para que abrir várias conversas seguidas use uma conexão só.
fn run_actions_later(app: &AppHandle, state: &State<'_, AppState>, queued: &Queued) {
    if let Some(account) = queued.account_id.clone() {
        run_account_later(app, state, account, queued.wait);
    }
}

fn run_account_later(app: &AppHandle, state: &State<'_, AppState>, account: String, wait: i64) {
    const GATHER_SECS: u64 = 3;
    let (app, engine, busy) = (app.clone(), engine(state), state.mail_busy.clone());
    let wait = (wait.max(0) as u64).max(GATHER_SECS);
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        run_actions(&app, &engine, &busy, &account).await;
    });
}

/// Falso: a ação já foi ao servidor e não dá mais para desfazer por aqui.
#[tauri::command]
pub async fn conversation_action_undo(
    app: AppHandle,
    state: State<'_, AppState>,
    batch: Option<i64>,
    archived: Option<i64>,
) -> Res<bool> {
    let engine = engine(&state);
    let (done, account) = engine.undo_action(batch, archived)?;
    if let Some(id) = account {
        spawn_index_soon(&app, &engine, &state.mail_busy, &id);
    }
    Ok(done)
}

#[derive(Debug, Serialize)]
pub struct SendResult {
    pub(crate) queue_id: String,
    pub(crate) report: QueueReport,
}

/// Grava a mensagem, põe na fila e tenta enviar na hora.
#[tauri::command]
pub async fn mail_send(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    draft: OutgoingDraft,
) -> Res<SendResult> {
    let engine = engine(&state);
    let queue_id = engine.enqueue(&id, &draft, now())?;
    let report = engine.process_queue(&id, now()).await?;
    let _ = app.emit("mail_queue_done", (&id, &report));
    Ok(SendResult { queue_id, report })
}

#[tauri::command]
pub async fn mail_outgoing(state: State<'_, AppState>, id: String) -> Res<Vec<OutgoingRow>> {
    Ok(engine(&state).outgoing(&id, 50)?)
}

/// Decisão do usuário sobre envio incerto ou com falha.
#[tauri::command]
pub async fn mail_outgoing_decide(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
    queue_id: String,
    resend: bool,
) -> Res<QueueReport> {
    let engine = engine(&state);
    engine.decide_outgoing(&queue_id, resend)?;
    if !resend {
        return Ok(QueueReport::default());
    }
    let report = engine.process_queue(&account_id, now()).await?;
    let _ = app.emit("mail_queue_done", (&account_id, &report));
    Ok(report)
}

/// Entre tentativas de voltar a ouvir uma caixa.
const WATCH_RETRY: Duration = Duration::from_secs(60);
const WATCH_RETRY_MAX: Duration = Duration::from_secs(15 * 60);

/// Uma caixa ouvida: aborta quando a conta sai ou muda.
struct Watch {
    settings: AccountSettings,
    task: tauri::async_runtime::JoinHandle<()>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Mantém uma conexão por conta IMAP esperando o aviso do servidor (IDLE). O
/// aviso só antecipa a sincronização; sem ele, vale a de 15 em 15 minutos.
fn watch_accounts(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut open: HashMap<String, Watch> = HashMap::new();
        loop {
            let accounts = match app.state::<AppState>().store.lock() {
                Ok(s) => s.mail_accounts().unwrap_or_default(),
                Err(_) => return,
            };
            let wanted: HashMap<_, _> = accounts
                .into_iter()
                .filter(|a| {
                    a.account.enabled
                        && a.last_sync_at.is_some()
                        && a.account.settings.incoming_protocol == IncomingProtocol::Imap
                        && !needs_user(a.last_error.as_deref())
                })
                .map(|a| (a.account.id, a.account.settings))
                .collect();
            open.retain(|id, w| wanted.get(id) == Some(&w.settings));
            for (id, settings) in wanted {
                open.entry(id.clone()).or_insert_with(|| Watch {
                    settings,
                    task: tauri::async_runtime::spawn(watch(app.clone(), id)),
                });
            }
            tokio::time::sleep(QUEUE_TICK).await;
        }
    });
}

async fn watch(app: AppHandle, id: String) {
    let engine = app.state::<AppState>().engine.clone();
    let waiting = Arc::new(AtomicBool::new(false));
    let mut pause = WATCH_RETRY;
    loop {
        let started = Instant::now();
        let news = || {
            // Vários avisos seguidos viram uma sincronização só.
            if waiting.swap(true, Ordering::SeqCst) {
                return;
            }
            let (app, id, waiting) = (app.clone(), id.clone(), Arc::clone(&waiting));
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(1)).await;
                for _ in 0..40 {
                    waiting.store(false, Ordering::SeqCst);
                    let st = app.state::<AppState>();
                    let r = run_sync(&app, &st.engine, &st.mail_busy, &id).await;
                    // Já havia outra em andamento, que pode ter passado desta pasta.
                    if !r.is_err_and(|e| e.code() == "busy") {
                        return;
                    }
                    tokio::time::sleep(Duration::from_secs(3)).await;
                }
            });
        };
        if let Ok(false) = engine.watch_inbox(&id, &news).await {
            return;
        }
        if started.elapsed() > WATCH_RETRY_MAX {
            pause = WATCH_RETRY;
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(WATCH_RETRY_MAX);
    }
}

/// No início: itens que estavam sendo enviados viram incertos; depois um
/// laço leve repete a fila e sincroniza contas paradas há mais de 15 min.
pub fn start_background(app: &AppHandle) {
    let st = app.state::<AppState>();
    let recovered = st
        .store
        .lock()
        .ok()
        .and_then(|s| s.outgoing_recover().ok())
        .unwrap_or(0);
    if let Ok(s) = st.store.lock() {
        let _ = s.actions_recover();
    }
    if recovered > 0 {
        let _ = app.emit("mail_outgoing_recovered", recovered);
    }
    let (engine, busy, store, handle) = (
        st.engine.clone(),
        st.mail_busy.clone(),
        Arc::clone(&st.store),
        app.clone(),
    );
    // Conversas de mensagens já guardadas (ex.: baixadas antes da Fase 3).
    if let Ok(s) = store.lock() {
        for id in s.indexable_accounts().unwrap_or_default() {
            spawn_index(&handle, &engine, &busy, &id);
        }
    }
    watch_accounts(app);
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(QUEUE_TICK).await;
            let accounts = match store.lock() {
                Ok(s) => s.mail_accounts().unwrap_or_default(),
                Err(_) => return,
            };
            for a in accounts.iter().filter(|a| a.account.enabled) {
                let id = &a.account.id;
                if let Ok(r) = engine.process_queue(id, now()).await
                    && r != QueueReport::default()
                {
                    let _ = handle.emit("mail_queue_done", (id, &r));
                }
                let stale = a.last_sync_at.is_none_or(|t| now() - t >= SYNC_EVERY_SECS);
                let blocked = needs_user(a.last_error.as_deref());
                if !blocked && engine.has_due_actions(id, now()).unwrap_or(false) {
                    run_actions(&handle, &engine, &busy, id).await;
                }
                if stale && !blocked {
                    let _ = run_sync(&handle, &engine, &busy, id).await;
                }
            }
        }
    });
}
