//! Mensagem nova, responder, responder a todos, encaminhar e rascunhos
//! (Fase 3, ADR 0012 e 0015), e salvar anexos recebidos.
//!
//! A UI informa só a mensagem de origem, o modo e o que o usuário digitou.
//! Cabeçalhos de encadeamento, citação e anexos do original são derivados
//! aqui, do `.eml`. Anexos novos são escolhidos num diálogo aberto pelo
//! backend: a UI recebe um identificador, nome e tamanho (nunca o caminho)
//! e não consegue pedir a leitura de um arquivo qualquer.

use mailflow_core::lang::tr;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use mailflow_engine::{MAX_ATTACHMENTS_BYTES, OutgoingDraft, ReplyContext};
use mailflow_mail::compose::{self, AttachmentMeta, Mode, OriginalAttachment};
use mailflow_storage::Store;
use mailflow_storage::drafts::{DraftFile, DraftRow, DraftSummary};
use mailflow_storage::eml::EmlRef;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;

use crate::AppState;
use crate::commands::CmdError;
use crate::mail_cmds::{SendResult, spawn_index_soon};

type Res<T> = Result<T, CmdError>;

/// Arquivos escolhidos no diálogo, por identificador (só nesta sessão).
#[derive(Default)]
pub struct Picked(Mutex<HashMap<String, PickedFile>>);

#[derive(Clone)]
struct PickedFile {
    path: PathBuf,
    name: String,
    size: u64,
}

#[derive(Debug, Serialize)]
pub struct PickedAttachment {
    token: String,
    name: String,
    size: u64,
}

fn internal(msg: &str) -> CmdError {
    CmdError::new("internal", msg.into())
}

fn not_real() -> CmdError {
    CmdError::new(
        "not_real",
        "Esta mensagem não é de uma conta conectada.".into(),
    )
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Abre o diálogo de arquivos do sistema e guarda o que foi escolhido.
#[tauri::command]
pub async fn attachments_pick(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Res<Vec<PickedAttachment>> {
    #[cfg(target_os = "android")]
    let app2 = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title(tr("Anexar arquivos", "Attach files", "Adjuntar archivos"))
            .blocking_pick_files()
    })
    .await
    .map_err(|_| internal("Diálogo interrompido."))?;
    let Some(files) = picked else {
        return Ok(Vec::new());
    };
    #[cfg(target_os = "android")]
    let files = crate::android::copy_in(&app2, files, &state.profile.location.root.join("cache"));
    let mut out = Vec::new();
    let mut map = state
        .picked
        .0
        .lock()
        .map_err(|_| internal("Anexos indisponíveis."))?;
    for f in files {
        let Ok(path) = f.into_path() else { continue };
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        if meta.len() as usize > MAX_ATTACHMENTS_BYTES {
            return Err(CmdError::new(
                "too_large",
                "Arquivo maior que 25 MB: os provedores recusam.".into(),
            ));
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "anexo".into());
        let token = uuid::Uuid::new_v4().simple().to_string();
        out.push(PickedAttachment {
            token: token.clone(),
            name: name.clone(),
            size: meta.len(),
        });
        map.insert(
            token,
            PickedFile {
                path,
                name,
                size: meta.len(),
            },
        );
    }
    Ok(out)
}

/// Esquece um anexo escolhido (removido do rascunho).
#[tauri::command]
pub fn attachment_discard(state: State<'_, AppState>, token: String) {
    if let Ok(mut m) = state.picked.0.lock() {
        m.remove(&token);
    }
}

/// Conta, endereço da conta e `.eml` de origem (lido fora da trava do banco).
fn source(state: &State<'_, AppState>, message_id: i64) -> Res<(String, String, EmlRef)> {
    let store = state
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?;
    let (account, eml) = store.reply_source(message_id)?.ok_or_else(not_real)?;
    let email = store
        .mail_account(&account)
        .map(|a| a.account.settings.email)
        .map_err(|_| not_real())?;
    let r = store.eml_ref(&eml)?;
    Ok((account, email, r))
}

#[derive(Debug, Serialize)]
pub struct ComposeInit {
    account_id: String,
    from: String,
    to: Vec<String>,
    cc: Vec<String>,
    subject: String,
    /// Anexos do original (encaminhar os inclui por padrão).
    original_attachments: Vec<AttachmentMeta>,
}

fn fmt(a: &mailflow_mail::mime::Addr) -> String {
    match &a.name {
        Some(n) if !n.contains(['<', '>', ',', '"']) => format!("{n} <{}>", a.email),
        _ => a.email.clone(),
    }
}

