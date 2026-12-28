//! Commands IPC. Todos são `async` para não bloquear a thread principal da
//! janela; o acesso ao banco é serializado pelo Mutex do estado.
//! Entradas são validadas no core/storage; erros saem como `{code, message}`.

#[cfg(desktop)]
use mailflow_core::lang::tr;
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

use mailflow_core::{
    Account, Attachment, ConversationPatch, ConversationQuery, ConversationSummary, CoreError,
    DatasetInfo, Folder, Invite, InviteResponse, MessageItem, Page, SearchPage, SearchQuery,
    ServerFolder, Settings,
};
use mailflow_mail::{compose, designed, mime};
use mailflow_storage::contacts::Contact;
use mailflow_storage::eml::{EmlRef, EmlStats, RecoveryReport};
use mailflow_storage::mail::OutgoingState;
use mailflow_storage::profile::{self, DataMode, LocationIssue};
use mailflow_storage::{SeedConfig, Store, synthetic};
use mailflow_vault::{Vault, VaultStatus, unavailable_status};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::AppState;
use crate::mail_cmds::spawn_index_soon;

#[derive(Debug, Serialize)]
pub struct CmdError {
    code: &'static str,
    message: String,
}

impl CmdError {
    pub(crate) fn new(code: &'static str, message: String) -> Self {
        CmdError { code, message }
    }

    pub(crate) fn code(&self) -> &'static str {
        self.code
    }

    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    pub(crate) fn from_core(e: &CoreError) -> Self {
        // Detalhes internos de armazenamento não vão para a UI.
        let message = match e {
            CoreError::Storage(_) => "Falha no armazenamento local.".to_string(),
            other => other.to_string(),
        };
        CmdError {
            code: e.code(),
            message,
        }
    }
}

impl From<CoreError> for CmdError {
    fn from(e: CoreError) -> Self {
        CmdError::from_core(&e)
    }
}

type Res<T> = Result<T, CmdError>;

pub(crate) fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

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

