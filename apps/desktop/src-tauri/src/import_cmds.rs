//! Commands de importação de EML, MBOX e Thunderbird (ADR 0018).
//!
//! Arquivos e pastas são escolhidos só em diálogos abertos aqui; a interface
//! recebe nomes de pastas e contagens, nunca caminhos. Eventos
//! (`import_progress`, `import_done`) levam só números e códigos.

use mailflow_core::lang::tr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mailflow_core::CoreError;
use mailflow_core::account::valid_email;
use mailflow_engine::import::{self, Group, ImportReport};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::AppState;
use crate::commands::CmdError;
use crate::mail_cmds::spawn_index_soon;

type Res<T> = Result<T, CmdError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Scan,
    Import,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Running {
    stage: Stage,
    done: u64,
    total: u64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Thunderbird,
    Files,
    Folder,
}

#[derive(Default)]
struct Inner {
    running: Mutex<Option<Running>>,
    cancel: AtomicBool,
    groups: Mutex<Vec<Group>>,
}

#[derive(Default, Clone)]
pub struct ImportState(Arc<Inner>);

struct Guard(ImportState);

impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(mut g) = self.0.0.running.lock() {
            *g = None;
        }
    }
}

/// Cópias que o Android precisa fazer antes de importar (ADR 0030).
fn copies(root: &Path) -> PathBuf {
    root.join("cache").join("importar")
}

/// Apaga essas cópias: ao abrir o app, ao desistir e ao terminar.
pub fn drop_copies(root: &Path) {
    let _ = std::fs::remove_dir_all(copies(root));
}

fn broken<T>(_: T) -> CmdError {
    CmdError::new("internal", "Operação interrompida.".into())
}

impl ImportState {
    fn begin(&self, stage: Stage) -> Res<Guard> {
        let mut g = self.0.running.lock().map_err(broken)?;
        if g.is_some() {
            return Err(CmdError::new(
                "busy",
                "Já há uma importação em andamento.".into(),
            ));
        }
        *g = Some(Running {
            stage,
            done: 0,
            total: 0,
        });
        self.0.cancel.store(false, Ordering::SeqCst);
        Ok(Guard(self.clone()))
    }
}

#[derive(Debug, Serialize)]
pub struct Status {
    running: Option<Running>,
    groups: Vec<Group>,
    /// Há um perfil do Thunderbird neste computador.
    thunderbird: bool,
}

#[tauri::command]
pub async fn import_status(state: State<'_, AppState>) -> Res<Status> {
    let st = &state.import.0;
    Ok(Status {
        running: *st.running.lock().map_err(broken)?,
        groups: st.groups.lock().map_err(broken)?.clone(),
        thunderbird: !import::thunderbird_roots().is_empty(),
    })
}

#[derive(Debug, Clone, Serialize)]
struct Done {
    stage: Stage,
    error: Option<&'static str>,
    message: Option<String>,
    report: Option<ImportReport>,
}

/// Emite o andamento no máximo quatro vezes por segundo.
fn reporter(app: &AppHandle, stage: Stage) -> impl FnMut(u64, u64) + use<> {
    let (app, state) = (app.clone(), app.state::<AppState>().import.clone());
    let mut last: Option<Instant> = None;
    move |done, total| {
        if done < total && last.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
            return;
        }
        last = Some(Instant::now());
        let r = Running { stage, done, total };
        if let Ok(mut g) = state.0.running.lock() {
            *g = Some(r);
        }
        let _ = app.emit("import_progress", r);
    }
}

/// O que foi escolhido: caminhos no computador, documentos no Android.
#[cfg(not(target_os = "android"))]
type Picked = PathBuf;
#[cfg(target_os = "android")]
type Picked = crate::documents::Doc;

/// Vazio = diálogo fechado.
fn pick(app: &AppHandle, origin: Origin) -> Res<Vec<Picked>> {
    let folder_title = tr(
        "Importar e-mails desta pasta",
        "Import emails from this folder",
        "Importar correos de esta carpeta",
    );
    let files =
        app.dialog()
            .file()
            .set_title(tr("Importar e-mails", "Import emails", "Importar correos"));
    #[cfg(target_os = "android")]
    {
        let unreadable = |_| {
            CmdError::new(
                "destination",
                "Não foi possível abrir o que você escolheu. Tente de outra pasta.".into(),
            )
        };
        match origin {
            Origin::Thunderbird => Ok(Vec::new()),
            Origin::Folder => crate::folder::pick(app, folder_title)?
                .map(|f| crate::android::folder_doc(&f.text()))
                .into_iter()
                .collect::<Result<_, _>>()
                .map_err(unreadable),
            // Sem filtro: o Android não conhece o tipo de um .mbox.
            Origin::Files => files
                .blocking_pick_files()
                .unwrap_or_default()
                .iter()
                .map(crate::android::picked_doc)
                .collect::<Result<_, _>>()
                .map_err(unreadable),
        }
    }
    #[cfg(not(target_os = "android"))]
    Ok(match origin {
        Origin::Thunderbird => import::thunderbird_roots(),
        Origin::Folder => crate::pick_folder(app, folder_title).into_iter().collect(),
        Origin::Files => files
            .add_filter(
                tr(
                    "E-mails (.eml, .mbox)",
                    "Emails (.eml, .mbox)",
                    "Correos (.eml, .mbox)",
                ),
                &["eml", "mbox", "mbx"],
            )
            .add_filter(
                tr("Todos os arquivos", "All files", "Todos los archivos"),
                &["*"],
            )
            .blocking_pick_files()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| p.into_path().ok())
            .collect(),
    })
}