/// Destinatários e assunto iniciais para responder/encaminhar uma mensagem.
#[tauri::command]
pub async fn compose_prepare(
    state: State<'_, AppState>,
    message_id: i64,
    mode: Mode,
) -> Res<ComposeInit> {
    let (account_id, from, eml) = source(&state, message_id)?;
    let root = state.profile.location.root.clone();
    let me = from.clone();
    let p = tauri::async_runtime::spawn_blocking(move || {
        let raw = eml.read(&root).map_err(CmdError::from)?;
        compose::prepare(&raw, mode, &me).ok_or_else(|| {
            CmdError::new(
                "unreadable",
                "Não foi possível ler a mensagem original.".into(),
            )
        })
    })
    .await
    .map_err(|_| internal("Leitura interrompida."))??;
    Ok(ComposeInit {
        account_id,
        from,
        to: p.to.iter().map(fmt).collect(),
        cc: p.cc.iter().map(fmt).collect(),
        subject: p.subject,
        original_attachments: if mode == Mode::Forward {
            p.attachments
        } else {
            Vec::new()
        },
    })
}

#[derive(Debug, Deserialize)]
pub struct ComposeRequest {
    /// Mensagem respondida ou encaminhada; ausente em mensagem nova.
    #[serde(default)]
    message_id: Option<i64>,
    #[serde(default)]
    mode: Option<Mode>,
    /// Mensagem nova: conta que envia (numa resposta, é a da mensagem).
    #[serde(default)]
    account_id: Option<String>,
    /// Rascunho a apagar depois que a mensagem entrar na fila.
    #[serde(default)]
    draft_id: Option<String>,
    to: Vec<String>,
    #[serde(default)]
    cc: Vec<String>,
    #[serde(default)]
    bcc: Vec<String>,
    subject: String,
    text: String,
    #[serde(default)]
    attachments: Vec<String>,
    /// Encaminhar: incluir os anexos do original.
    #[serde(default)]
    include_original_attachments: bool,
}

/// "Fulano <a@b>" ou "a@b" → só o endereço (o envelope SMTP usa o endereço).
fn bare(addr: &str) -> String {
    let a = addr.trim();
    match (a.rfind('<'), a.rfind('>')) {
        (Some(i), Some(j)) if i < j => a[i + 1..j].trim().to_string(),
        _ => a.to_string(),
    }
}

/// Arquivos dos identificadores dados, na ordem.
fn picked_files(state: &State<'_, AppState>, tokens: &[String]) -> Res<Vec<PickedFile>> {
    let map = state
        .picked
        .0
        .lock()
        .map_err(|_| internal("Anexos indisponíveis."))?;
    tokens
        .iter()
        .map(|t| {
            map.get(t).cloned().ok_or_else(|| {
                CmdError::new(
                    "attachment",
                    "Um anexo não está mais disponível; escolha de novo.".into(),
                )
            })
        })
        .collect()
}

/// Conta conectada que envia uma mensagem nova.
fn sender_account(state: &State<'_, AppState>, id: Option<&str>) -> Res<String> {
    let missing = || CmdError::new("account", "Escolha a conta que envia.".into());
    let id = id.ok_or_else(missing)?;
    let store = state
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?;
    let known = store.mail_accounts()?.iter().any(|a| a.account.id == id);
    known.then(|| id.to_string()).ok_or_else(missing)
}