/// Devolve o resumo do banco. Conversas fictícias só entram num banco vazio e
/// sem contas, e só no desenvolvimento ou a pedido do benchmark
/// (MAILFLOW_SEED_MESSAGES): o app distribuído começa vazio.
/// MAILFLOW_NO_SEED=1 mantém o banco vazio (cenário "sem contas").
#[tauri::command]
pub async fn dataset_ensure(state: State<'_, AppState>, tz_offset_min: i32) -> Res<DatasetInfo> {
    if !(-14 * 60..=14 * 60).contains(&tz_offset_min) {
        return Err(CoreError::InvalidInput("fuso horário".into()).into());
    }
    with_store(&state, |s| {
        // Com conta real, a interface mostra as conversas reais (ADR 0011).
        if s.is_empty()?
            && s.mail_accounts()?.is_empty()
            && std::env::var_os("MAILFLOW_NO_SEED").is_none()
            && (cfg!(debug_assertions) || env_u32("MAILFLOW_SEED_MESSAGES").is_some())
        {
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
pub async fn filter_counts(
    state: State<'_, AppState>,
    query: ConversationQuery,
) -> Res<mailflow_core::FilterCounts> {
    with_store(&state, |s| s.filter_counts(&query))
}

fn folder_dto(r: mailflow_storage::threads::ServerFolderRow) -> ServerFolder {
    let m = r.mailbox;
    ServerFolder {
        id: m.id,
        account_id: m.account_id,
        label: mailflow_mail::imap::mailbox_label(
            &m.name,
            m.delimiter.as_deref(),
            m.role.as_deref(),
        ),
        role: m.role,
        conversations: r.conversations,
        unread: r.unread,
    }
}

/// Ordem: pastas de sistema primeiro, depois marcadores em ordem alfabética.
fn sort_folders(v: &mut [ServerFolder]) {
    const ORDER: [&str; 7] = [
        "inbox", "flagged", "sent", "drafts", "archive", "junk", "trash",
    ];
    let rank = |f: &ServerFolder| {
        f.role
            .as_deref()
            .and_then(|r| ORDER.iter().position(|o| *o == r))
            .unwrap_or(ORDER.len())
    };
    v.sort_by(|a, b| {
        a.account_id
            .cmp(&b.account_id)
            .then(rank(a).cmp(&rank(b)))
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
    });
}

/// Pastas e marcadores do servidor com conversas (filtros da lista).
#[tauri::command]
pub async fn server_folders(state: State<'_, AppState>) -> Res<Vec<ServerFolder>> {
    let rows = with_store(&state, |s| s.server_folder_rows())?;
    let mut v: Vec<ServerFolder> = rows.into_iter().map(folder_dto).collect();
    sort_folders(&mut v);
    Ok(v)
}

/// Pastas do servidor onde a conversa está (painel de contexto).
#[tauri::command]
pub async fn conversation_folders(state: State<'_, AppState>, id: i64) -> Res<Vec<ServerFolder>> {
    let rows = with_store(&state, |s| s.conversation_mailboxes(id))?;
    let mut v: Vec<ServerFolder> = rows
        .into_iter()
        .map(|mailbox| {
            folder_dto(mailflow_storage::threads::ServerFolderRow {
                mailbox,
                conversations: 0,
                unread: 0,
            })
        })
        .collect();
    sort_folders(&mut v);
    Ok(v)
}

/// Pessoa da conversa e a assinatura mais nova dela (painel de contexto).
#[derive(Serialize)]
pub struct Person {
    name: String,
    address: String,
    signature: Option<PersonSignature>,
}

#[derive(Serialize)]
pub struct PersonSignature {
    message_id: i64,
    sent_at: i64,
    #[serde(flatten)]
    fields: mailflow_mail::signature::Signature,
}

/// Quem escreveu na conversa, com os dados da assinatura. Só textos curtos;
/// a assinatura como foi enviada vai pelo visualizador isolado.
#[tauri::command]
pub async fn conversation_people(state: State<'_, AppState>, id: i64) -> Res<Vec<Person>> {
    /// Quantas mensagens de cada pessoa procurar, e quantas no total.
    const EACH: usize = 5;
    const TOTAL: usize = 40;
    let people = with_store(&state, |s| {
        let mut left = TOTAL;
        s.conversation_senders(id, EACH)?
            .into_iter()
            .map(|p| {
                let take = p.messages.len().min(left);
                left -= take;
                let ids: Vec<i64> = p.messages[..take].iter().map(|m| m.0).collect();
                let mut emls = s.messages_eml(&ids)?;
                let refs: Vec<(i64, i64, EmlRef)> = p.messages[..take]
                    .iter()
                    .filter_map(|&(m, at)| Some((m, at, s.eml_ref(&emls.remove(&m)?).ok()?)))
                    .collect();
                Ok((p.name, p.address, refs))
            })
            .collect::<Result<Vec<_>, CoreError>>()
    })?;
    let root = state.profile.location.root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        people
            .into_iter()
            .map(|(name, address, refs)| {
                let signature = refs.into_iter().find_map(|(message_id, sent_at, r)| {
                    let raw = r.read(&root).ok()?;
                    mailflow_mail::signature::of_message(&raw, &name, &address).map(|fields| {
                        PersonSignature {
                            message_id,
                            sent_at,
                            fields,
                        }
                    })
                });
                Person {
                    name,
                    address,
                    signature,
                }
            })
            .collect()
    })
    .await
    .map_err(|_| CmdError::new("internal", "Leitura interrompida.".into()))
}

/// URL da assinatura como foi enviada, no visualizador isolado, e quantas
/// imagens externas ficaram bloqueadas. Remetente confiável já vem com elas.
#[tauri::command]
pub async fn sender_signature_view(
    state: State<'_, AppState>,
    id: i64,
    images: bool,
) -> Res<SignaturePreview> {
    let r = with_store(&state, |s| {
        let eml = s
            .messages_eml(&[id])?
            .remove(&id)
            .ok_or(CoreError::NotFound)?;
        s.eml_ref(&eml)
    })?;
    let root = state.profile.location.root.clone();
    let (from, remote) = tauri::async_runtime::spawn_blocking(move || {
        let raw = r.read(&root).map_err(CmdError::from)?;
        let from = mime::summarize(&raw).from;
        let view = crate::viewer::sender_signature(&raw, false);
        Ok::<_, CmdError>((from, view.map_or(0, |v| v.remote_blocked)))
    })
    .await
    .map_err(|_| CmdError::new("internal", "Leitura interrompida.".into()))??;
    let trusted = match &from {
        Some(a) if remote > 0 => with_store(&state, |s| s.image_sender_trusted(&a.email))?,
        _ => false,
    };
    let load = images || trusted;
    let q = if load { "?images=1" } else { "" };
    Ok(SignaturePreview {
        src: viewer_url(&format!("/signature/{id}{q}")),
        remote_blocked: if load { 0 } else { remote },
    })
}

#[tauri::command]
pub async fn conversation_get(state: State<'_, AppState>, id: i64) -> Res<ConversationSummary> {
    with_store(&state, |s| s.conversation_get(id))
}

/// Fixar, acompanhar ou mover para uma pasta do app.
#[tauri::command]
pub async fn conversation_update(
    state: State<'_, AppState>,
    id: i64,
    patch: ConversationPatch,
) -> Res<ConversationSummary> {
    with_store(&state, |s| s.conversation_update(id, &patch))
}

/// Números das conversas da lista em uso, para "Selecionar todas".
#[tauri::command]
pub async fn conversation_ids(
    state: State<'_, AppState>,
    query: ConversationQuery,
) -> Res<Vec<i64>> {
    with_store(&state, |s| s.conversation_ids(&query))
}

#[tauri::command]
pub async fn conversations_update(
    state: State<'_, AppState>,
    ids: Vec<i64>,
    patch: ConversationPatch,
) -> Res<()> {
    crate::mail_cmds::check_bulk(&ids)?;
    with_store(&state, |s| s.conversations_update(&ids, &patch))
}

#[tauri::command]
pub async fn contacts_list(
    state: State<'_, AppState>,
    text: String,
    known: bool,
    cursor: Option<String>,
    limit: u32,
) -> Res<Page<Contact>> {
    with_store(&state, |s| {
        s.contacts_list(&text, known, cursor.as_deref(), limit)
    })
}

#[tauri::command]
pub async fn contacts_suggest(state: State<'_, AppState>, text: String) -> Res<Vec<Contact>> {
    with_store(&state, |s| s.contacts_suggest(&text))
}

#[tauri::command]
pub async fn contact_conversations(
    state: State<'_, AppState>,
    address: String,
) -> Res<Vec<ConversationSummary>> {
    with_store(&state, |s| s.contact_conversations(&address))
}

/// Cabeçalhos e anexos do original (a janela "Ver original" mostra no topo;
/// o corpo vai só pelo visualizador isolado, nunca pelo IPC).
#[tauri::command]
pub async fn message_original_meta(
    state: State<'_, AppState>,
    id: i64,
) -> Res<mailflow_mail::html::OriginalMeta> {
    let r = with_store(&state, |s| {
        let eml = s
            .messages_eml(&[id])?
            .remove(&id)
            .ok_or(CoreError::NotFound)?;
        s.eml_ref(&eml)
    })?;
    let root = state.profile.location.root.clone();
    let mut meta = tauri::async_runtime::spawn_blocking(move || {
        let raw = r.read(&root).map_err(CmdError::from)?;
        Ok::<_, CmdError>(mailflow_mail::html::original(&raw).meta)
    })
    .await
    .map_err(|_| CmdError::new("internal", "Leitura interrompida.".into()))??;
    if let Some(from) = &meta.from {
        meta.images_trusted = with_store(&state, |s| s.image_sender_trusted(&from.email))?;
    }
    Ok(meta)
}

/// "Sempre carregar deste remetente" (ou deixar de carregar).
#[tauri::command]
pub async fn image_sender_set(
    state: State<'_, AppState>,
    address: String,
    trusted: bool,
) -> Res<()> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    with_store(&state, |s| s.image_sender_set(&address, trusted, now))
}

/// Abre (ou traz à frente) a janela do original de uma mensagem. Mesma pasta
/// e mesmos argumentos do WebView da janela principal.
#[tauri::command]
#[cfg(mobile)]
pub async fn open_original_window(_app: tauri::AppHandle, _id: i64) -> Res<()> {
    // O original abre na própria janela.
    Err(CmdError::new("window", "Não disponível no celular.".into()))
}

#[tauri::command]
#[cfg(desktop)]
pub async fn open_original_window(app: tauri::AppHandle, id: i64) -> Res<()> {
    use tauri::Manager;
    let label = format!("original-{id}");
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(());
    }
    let (dir, args) = crate::webview_env(&app);
    let url = tauri::WebviewUrl::App(format!("index.html?original={id}").into());
    tauri::WebviewWindowBuilder::new(&app, label, url)
        .title(tr(
            "E-mail original — MailFlow",
            "Original email — MailFlow",
            "Correo original — MailFlow",
        ))
        .inner_size(900.0, 800.0)
        .min_inner_size(480.0, 360.0)
        .decorations(false)
        .data_directory(dir)
        .additional_browser_args(&args)
        .build()
        .map_err(|_| CmdError::new("window", "Não foi possível abrir a janela.".into()))?;
    Ok(())
}

