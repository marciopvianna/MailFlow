//! Exportar `.eml` e trazer de volta só uma conta ou conversa do backup
//! (ADR 0023). Lugares são escolhidos só em diálogos abertos aqui.

use mailflow_core::lang::tr;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mailflow_backup as bk;
use mailflow_engine::{ExportReport, export_name};
use mailflow_storage::Store;
use mailflow_storage::export::{ExportScope, SavedAccount, SavedConversation};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::AppState;
use crate::backup_cmds::{self as backup, Done, Kind, with_store};
use crate::commands::CmdError;
use crate::mail_cmds::spawn_index_soon;

type Res<T> = Result<T, CmdError>;

/// Ponto de restauração aberto para escolher o que trazer.
struct Opened {
    store: Store,
    backup: usize,
    snapshot: String,
    accounts: Vec<SavedAccount>,
}

#[derive(Default)]
struct Inner {
    exporting: AtomicBool,
    cancel: AtomicBool,
    opened: Mutex<Option<Opened>>,
}

#[derive(Default, Clone)]
pub struct ExportState(Arc<Inner>);

struct Exporting(ExportState);
impl Drop for Exporting {
    fn drop(&mut self) {
        self.0.0.exporting.store(false, Ordering::SeqCst);
    }
}

fn failed(message: &str) -> CmdError {
    CmdError::new("export", message.into())
}

/// Exporta para um arquivo (uma mensagem) ou uma pasta nova. `None` = diálogo
/// fechado.
#[tauri::command]
pub async fn export_run(app: AppHandle, scope: ExportScope) -> Res<Option<ExportReport>> {
    let state = app.state::<AppState>().export.clone();
    if state.0.exporting.swap(true, Ordering::SeqCst) {
        return Err(CmdError::new(
            "busy",
            "Já há uma exportação em andamento.".into(),
        ));
    }
    let guard = Exporting(state.clone());
    state.0.cancel.store(false, Ordering::SeqCst);
    backup::blocking(move || {
        let _guard = guard;
        let engine = app.state::<AppState>().engine.clone();
        let rows = engine.export_rows(scope)?;
        let Some(first) = rows.first() else {
            return Err(failed("Nada para exportar aqui."));
        };
        if matches!(scope, ExportScope::Message(_)) {
            let raw = engine.export_bytes(&first.eml_id)?;
            let dialog = app
                .dialog()
                .file()
                .set_title(tr("Salvar e-mail", "Save email", "Guardar correo"))
                .set_file_name(export_name(first));
            #[cfg(target_os = "android")]
            let saved = {
                let Some(to) = dialog.blocking_save_file() else {
                    return Ok(None);
                };
                crate::android::write_out(&app, to, &raw)
            };
            #[cfg(not(target_os = "android"))]
            let saved = {
                let picked = dialog
                    .add_filter(
                        tr("E-mail (.eml)", "Email (.eml)", "Correo (.eml)"),
                        &["eml"],
                    )
                    .blocking_save_file();
                let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                    return Ok(None);
                };
                crate::compose_cmds::write_file(&path, &raw)
            };
            saved
                .map_err(|_| failed("Não foi possível gravar nesse lugar. Escolha outra pasta."))?;
            return Ok(Some(ExportReport {
                messages: 1,
                ..ExportReport::default()
            }));
        }
        let picked = crate::folder::pick(
            &app,
            tr(
                "Exportar os e-mails para uma pasta nova dentro desta",
                "Export the emails to a new folder inside this one",
                "Exportar los correos a una carpeta nueva dentro de esta",
            ),
        )?;
        let Some(dir) = picked else {
            return Ok(None);
        };
        if dir.inside(&app.state::<AppState>().profile.location.root) {
            return Err(failed(
                "Esta é a pasta dos próprios e-mails. Escolha outra.",
            ));
        }
        let name = format!("MailFlow-exportado-{}", bk::stamp(backup::unix_now()));
        let room = dir.free_space();
        // A pasta nasce com o primeiro arquivo: sem espaço, nada é criado.
        let mut out = None;
        let mut create = |file: &str| {
            let at = match &out {
                Some(at) => at,
                None => out.insert(dir.sub(&name)?),
            };
            at.new_file(file)
        };
        let mut last: Option<Instant> = None;
        let rep = engine.export(
            &rows,
            room,
            &mut create,
            &state.0.cancel,
            &mut |done, total| {
                if done < total && last.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
                    return;
                }
                last = Some(Instant::now());
                let _ = app.emit("export_progress", (done, total));
            },
        )?;
        Ok(Some(rep))
    })
    .await
}

#[tauri::command]
pub async fn export_cancel(state: State<'_, AppState>) -> Res<()> {
    state.export.0.cancel.store(true, Ordering::SeqCst);
    Ok(())
}

fn pick_dir(st: &AppState) -> PathBuf {
    st.profile.location.root.join("backups").join("escolha")
}

/// Fecha o ponto aberto e apaga a cópia temporária do banco dele.
fn close(st: &AppState) {
    if let Ok(mut g) = st.export.0.opened.lock() {
        *g = None;
        let _ = std::fs::remove_dir_all(pick_dir(st));
    }
}

/// Sobras de uma escolha interrompida por queda do app.
pub fn start_background(app: &AppHandle) {
    close(&app.state::<AppState>());
}

fn opened<T>(st: &AppState, f: impl FnOnce(&Opened) -> Res<T>) -> Res<T> {
    let g = st.export.0.opened.lock().map_err(|_| backup::busy())?;
    f(g.as_ref().ok_or(bk::BackupError::NotFound)?)
}

