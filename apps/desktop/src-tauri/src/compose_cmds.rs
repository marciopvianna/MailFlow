//! Responder, responder a todos e encaminhar (Fase 3, ADR 0012).
//!
//! A UI informa só a mensagem de origem, o modo e o que o usuário digitou.
//! Cabeçalhos de encadeamento, citação e anexos do original são derivados
//! aqui, do `.eml`. Anexos novos são escolhidos num diálogo aberto pelo
//! backend: a UI recebe um identificador, nome e tamanho (nunca o caminho)
//! e não consegue pedir a leitura de um arquivo qualquer.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use mailflow_engine::{MAX_ATTACHMENTS_BYTES, OutgoingDraft, ReplyContext};
use mailflow_mail::compose::{self, AttachmentMeta, Mode, OriginalAttachment};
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

struct PickedFile {
    path: PathBuf,
    name: String,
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
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Anexar arquivos")
            .blocking_pick_files()
    })
    .await
    .map_err(|_| internal("Diálogo interrompido."))?;
    let Some(files) = picked else {
        return Ok(Vec::new());
    };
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
        map.insert(token, PickedFile { path, name });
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
    message_id: i64,
    mode: Mode,
    to: Vec<String>,
    #[serde(default)]
    cc: Vec<String>,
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

/// Monta a resposta/encaminhamento, grava, põe na fila e tenta enviar.
#[tauri::command]
pub async fn compose_send(
    app: AppHandle,
    state: State<'_, AppState>,
    req: ComposeRequest,
) -> Res<SendResult> {
    let (account_id, me, eml) = source(&state, req.message_id)?;
    let files: Vec<(PathBuf, String)> = {
        let map = state
            .picked
            .0
            .lock()
            .map_err(|_| internal("Anexos indisponíveis."))?;
        req.attachments
            .iter()
            .map(|t| {
                map.get(t)
                    .map(|f| (f.path.clone(), f.name.clone()))
                    .ok_or_else(|| {
                        CmdError::new(
                            "attachment",
                            "Um anexo não está mais disponível; escolha de novo.".into(),
                        )
                    })
            })
            .collect::<Res<_>>()?
    };
    let root = state.profile.location.root.clone();
    let (mode, include) = (req.mode, req.include_original_attachments);
    let (prepared, attachments) = tauri::async_runtime::spawn_blocking(move || {
        let raw = eml.read(&root).map_err(CmdError::from)?;
        let p = compose::prepare(&raw, mode, &me).ok_or_else(|| {
            CmdError::new(
                "unreadable",
                "Não foi possível ler a mensagem original.".into(),
            )
        })?;
        let mut atts: Vec<OriginalAttachment> = if mode == Mode::Forward && include {
            compose::original_attachments(&raw)
        } else {
            Vec::new()
        };
        for (path, name) in files {
            let data = std::fs::read(&path).map_err(|_| {
                CmdError::new(
                    "attachment",
                    format!("Não foi possível ler o anexo {name}."),
                )
            })?;
            atts.push(OriginalAttachment {
                content_type: compose::content_type_for(&name).into(),
                name,
                data,
            });
        }
        Ok::<_, CmdError>((p, atts))
    })
    .await
    .map_err(|_| internal("Leitura interrompida."))??;

    let draft = OutgoingDraft {
        to: req.to.iter().map(|a| bare(a)).collect(),
        cc: req.cc.iter().map(|a| bare(a)).collect(),
        subject: req.subject.trim().to_string(),
        text: req.text,
        reply: Some(ReplyContext {
            in_reply_to: prepared.in_reply_to,
            references: prepared.references,
            quote_text: prepared.quote_text,
            quote_html: prepared.quote_html,
        }),
        attachments,
        calendar_reply: None,
    };
    let engine = state.engine.clone();
    let queue_id = engine.enqueue(&account_id, &draft, now())?;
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

#[cfg(test)]
mod tests {
    use super::bare;

    #[test]
    fn bare_extracts_address() {
        assert_eq!(bare("Ana <ana@example.test>"), "ana@example.test");
        assert_eq!(bare(" ana@example.test "), "ana@example.test");
    }
}