#[derive(Serialize)]
pub struct SignaturePreview {
    src: String,
    remote_blocked: u32,
}

/// Prepara a pré-visualização da assinatura HTML (ainda não salva): limpa,
/// guarda em memória e devolve a URL no visualizador isolado. Imagens
/// remotas ficam bloqueadas, como em todo conteúdo exibido.
#[tauri::command]
pub async fn signature_preview(
    state: State<'_, AppState>,
    html: String,
    images: bool,
) -> Res<SignaturePreview> {
    if html.len() > mailflow_core::account::MAX_SIGNATURE_HTML_LEN {
        return Err(CmdError::new(
            "invalid",
            "Assinatura grande demais (máximo de 64 KiB).".into(),
        ));
    }
    // Fora da thread da janela: com `images`, baixa as imagens (até 20 s).
    let (doc, remote_blocked) = tauri::async_runtime::spawn_blocking(move || {
        mailflow_mail::html::signature_preview(&html, images)
    })
    .await
    .map_err(|_| CmdError::new("internal", "Pré-visualização interrompida.".into()))?;
    *state
        .signature_preview
        .lock()
        .map_err(|_| CmdError::new("internal", "Pré-visualização indisponível.".into()))? = doc;
    // O número muda a URL para o iframe recarregar.
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Ok(SignaturePreview {
        src: viewer_url(&format!("/signature-preview/{n}")),
        remote_blocked,
    })
}