/// Monta a mensagem, grava, põe na fila e tenta enviar.
#[tauri::command]
pub async fn compose_send(
    app: AppHandle,
    state: State<'_, AppState>,
    req: ComposeRequest,
) -> Res<SendResult> {
    let files = picked_files(&state, &req.attachments)?;
    let (account_id, original) = match (req.message_id, req.mode) {
        (Some(id), Some(mode)) => {
            let (account, me, eml) = source(&state, id)?;
            (account, Some((eml, mode, me)))
        }
        (None, None) => (sender_account(&state, req.account_id.as_deref())?, None),
        _ => {
            return Err(CmdError::new(
                "invalid_input",
                "Pedido de envio incompleto.".into(),
            ));
        }
    };
    let root = state.profile.location.root.clone();
    let include = req.include_original_attachments;
    let (reply, attachments) = tauri::async_runtime::spawn_blocking(move || {
        let mut atts: Vec<OriginalAttachment> = Vec::new();
        let reply = match original {
            None => None,
            Some((eml, mode, me)) => {
                let raw = eml.read(&root).map_err(CmdError::from)?;
                let p = compose::prepare(&raw, mode, &me).ok_or_else(|| {
                    CmdError::new(
                        "unreadable",
                        "Não foi possível ler a mensagem original.".into(),
                    )
                })?;
                if mode == Mode::Forward && include {
                    atts = compose::original_attachments(&raw);
                }
                Some(ReplyContext {
                    in_reply_to: p.in_reply_to,
                    references: p.references,
                    quote_text: p.quote_text,
                    quote_html: p.quote_html,
                })
            }
        };
        for f in files {
            let data = std::fs::read(&f.path).map_err(|_| {
                CmdError::new(
                    "attachment",
                    format!("Não foi possível ler o anexo {}.", f.name),
                )
            })?;
            atts.push(OriginalAttachment {
                content_type: compose::content_type_for(&f.name).into(),
                name: f.name,
                data,
            });
        }
        Ok::<_, CmdError>((reply, atts))
    })
    .await
    .map_err(|_| internal("Leitura interrompida."))??;

    let bare_all = |l: &[String]| l.iter().map(|a| bare(a)).collect();
    let draft = OutgoingDraft {
        to: bare_all(&req.to),
        cc: bare_all(&req.cc),
        bcc: bare_all(&req.bcc),
        subject: req.subject.trim().to_string(),
        text: req.text,
        reply,
        attachments,
        calendar_reply: None,
    };
    let engine = state.engine.clone();
    let queue_id = engine.enqueue(&account_id, &draft, now())?;
    // Na fila com o .eml gravado: o rascunho já cumpriu o papel dele.
    if let Some(id) = &req.draft_id
        && let Ok(store) = state.store.lock()
    {
        store.draft_delete(id)?;
    }
    if let Ok(mut m) = state.picked.0.lock() {
        for t in &req.attachments {
            m.remove(t);
        }
    }
    let report = engine.process_queue(&account_id, now()).await?;
    let _ = app.emit("mail_queue_done", (&account_id, &report));
    // A mensagem enviada entra na conversa.
    spawn_index_soon(&app, &engine, &state.mail_busy, &account_id);
    Ok(SendResult { queue_id, report })
}

// ---------- rascunhos ----------