/// Onde procurar. No Android, uma cópia na área privada do app. `None` =
/// cancelado.
fn roots(app: &AppHandle, state: &ImportState, picked: Vec<Picked>) -> Res<Option<Vec<PathBuf>>> {
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, state);
        Ok(Some(picked))
    }
    #[cfg(target_os = "android")]
    {
        let root = &app.state::<AppState>().profile.location.root;
        drop_copies(root);
        crate::documents::bring_in(
            &crate::android::Saf,
            picked,
            &copies(root),
            crate::android::private_space(),
            &state.0.cancel,
            &mut reporter(app, Stage::Scan),
        )
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::StorageFull => CmdError::new(
                "no_space",
                "Não há espaço suficiente no celular para importar isto.".into(),
            ),
            _ => CmdError::new(
                "destination",
                "Não foi possível abrir o que você escolheu. Tente de outra pasta.".into(),
            ),
        })
    }
}

/// Escolhe a origem e procura as mensagens em segundo plano. `false` =
/// diálogo fechado. O fim vem em `import_done`.
#[tauri::command]
pub async fn import_pick(app: AppHandle, origin: Origin) -> Res<bool> {
    let dialog_app = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || pick(&dialog_app, origin))
        .await
        .map_err(broken)??;
    if picked.is_empty() {
        return Ok(false);
    }
    let state = app.state::<AppState>().import.clone();
    let guard = state.begin(Stage::Scan)?;
    tauri::async_runtime::spawn_blocking(move || {
        let found = roots(&app, &state, picked).map(|r| {
            r.and_then(|r| import::scan(&r, &state.0.cancel, &mut reporter(&app, Stage::Scan)))
        });
        let (error, message) = match &found {
            Ok(Some(_)) => (None, None),
            Ok(None) => (Some("cancelled"), None),
            Err(e) => (Some(e.code()), Some(e.message().to_string())),
        };
        let found = found.ok().flatten().unwrap_or_default();
        if found.is_empty() {
            drop_copies(&app.state::<AppState>().profile.location.root);
        }
        if let Ok(mut g) = state.0.groups.lock() {
            *g = found;
        }
        // A interface relê o estado ao receber o evento: libera antes.
        drop(guard);
        let done = Done {
            stage: Stage::Scan,
            error,
            message,
            report: None,
        };
        let _ = app.emit("import_done", done);
    });
    Ok(true)
}

/// Importa os grupos escolhidos (posições na lista mostrada). Sem conta, vai
/// para o arquivo local; `email` diz quais mensagens são do próprio usuário.
#[tauri::command]
pub async fn import_run(
    app: AppHandle,
    chosen: Vec<usize>,
    account_id: Option<String>,
    email: String,
    folder_id: Option<i64>,
) -> Res<()> {
    let st = app.state::<AppState>();
    let state = st.import.clone();
    let groups: Vec<Group> = {
        let all = state.0.groups.lock().map_err(broken)?;
        chosen.iter().filter_map(|i| all.get(*i).cloned()).collect()
    };
    let email = email.trim().to_string();
    if groups.is_empty() || !(email.is_empty() || valid_email(&email)) {
        return Err(CoreError::InvalidInput("endereço de e-mail".into()).into());
    }
    let guard = state.begin(Stage::Import)?;
    let account = {
        let s = st.store.lock().map_err(broken)?;
        match account_id {
            Some(id) if s.mail_accounts()?.iter().any(|a| a.account.id == id) => id,
            Some(_) => return Err(CoreError::NotFound.into()),
            None => s.local_account_ensure(&email)?,
        }
    };
    let (engine, busy) = (st.engine.clone(), st.mail_busy.clone());
    let worker = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let result = engine.import(
            &account,
            &groups,
            folder_id,
            &state.0.cancel,
            &mut reporter(&worker, Stage::Import),
        );
        if result.as_ref().is_ok_and(|r| !r.cancelled)
            && let Ok(mut g) = state.0.groups.lock()
        {
            g.clear();
            drop_copies(&worker.state::<AppState>().profile.location.root);
        }
        drop(guard);
        // Mesmo interrompida, o que entrou vira conversa.
        spawn_index_soon(&worker, &engine, &busy, &account);
        let done = match result {
            Ok(r) => Done {
                stage: Stage::Import,
                error: None,
                message: None,
                report: Some(r),
            },
            Err(e) => {
                let e = CmdError::from(e);
                Done {
                    stage: Stage::Import,
                    error: Some(e.code()),
                    message: Some(e.message().to_string()),
                    report: None,
                }
            }
        };
        let _ = worker.emit("import_done", done);
    });
    Ok(())
}

#[tauri::command]
pub async fn import_cancel(state: State<'_, AppState>) -> Res<()> {
    state.import.0.cancel.store(true, Ordering::SeqCst);
    Ok(())
}

/// Desiste da escolha, sem importar.
#[tauri::command]
pub async fn import_clear(state: State<'_, AppState>) -> Res<()> {
    let _guard = state.import.begin(Stage::Scan)?;
    state.import.0.groups.lock().map_err(broken)?.clear();
    drop_copies(&state.profile.location.root);
    Ok(())
}