/// URL do original no visualizador isolado (a janela monta o iframe). `view`
/// identifica o iframe nos avisos de clique e de altura.
#[tauri::command]
pub fn original_view_url(id: i64, images: bool, view: u32, height: bool) -> String {
    let images = if images { "&images=1" } else { "" };
    let height = if height { "&height=1" } else { "" };
    viewer_url(&format!("/message/{id}?view={view}{images}{height}"))
}

/// Destino de um link do e-mail (`None`: a página de cancelamento). Devolve o
/// endereço, para a janela perguntar; com `open`, abre no navegador. A janela
/// nunca informa o endereço: ele é lido de novo do `.eml`.
#[tauri::command]
pub async fn message_link(
    state: State<'_, AppState>,
    id: i64,
    link: Option<usize>,
    open: bool,
) -> Res<String> {
    let r = with_store(&state, |s| {
        let eml = s
            .messages_eml(&[id])?
            .remove(&id)
            .ok_or(CoreError::NotFound)?;
        s.eml_ref(&eml)
    })?;
    let root = state.profile.location.root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let raw = r.read(&root).map_err(CmdError::from)?;
        let opts = mailflow_mail::html::ViewOptions {
            link_prefix: Some(String::new()),
            ..Default::default()
        };
        let mut o = mailflow_mail::html::original_with(&raw, &opts);
        let url = match link {
            Some(n) if n < o.links.len() => o.links.swap_remove(n),
            Some(_) => return Err(CoreError::NotFound.into()),
            None => o.unsubscribe.ok_or(CoreError::NotFound)?,
        };
        if open && !crate::drive_cmds::open_mail_link(&url) {
            return Err(crate::drive_cmds::no_browser());
        }
        Ok(url)
    })
    .await
    .map_err(|_| CmdError::new("internal", "Leitura interrompida.".into()))?
}