#[derive(Debug, Deserialize)]
pub struct DraftInput {
    id: String,
    #[serde(default)]
    account_id: Option<String>,
    #[serde(default)]
    message_id: Option<i64>,
    /// `new`, `reply`, `reply_all` ou `forward`.
    mode: String,
    to: String,
    cc: String,
    bcc: String,
    subject: String,
    text: String,
    include_original: bool,
    attachments: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct DraftOutput {
    id: String,
    account_id: String,
    /// Nulo em mensagem nova ou se a respondida não está mais na conversa.
    message_id: Option<i64>,
    mode: String,
    to: String,
    cc: String,
    bcc: String,
    subject: String,
    text: String,
    include_original: bool,
    attachments: Vec<PickedAttachment>,
    /// Anexos cujo arquivo sumiu ou foi movido.
    missing: Vec<String>,
}

/// Cria ou atualiza um rascunho, só neste computador.
#[tauri::command]
pub async fn draft_save(state: State<'_, AppState>, draft: DraftInput) -> Res<()> {
    let files = picked_files(&state, &draft.attachments)?
        .into_iter()
        .map(|f| DraftFile {
            path: f.path.to_string_lossy().into_owned(),
            name: f.name,
            size: f.size,
        })
        .collect();
    let account = match draft.message_id {
        None => Some(sender_account(&state, draft.account_id.as_deref())?),
        Some(_) => None,
    };
    let store = state
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?;
    let (account_id, eml_id) = match (account, draft.message_id) {
        (Some(a), _) => (a, None),
        (None, Some(id)) => {
            let (a, e) = store.reply_source(id)?.ok_or_else(not_real)?;
            (a, Some(e))
        }
        (None, None) => return Err(not_real()),
    };
    store.draft_save(&DraftRow {
        id: draft.id,
        account_id,
        eml_id,
        mode: draft.mode,
        to: draft.to,
        cc: draft.cc,
        bcc: draft.bcc,
        subject: draft.subject,
        body: draft.text,
        include_original: draft.include_original,
        files,
        updated_at: now(),
    })?;
    Ok(())
}

/// Devolve o rascunho com novos identificadores para os anexos.
fn draft_output(
    state: &State<'_, AppState>,
    row: Option<(DraftRow, Option<i64>)>,
) -> Res<Option<DraftOutput>> {
    let Some((d, message_id)) = row else {
        return Ok(None);
    };
    let mut attachments = Vec::new();
    let mut missing = Vec::new();
    let mut map = state
        .picked
        .0
        .lock()
        .map_err(|_| internal("Anexos indisponíveis."))?;
    for f in d.files {
        let path = PathBuf::from(&f.path);
        let Some(meta) = std::fs::metadata(&path).ok().filter(|m| m.is_file()) else {
            missing.push(f.name);
            continue;
        };
        // O mesmo arquivo já escolhido nesta sessão mantém o identificador.
        let token = map
            .iter()
            .find(|(_, p)| p.path == path)
            .map(|(t, _)| t.clone())
            .unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
        map.insert(
            token.clone(),
            PickedFile {
                path,
                name: f.name.clone(),
                size: meta.len(),
            },
        );
        attachments.push(PickedAttachment {
            token,
            name: f.name,
            size: meta.len(),
        });
    }
    Ok(Some(DraftOutput {
        id: d.id,
        account_id: d.account_id,
        message_id,
        mode: d.mode,
        to: d.to,
        cc: d.cc,
        bcc: d.bcc,
        subject: d.subject,
        text: d.body,
        include_original: d.include_original,
        attachments,
        missing,
    }))
}

fn with_message(store: &Store, d: Option<DraftRow>) -> Res<Option<(DraftRow, Option<i64>)>> {
    let Some(d) = d else { return Ok(None) };
    let id = match &d.eml_id {
        Some(e) => store.message_for_eml(e)?,
        None => None,
    };
    Ok(Some((d, id)))
}

fn load_draft(
    state: &State<'_, AppState>,
    f: impl FnOnce(&Store) -> Result<Option<DraftRow>, mailflow_core::CoreError>,
) -> Res<Option<DraftOutput>> {
    let row = {
        let store = state
            .store
            .lock()
            .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?;
        let d = f(&store)?;
        with_message(&store, d)?
    };
    draft_output(state, row)
}

#[tauri::command]
pub async fn draft_get(state: State<'_, AppState>, id: String) -> Res<Option<DraftOutput>> {
    load_draft(&state, |s| s.draft_get(&id))
}

/// Rascunho de resposta guardado para esta conversa.
#[tauri::command]
pub async fn draft_for_conversation(
    state: State<'_, AppState>,
    id: i64,
) -> Res<Option<DraftOutput>> {
    load_draft(&state, |s| s.draft_for_conversation(id))
}

#[tauri::command]
pub async fn drafts_list(state: State<'_, AppState>) -> Res<Vec<DraftSummary>> {
    let store = state
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?;
    Ok(store.drafts_list()?)
}

#[tauri::command]
pub async fn draft_delete(state: State<'_, AppState>, id: String) -> Res<()> {
    let store = state
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?;
    Ok(store.draft_delete(&id)?)
}

// ---------- salvar anexos recebidos ----------

/// Nome de arquivo seguro a partir do nome que veio no e-mail: sem caminho,
/// sem caracteres proibidos no Windows, sem nomes reservados e sem os
/// caracteres invisíveis usados para disfarçar a extensão.
pub(crate) fn safe_file_name(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    let clean = clean
        .trim()
        .trim_end_matches(['.', ' '])
        .trim_start_matches('.');
    if clean.is_empty() {
        return "anexo".into();
    }
    // Corta o meio, nunca a extensão.
    let (stem, ext) = match clean.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.chars().count() <= 12 => (s, format!(".{e}")),
        _ => (clean, String::new()),
    };
    let stem: String = stem.chars().take(120).collect();
    let base = stem.split('.').next().unwrap_or("").trim().to_uppercase();
    let reserved = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.ends_with(|c: char| c.is_ascii_digit()));
    format!("{}{stem}{ext}", if reserved { "_" } else { "" })
}