/// Abre o ponto escolhido e lista as contas dele. `key` só quando ela não
/// está no cofre.
#[tauri::command]
pub async fn backup_pick_open(
    app: AppHandle,
    backup: usize,
    snapshot: String,
    key: Option<String>,
) -> Res<Vec<SavedAccount>> {
    let guard = app.state::<AppState>().backup.begin(Kind::Recover)?;
    backup::blocking(move || {
        let _guard = guard;
        let st = app.state::<AppState>();
        close(&st);
        backup::keep_typed_key(&st, key)?;
        let (place, id, key) = backup::source(&st, backup)?;
        let (dest, told) = backup::open_place(&place, &id, Some(st.backup.cancel_flag()))?;
        let dir = pick_dir(&st);
        std::fs::create_dir_all(&dir).map_err(|_| CmdError::from(bk::BackupError::Local))?;
        let file = dir.join("ponto.sqlite3");
        let open = || -> Res<Opened> {
            bk::extract_database(dest.as_ref(), &key, &id, &snapshot, &file).map_err(told)?;
            let store = Store::open(&file).map_err(|e| CmdError::from_core(&e))?;
            let accounts = store
                .saved_accounts()
                .map_err(|e| CmdError::from_core(&e))?;
            Ok(Opened {
                store,
                backup,
                snapshot,
                accounts,
            })
        };
        let result = open();
        let accounts = result.as_ref().map(|o| o.accounts.clone());
        match accounts {
            Ok(a) => {
                if let (Ok(mut g), Ok(o)) = (st.export.0.opened.lock(), result) {
                    *g = Some(o);
                }
                Ok(a)
            }
            Err(_) => {
                let _ = std::fs::remove_dir_all(&dir);
                result.map(|_| Vec::new())
            }
        }
    })
    .await
}

#[tauri::command]
pub async fn backup_pick_search(
    app: AppHandle,
    account: i64,
    text: String,
) -> Res<Vec<SavedConversation>> {
    if text.len() > 200 {
        return Err(CmdError::new("invalid_input", "Texto longo demais.".into()));
    }
    backup::blocking(move || {
        opened(&app.state::<AppState>(), |o| {
            o.store
                .saved_conversations(account, &text, 50)
                .map_err(|e| CmdError::from_core(&e))
        })
    })
    .await
}

#[tauri::command]
pub async fn backup_pick_close(app: AppHandle) -> Res<()> {
    backup::blocking(move || {
        close(&app.state::<AppState>());
        Ok(())
    })
    .await
}

/// A mesma conta neste perfil; se não estiver mais conectada, a do mesmo
/// endereço; senão, o arquivo local.
fn home(st: &AppState, a: &SavedAccount) -> Res<String> {
    with_store(st, |s| {
        let all = s.indexable_accounts()?;
        if all.contains(&a.mail_id) {
            return Ok(a.mail_id.clone());
        }
        let same = s
            .mail_accounts()?
            .into_iter()
            .find(|x| x.account.settings.email.eq_ignore_ascii_case(&a.address));
        match same {
            Some(x) => Ok(x.account.id),
            None => s.local_account_ensure(&a.address),
        }
    })
}

/// Traz de volta a conta inteira ou uma conversa. Só acrescenta o que falta;
/// nada é apagado aqui nem enviado ao servidor. O fim vem em `backup_done`.
#[tauri::command]
pub async fn backup_pick_run(app: AppHandle, account: i64, conversation: Option<i64>) -> Res<()> {
    let guard = app.state::<AppState>().backup.begin(Kind::Recover)?;
    tauri::async_runtime::spawn_blocking(move || {
        let go = || -> Res<Done> {
            let st = app.state::<AppState>();
            let (at, snapshot, from, wanted) = opened(&st, |o| {
                let from = o
                    .accounts
                    .iter()
                    .find(|a| a.id == account)
                    .cloned()
                    .ok_or(bk::BackupError::NotFound)?;
                let wanted = o
                    .store
                    .saved_messages(account, conversation)
                    .map_err(|e| CmdError::from_core(&e))?;
                Ok((o.backup, o.snapshot.clone(), from, wanted))
            })?;
            let (place, id, key) = backup::source(&st, at)?;
            let (dest, told) = backup::open_place(&place, &id, Some(st.backup.cancel_flag()))?;
            let to = home(&st, &from)?;
            let sent: HashMap<&str, bool> = wanted
                .iter()
                .map(|m| (m.sha256.as_str(), m.in_sent))
                .collect();
            let want: HashSet<String> = sent.keys().map(|s| s.to_string()).collect();
            let engine = st.engine.clone();
            let (mut added, mut fault) = (0u64, None);
            let result = bk::extract(
                dest.as_ref(),
                &key,
                &id,
                &snapshot,
                &want,
                &st.backup.cancel_flag(),
                &mut backup::reporter(&app, Kind::Recover),
                &mut |sha, raw| match engine.take_back(&to, raw, sent.get(sha) == Some(&true)) {
                    Ok(new) => {
                        added += u64::from(new);
                        Ok(())
                    }
                    Err(e) => {
                        fault = Some(CmdError::from(e));
                        Err(bk::BackupError::Local)
                    }
                },
            );
            // Mesmo interrompida, o que voltou vira conversa.
            if added > 0 {
                spawn_index_soon(&app, &engine, &st.mail_busy, &to);
            }
            let got = result.map_err(|e| fault.unwrap_or_else(|| told(e)))?;
            close(&st);
            Ok(Done {
                messages: got.good.len() as u64,
                added,
                problems: (want.len() - got.good.len()) as u64,
                ..Done::default()
            })
        };
        let r = go();
        backup::finish(&app, Kind::Recover, guard, r);
    });
    Ok(())
}