/// Texto completo de uma mensagem real exibido na conversa. O HTML formal
/// fica para o visualizador isolado; aqui só texto.
const MAX_BODY_TEXT: usize = 256 * 1024;

#[tauri::command]
pub async fn messages_page(
    state: State<'_, AppState>,
    conversation_id: i64,
    cursor: Option<String>,
    limit: u32,
) -> Res<Page<MessageItem>> {
    // Lê os .eml fora da trava do banco: só os caminhos são buscados com ela.
    let (mut page, refs) = with_store(&state, |s| {
        let page = s.messages_page(conversation_id, cursor.as_deref(), limit)?;
        let ids: Vec<i64> = page.items.iter().map(|m| m.id).collect();
        let refs: Vec<(i64, Option<EmlRef>)> = s
            .messages_eml(&ids)?
            .into_iter()
            .map(|(id, eml)| (id, s.eml_ref(&eml).ok()))
            .collect();
        Ok((page, refs))
    })?;
    let root = state.profile.location.root.clone();
    let with_eml: std::collections::HashSet<i64> = refs
        .iter()
        .filter(|(_, r)| r.is_some())
        .map(|(id, _)| *id)
        .collect();
    // Só as que têm anexo são lidas de novo atrás da lista completa.
    let with_files: std::collections::HashSet<i64> = page
        .items
        .iter()
        .filter(|m| !m.attachments.is_empty())
        .map(|m| m.id)
        .collect();
    struct Body {
        text: String,
        trimmed: bool,
        files: Option<Vec<Attachment>>,
        designed: Option<String>,
    }
    let mut bodies: std::collections::HashMap<i64, Body> =
        tauri::async_runtime::spawn_blocking(move || {
            refs.into_iter()
                .map(|(id, r)| {
                    let body = r
                        .and_then(|r| r.read(&root).ok())
                        .map(|raw| {
                            let c = mime::conversation_text(&raw, MAX_BODY_TEXT);
                            let files = with_files.contains(&id).then(|| {
                                compose::attachment_list(&raw)
                                    .into_iter()
                                    .map(|a| Attachment {
                                        name: a.name,
                                        size: a.size,
                                    })
                                    .collect()
                            });
                            Body {
                                text: c.text,
                                trimmed: c.trimmed,
                                files,
                                designed: designed::sender_domain(&raw),
                            }
                        })
                        .unwrap_or_else(|| Body {
                            text: "(não foi possível ler esta mensagem do disco)".into(),
                            trimmed: false,
                            files: None,
                            designed: None,
                        });
                    (id, body)
                })
                .collect()
        })
        .await
        .map_err(|_| CmdError::new("internal", "Leitura interrompida.".into()))?;
    for m in &mut page.items {
        m.has_original = with_eml.contains(&m.id);
        if let Some(b) = bodies.remove(&m.id) {
            m.body = b.text;
            m.trimmed = b.trimmed;
            m.designed = b.designed.filter(|_| !m.is_sent);
            if let Some(f) = b.files {
                m.attachments = f;
            }
        }
    }
    Ok(page)
}