/// Grava num temporário ao lado e renomeia: nunca fica um arquivo pela metade.
pub fn write_file(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let tmp = dir.join(format!(".{}.tmp", uuid::Uuid::new_v4().simple()));
    let done = std::fs::write(&tmp, data).and_then(|()| std::fs::rename(&tmp, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done?;
    // Marca de origem "Internet": o Windows e o Office avisam ao abrir.
    #[cfg(windows)]
    {
        let mut ads = path.as_os_str().to_owned();
        ads.push(":Zone.Identifier");
        let _ = std::fs::write(ads, b"[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    Ok(())
}

/// Nome ainda não usado: "nota.pdf", "nota (2).pdf"…
pub(crate) fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    if !taken(name) {
        return name.to_string();
    }
    (2..10_000)
        .map(|i| format!("{stem} ({i}){ext}"))
        .find(|n| !taken(n))
        .unwrap_or_else(|| name.to_string())
}

/// Salva um anexo (`index`) ou todos onde o usuário escolher no diálogo do
/// sistema. Devolve quantos foram salvos; 0 = cancelado.
#[tauri::command]
pub async fn attachment_save(
    app: AppHandle,
    state: State<'_, AppState>,
    message_id: i64,
    index: Option<usize>,
) -> Res<u32> {
    // Vale também para o que foi importado: basta o original estar guardado.
    let eml = crate::backup_cmds::with_store(&state, |s| {
        let id = s
            .messages_eml(&[message_id])?
            .remove(&message_id)
            .ok_or(mailflow_core::CoreError::NotFound)?;
        s.eml_ref(&id)
    })?;
    let root = state.profile.location.root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let raw = eml.read(&root).map_err(CmdError::from)?;
        let mut all = compose::original_attachments(&raw);
        drop(raw);
        let failed = |_| {
            CmdError::new(
                "attachment",
                "Não foi possível gravar nesse lugar. Escolha outra pasta.".into(),
            )
        };
        match index {
            Some(i) if i < all.len() => {
                let a = all.swap_remove(i);
                let target = app
                    .dialog()
                    .file()
                    .set_title(tr("Salvar anexo", "Save attachment", "Guardar adjunto"))
                    .set_file_name(safe_file_name(&a.name))
                    .blocking_save_file();
                #[cfg(target_os = "android")]
                {
                    let Some(to) = target else { return Ok(0) };
                    crate::android::write_out(&app, to, &a.data).map_err(failed)?;
                }
                #[cfg(not(target_os = "android"))]
                {
                    let Some(path) = target.and_then(|p| p.into_path().ok()) else {
                        return Ok(0);
                    };
                    write_file(&path, &a.data).map_err(failed)?;
                }
                Ok(1)
            }
            Some(_) => Err(CmdError::new(
                "attachment",
                "Este anexo não foi encontrado na mensagem.".into(),
            )),
            None => {
                let dir = crate::folder::pick(
                    &app,
                    tr(
                        "Salvar todos os anexos nesta pasta",
                        "Save all attachments in this folder",
                        "Guardar todos los adjuntos en esta carpeta",
                    ),
                )?;
                let Some(dir) = dir else {
                    return Ok(0);
                };
                let mut n = 0;
                for a in all {
                    dir.save(&safe_file_name(&a.name), &a.data)
                        .map_err(failed)?;
                    n += 1;
                }
                Ok(n)
            }
        }
    })
    .await
    .map_err(|_| internal("Gravação interrompida."))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_name_keeps_its_extension() {
        let taken = |n: &str| ["nota.pdf", "nota (2).pdf", "leia"].contains(&n);
        assert_eq!(free_name("nota.pdf", taken), "nota (3).pdf");
        assert_eq!(free_name("leia", taken), "leia (2)");
        assert_eq!(free_name("nova.pdf", taken), "nova.pdf");
    }

    #[test]
    fn file_names_from_email_are_safe() {
        for (raw, want) in [
            ("nota.pdf", "nota.pdf"),
            ("..\\..\\x/y.exe", "_.._x_y.exe"),
            ("con.txt", "_con.txt"),
            ("COM1", "_COM1"),
            ("fatura\u{202e}fdp.exe", "faturafdp.exe"),
            ("a:b?.txt . ", "a_b_.txt"),
            (" . ", "anexo"),
        ] {
            assert_eq!(safe_file_name(raw), want, "{raw}");
        }
        let long = safe_file_name(&format!("{}.docx", "á".repeat(400)));
        assert!(long.ends_with(".docx") && long.chars().count() == 125);
    }

    #[test]
    fn saves_without_overwriting_and_marks_origin() {
        let dir = std::env::temp_dir().join(format!("mf-att-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let folder = crate::folder::Folder::from_text(&dir.to_string_lossy());
        for data in [b"1", b"2"] {
            folder.save("nota.pdf", data).unwrap();
        }
        assert_eq!(std::fs::read(dir.join("nota.pdf")).unwrap(), b"1");
        assert_eq!(std::fs::read(dir.join("nota (2).pdf")).unwrap(), b"2");
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            2,
            "sem temporários"
        );
        #[cfg(windows)]
        {
            let z = std::fs::read_to_string(dir.join("nota.pdf:Zone.Identifier")).unwrap();
            assert!(z.contains("ZoneId=3"));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bare_extracts_address() {
        assert_eq!(bare("Ana <ana@example.test>"), "ana@example.test");
        assert_eq!(bare(" ana@example.test "), "ana@example.test");
    }
}
