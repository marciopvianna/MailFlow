//! Commands IPC. Todos são `async` para não bloquear a thread principal da
//! janela; o acesso ao banco é serializado pelo Mutex do estado.
//! Entradas são validadas no core/storage; erros saem como `{code, message}`.

use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

use mailflow_core::{
    Account, ConversationQuery, ConversationSummary, CoreError, DatasetInfo, Folder, Invite,
    InviteResponse, MessageItem, Page, SearchHit, Settings,
};
use mailflow_storage::{SeedConfig, Store, synthetic};
use serde::Serialize;
use tauri::State;

use crate::AppState;

#[derive(Debug, Serialize)]
pub struct CmdError {
    code: &'static str,
    message: String,
}

impl From<CoreError> for CmdError {
    fn from(e: CoreError) -> Self {
        // Detalhes internos de armazenamento não vão para a UI.
        let message = match &e {
            CoreError::Storage(_) => "Falha no armazenamento local.".to_string(),
            other => other.to_string(),
        };
        CmdError {
            code: e.code(),
            message,
        }
    }
}

type Res<T> = Result<T, CmdError>;

fn with_store<T>(
    state: &State<'_, AppState>,
    f: impl FnOnce(&mut Store) -> Result<T, CoreError>,
) -> Res<T> {
    let mut guard = state.store.lock().map_err(|_| CmdError {
        code: "storage",
        message: "Banco indisponível.".into(),
    })?;
    f(&mut guard).map_err(CmdError::from)
}

fn env_u32(name: &str) -> Option<u32> {
    std::env::var(name).ok()?.parse().ok()
}

/// Garante que existe uma base (sintética na Fase 0) e devolve o resumo.
/// MAILFLOW_NO_SEED=1 mantém o banco vazio (cenário "sem contas").
#[tauri::command]
pub async fn dataset_ensure(state: State<'_, AppState>, tz_offset_min: i32) -> Res<DatasetInfo> {
    if !(-14 * 60..=14 * 60).contains(&tz_offset_min) {
        return Err(CoreError::InvalidInput("fuso horário".into()).into());
    }
    with_store(&state, |s| {
        if s.is_empty()? && std::env::var_os("MAILFLOW_NO_SEED").is_none() {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let cfg = SeedConfig {
                accounts: env_u32("MAILFLOW_SEED_ACCOUNTS").unwrap_or(3).clamp(1, 3),
                messages: env_u32("MAILFLOW_SEED_MESSAGES")
                    .unwrap_or(50_000)
                    .min(500_000),
                now,
                tz_offset_min,
                ..SeedConfig::default()
            };
            synthetic::seed(s, &cfg)?;
        }
        s.dataset_info()
    })
}

#[tauri::command]
pub async fn accounts_list(state: State<'_, AppState>) -> Res<Vec<Account>> {
    with_store(&state, |s| s.accounts_list())
}

#[tauri::command]
pub async fn conversations_list(
    state: State<'_, AppState>,
    query: ConversationQuery,
) -> Res<Page<ConversationSummary>> {
    with_store(&state, |s| s.conversations_list(&query))
}

#[tauri::command]
pub async fn conversation_get(state: State<'_, AppState>, id: i64) -> Res<ConversationSummary> {
    with_store(&state, |s| s.conversation_get(id))
}

#[tauri::command]
pub async fn messages_page(
    state: State<'_, AppState>,
    conversation_id: i64,
    cursor: Option<String>,
    limit: u32,
) -> Res<Page<MessageItem>> {
    with_store(&state, |s| {
        s.messages_page(conversation_id, cursor.as_deref(), limit)
    })
}

#[tauri::command]
pub async fn folders_list(state: State<'_, AppState>) -> Res<Vec<Folder>> {
    with_store(&state, |s| s.folders_list())
}

#[tauri::command]
pub async fn folder_create(
    state: State<'_, AppState>,
    name: String,
    parent_id: Option<i64>,
) -> Res<Folder> {
    with_store(&state, |s| s.folder_create(&name, parent_id))
}

#[tauri::command]
pub async fn folder_rename(state: State<'_, AppState>, id: i64, name: String) -> Res<Folder> {
    with_store(&state, |s| s.folder_rename(id, &name))
}

#[tauri::command]
pub async fn search(
    state: State<'_, AppState>,
    query: String,
    cursor: Option<String>,
    limit: u32,
) -> Res<Page<SearchHit>> {
    with_store(&state, |s| s.search(&query, cursor.as_deref(), limit))
}

#[tauri::command]
pub async fn invites_range(state: State<'_, AppState>, from: i64, to: i64) -> Res<Vec<Invite>> {
    with_store(&state, |s| s.invites_range(from, to))
}

/// Fase 0: só grava o estado local sintético. Nenhum e-mail é enviado.
#[tauri::command]
pub async fn invite_respond(
    state: State<'_, AppState>,
    invite_id: i64,
    response: Option<InviteResponse>,
) -> Res<Invite> {
    with_store(&state, |s| s.invite_respond(invite_id, response))
}

#[tauri::command]
pub async fn settings_get(state: State<'_, AppState>) -> Res<Settings> {
    with_store(&state, |s| s.settings_get())
}

#[tauri::command]
pub async fn settings_update(state: State<'_, AppState>, settings: Settings) -> Res<Settings> {
    with_store(&state, |s| s.settings_update(&settings))
}

#[tauri::command]
pub async fn bench_enabled(state: State<'_, AppState>) -> Res<bool> {
    Ok(state.bench.is_some())
}

/// Registra uma marca de tempo do roteiro de benchmark.
/// Linha: `rótulo<TAB>ms desde o início do processo<TAB>unix ms`.
#[tauri::command]
pub async fn bench_mark(state: State<'_, AppState>, label: String) -> Res<()> {
    let Some(file) = &state.bench else {
        return Ok(());
    };
    if label.is_empty()
        || label.len() > 40
        || !label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(CoreError::InvalidInput("rótulo".into()).into());
    }
    let unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let line = format!(
        "{label}\t{}\t{unix_ms}\n",
        state.started.elapsed().as_millis()
    );
    if let Ok(mut f) = file.lock() {
        let _ = f.write_all(line.as_bytes());
        let _ = f.flush();
    }
    Ok(())
}