/// Texto completo de uma mensagem real (com histórico citado e assinatura),
/// para "Mostrar texto completo". Só texto; o HTML vai para o visualizador isolado.
#[tauri::command]
pub async fn message_full_text(state: State<'_, AppState>, id: i64) -> Res<String> {
    let r = with_store(&state, |s| {
        let eml = s
            .messages_eml(&[id])?
            .remove(&id)
            .ok_or(CoreError::NotFound)?;
        s.eml_ref(&eml)
    })?;
    let root = state.profile.location.root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        r.read(&root)
            .map(|raw| mime::body_text(&raw, MAX_BODY_TEXT))
    })
    .await
    .map_err(|_| CmdError::new("internal", "Leitura interrompida.".into()))?
    .map_err(CmdError::from)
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

#[derive(Debug, Serialize)]
pub struct FolderDeleted {
    folders: u32,
    conversations: u32,
}

/// Exclui a pasta do app e as subpastas; as conversas continuam na lista.
#[tauri::command]
pub async fn folder_delete(state: State<'_, AppState>, id: i64) -> Res<FolderDeleted> {
    let (folders, conversations) = with_store(&state, |s| s.folder_delete(id))?;
    Ok(FolderDeleted {
        folders,
        conversations,
    })
}

/// Tempo máximo lendo `.eml` para montar trechos; o que sobrar fica com a
/// prévia guardada.
const SNIPPET_BUDGET: std::time::Duration = std::time::Duration::from_millis(250);

#[tauri::command]
pub async fn search(state: State<'_, AppState>, query: SearchQuery) -> Res<SearchPage> {
    let (mut page, refs) = with_store(&state, |s| {
        let page = s.search(&query)?;
        let ids: Vec<i64> = page
            .items
            .iter()
            .filter(|h| h.needs_text)
            .map(|h| h.message_id)
            .collect();
        let refs: std::collections::HashMap<i64, EmlRef> = s
            .messages_eml(&ids)?
            .into_iter()
            .filter_map(|(id, eml)| Some((id, s.eml_ref(&eml).ok()?)))
            .collect();
        Ok((page, refs))
    })?;
    if refs.is_empty() {
        return Ok(page);
    }
    // O termo está além da prévia: lê o .eml fora da trava do banco.
    let root = state.profile.location.root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let parsed = mailflow_storage::search::parse(&query.text, query.tz_offset_min);
        let start = std::time::Instant::now();
        for hit in &mut page.items {
            let Some(r) = refs.get(&hit.message_id) else {
                continue;
            };
            if start.elapsed() > SNIPPET_BUDGET {
                break;
            }
            if let Ok(raw) = r.read(&root) {
                let (body, files) = mime::search_text(&raw, mime::MAX_SEARCH_TEXT);
                mailflow_storage::search::refine(hit, &parsed, &body, &files);
            }
        }
        page
    })
    .await
    .map_err(|_| CmdError::new("internal", "Leitura interrompida.".into()))
}

#[tauri::command]
pub async fn unread_conversations(state: State<'_, AppState>) -> Res<u32> {
    with_store(&state, |s| s.unread_conversations())
}

#[tauri::command]
pub async fn invites_range(state: State<'_, AppState>, from: i64, to: i64) -> Res<Vec<Invite>> {
    with_store(&state, |s| s.invites_range(from, to))
}

#[derive(Debug, Serialize)]
pub struct InviteAnswer {
    invite: Invite,
    /// Estado do envio; `None` em convite sintético (nada é enviado).
    state: Option<OutgoingState>,
}

/// Responde ao convite por e-mail (iTIP REPLY, ADR 0014). Convite sintético só
/// muda o estado local.
#[tauri::command]
pub async fn invite_respond(
    app: AppHandle,
    state: State<'_, AppState>,
    invite_id: i64,
    response: InviteResponse,
) -> Res<InviteAnswer> {
    if !with_store(&state, |s| s.invite_is_real(invite_id))? {
        let invite = with_store(&state, |s| s.invite_respond(invite_id, Some(response)))?;
        return Ok(InviteAnswer {
            invite,
            state: None,
        });
    }
    let engine = state.engine.clone();
    let (account, queue_id) = engine.invite_reply(invite_id, response, unix_now())?;
    // Um erro aqui (ex.: senha fora do cofre) deixa a resposta na fila: o que
    // vale para a tela é o estado dela, não o resultado da rodada.
    if let Ok(report) = engine.process_queue(&account, unix_now()).await {
        let _ = app.emit("mail_queue_done", (&account, &report));
    }
    let sent = engine
        .outgoing(&account, 50)?
        .into_iter()
        .find(|o| o.id == queue_id)
        .map_or(OutgoingState::Queued, |o| o.state);
    if matches!(sent, OutgoingState::Failed | OutgoingState::Cancelled) {
        return Err(CmdError::new(
            "send_refused",
            "O servidor recusou o envio da resposta. Detalhes em Configurações → Contas.".into(),
        ));
    }
    let invite = engine.invite_record(invite_id, response)?;
    spawn_index_soon(&app, &engine, &state.mail_busy, &account);
    Ok(InviteAnswer {
        invite,
        state: Some(sent),
    })
}

#[tauri::command]
pub async fn settings_get(state: State<'_, AppState>) -> Res<Settings> {
    with_store(&state, |s| s.settings_get())
}

#[tauri::command]
pub async fn settings_update(state: State<'_, AppState>, settings: Settings) -> Res<Settings> {
    let saved = with_store(&state, |s| s.settings_update(&settings))?;
    mailflow_core::lang::set_lang(saved.lang);
    Ok(saved)
}

#[derive(Debug, Serialize)]
pub struct AppInfo {
    version: &'static str,
    schema_version: i64,
    synthetic_data: bool,
}

#[tauri::command]
pub async fn app_info(state: State<'_, AppState>) -> Res<AppInfo> {
    let (schema_version, real) = with_store(&state, |s| {
        Ok((s.schema_version()?, s.mail_accounts()?.len()))
    })?;
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        schema_version,
        // Conversas ainda são sintéticas até a Fase 3, mesmo com contas reais.
        synthetic_data: real == 0,
    })
}

/// Estado do armazenamento para a tela Configurações → Armazenamento.
/// Só contagens e caminhos locais; nada de conteúdo de mensagens.
#[derive(Debug, Serialize)]
pub struct StorageStatus {
    root: String,
    mode: DataMode,
    /// Pasta que será usada no próximo início, se diferente da atual.
    next_root: Option<String>,
    free_bytes: Option<u64>,
    database_bytes: u64,
    eml: EmlStats,
    issues: Vec<LocationIssue>,
    last_recovery: Option<RecoveryReport>,
}

fn file_len(p: &std::path::Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

#[tauri::command]
pub async fn storage_status(state: State<'_, AppState>) -> Res<StorageStatus> {
    let loc = &state.profile.location;
    let eml = with_store(&state, |s| s.eml_stats())?;
    let db = loc.database_path();
    let wal = db.with_extension("sqlite3-wal");
    let next = profile::resolve(&profile::Inputs::system())
        .ok()
        .filter(|n| n.root != loc.root)
        .map(|n| n.root.to_string_lossy().into_owned());
    let last_recovery = state.recovery.lock().ok().and_then(|g| g.clone());
    Ok(StorageStatus {
        root: loc.root.to_string_lossy().into_owned(),
        mode: loc.mode,
        next_root: next,
        free_bytes: profile::free_space(&loc.root),
        database_bytes: file_len(&db) + file_len(&wal),
        eml,
        issues: profile::check_location(&loc.root),
        last_recovery,
    })
}

fn location_change_allowed(state: &State<'_, AppState>) -> Res<()> {
    match state.profile.location.mode {
        DataMode::Standard | DataMode::Custom => Ok(()),
        _ => Err(CmdError {
            code: "not_allowed",
            message: "A pasta é definida pelo modo portátil ou por variável de ambiente.".into(),
        }),
    }
}

/// Escolhe uma pasta nova ou vazia para os dados; vale no próximo início.
/// Os dados atuais não são movidos nem apagados (sem migração nesta fase).
#[tauri::command]
pub async fn storage_set_location(state: State<'_, AppState>, path: String) -> Res<StorageStatus> {
    location_change_allowed(&state)?;
    if path.len() > 1024 {
        return Err(CoreError::InvalidInput("caminho".into()).into());
    }
    profile::set_custom_root(
        &state.profile.location.standard_root,
        std::path::Path::new(path.trim()),
    )?;
    storage_status(state).await
}

/// Volta à pasta padrão no próximo início.
#[tauri::command]
pub async fn storage_reset_location(state: State<'_, AppState>) -> Res<StorageStatus> {
    location_change_allowed(&state)?;
    profile::clear_custom_root(&state.profile.location.standard_root)?;
    storage_status(state).await
}

/// Testa o cofre do SO com uma credencial descartável. Nenhum segredo real
/// existe nesta fase.
#[tauri::command]
pub async fn vault_status(state: State<'_, AppState>) -> Res<VaultStatus> {
    let vault = state.vault.get_or_init(Vault::native);
    Ok(match vault {
        Ok(v) => v.probe(),
        Err(e) => unavailable_status(*e),
    })
}

#[derive(Debug, Serialize)]
pub struct SelfTestInfo {
    mode: crate::selftest::SelfTestMode,
    /// URL do documento no visualizador isolado.
    src: String,
    /// Falso no controle positivo: iframe sem `sandbox`.
    sandboxed: bool,
}

pub(crate) fn viewer_url(path: &str) -> String {
    // Windows/Android: http://<esquema>.localhost; demais: <esquema>://localhost.
    if cfg!(any(windows, target_os = "android")) {
        format!("http://{}.localhost{path}", crate::viewer::SCHEME)
    } else {
        format!("{}://localhost{path}", crate::viewer::SCHEME)
    }
}

#[tauri::command]
pub async fn selftest_info(state: State<'_, AppState>) -> Res<Option<SelfTestInfo>> {
    Ok(state.selftest.as_ref().map(|t| SelfTestInfo {
        mode: t.mode,
        src: viewer_url("/selftest/isolation"),
        sandboxed: t.mode.sandboxed(),
    }))
}

/// Alvo das tentativas de IPC da fixture hostil. Só conta chamadas.
#[tauri::command]
pub async fn selftest_canary(state: State<'_, AppState>) -> Res<()> {
    if let Some(t) = &state.selftest {
        t.canary.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    Ok(())
}

#[tauri::command]
pub async fn selftest_finish(app: tauri::AppHandle, frame_loaded: bool) -> Res<()> {
    crate::finish_selftest(&app, frame_loaded, false);
    Ok(())
}

/// `None`: fora do benchmark. `Some(0)`: roteiro único. `Some(n)`: teste de longa
/// duração, com `n` segundos de repouso entre as voltas (`MAILFLOW_BENCH=repeat=n`).
#[tauri::command]
pub async fn bench_mode(state: State<'_, AppState>) -> Res<Option<u32>> {
    if state.bench.is_none() {
        return Ok(None);
    }
    let rest = std::env::var("MAILFLOW_BENCH")
        .ok()
        .and_then(|v| v.strip_prefix("repeat=")?.parse().ok());
    Ok(Some(rest.unwrap_or(0)))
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
