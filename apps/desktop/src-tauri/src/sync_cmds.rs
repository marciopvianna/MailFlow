//! Sincronização entre dispositivos (ADR 0026): entrar, ver o estado e o
//! laço de fundo. A chave fica no cofre do SO e só atravessa o IPC quando o
//! usuário pede para vê-la ou a digita. Eventos levam contagens e códigos.

use mailflow_core::lang::tr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mailflow_backup::{BackupError, BackupKey, Destination, LocalFolder};
use mailflow_drive::DriveFolder;
use mailflow_storage::backup::TargetKind;
use mailflow_storage::sync::{NewSync, Receiver, SyncDevice, SyncKind, SyncState};
use mailflow_sync::{self as sy, Job, Report, SyncError};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;
use crate::backup_cmds::{self as backup, blocking, with_store};
use crate::commands::{CmdError, unix_now};
use crate::drive_cmds::{self as drive, Access};
use crate::mail_cmds;

type Res<T> = Result<T, CmdError>;

const FIRST: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(2 * 60);
/// Depois de trazer mensagens: as conversas já existem e as marcas que
/// esperavam por elas podem valer.
const AFTER_MAIL: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Inner {
    running: AtomicBool,
    cancel: Arc<AtomicBool>,
    last: Mutex<Report>,
}

#[derive(Default, Clone)]
pub struct SyncRun(Arc<Inner>);

struct Guard(SyncRun);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.0.running.store(false, Ordering::SeqCst);
    }
}

impl SyncRun {
    fn begin(&self) -> Option<Guard> {
        if self.0.running.swap(true, Ordering::SeqCst) {
            return None;
        }
        self.0.cancel.store(false, Ordering::SeqCst);
        Some(Guard(self.clone()))
    }

    fn running(&self) -> bool {
        self.0.running.load(Ordering::SeqCst)
    }
}

fn busy() -> CmdError {
    CmdError::new("busy", "A sincronização está em andamento.".into())
}

fn text(code: &str) -> &'static str {
    match code {
        "destination" => "A pasta da sincronização não está acessível.",
        "not_found" => "Não encontrei esta sincronização no lugar indicado.",
        "wrong_key" => "Esta chave não é a desta sincronização.",
        "invalid_key" => "Isto não é uma chave. Ela começa com AGE-SECRET-KEY.",
        "damaged" => "Um arquivo da sincronização está danificado ou foi alterado.",
        "newer_format" => "Outro dispositivo usa uma versão mais nova do MailFlow.",
        "no_space" => "Não há espaço suficiente.",
        "sign_in" => "O acesso ao Google Drive expirou ou foi retirado.",
        "api_disabled" => "A API do Google Drive não está ativada no seu projeto do Google Cloud.",
        "offline" => "Sem conexão com o Google Drive.",
        "missing_key" => "A chave da sincronização não está no cofre.",
        "revoked" => "Este dispositivo foi retirado da sincronização.",
        "cancelled" => "Cancelado.",
        _ => "Não foi possível sincronizar. Tente de novo.",
    }
}

fn err(e: SyncError) -> CmdError {
    CmdError::new(e.code(), text(e.code()).into())
}

fn place_err(e: BackupError) -> CmdError {
    err(SyncError::Place(e))
}

fn state_of(st: &AppState) -> Res<SyncState> {
    with_store(st, |s| s.sync_state())?
        .ok_or_else(|| CmdError::new("not_found", "A sincronização não está ligada.".into()))
}

fn work_dir(st: &AppState) -> PathBuf {
    st.profile.location.root.join("cache").join("sync-tmp")
}

fn open_drive(a: &Access, id: &str, cancel: Option<Arc<AtomicBool>>) -> Res<DriveFolder> {
    let s = match cancel {
        Some(c) => a.session(c, Duration::from_secs(1)),
        None => a.quick(),
    };
    DriveFolder::named(s, id, sy::FOLDER).map_err(place_err)
}

fn device_name() -> String {
    if cfg!(target_os = "android") {
        return "Celular Android".into();
    }
    std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Computador".into())
}

#[derive(Debug, Serialize)]
pub struct Status {
    state: Option<SyncState>,
    has_key: bool,
    running: bool,
    devices: Vec<SyncDevice>,
    receivers: Vec<Receiver>,
    /// Mensagens à espera de a conta delas ser conectada aqui.
    waiting: u32,
    /// Já há um acesso ao Google Drive neste computador, o do backup.
    drive_ready: bool,
}

#[tauri::command]
pub async fn sync_status(app: AppHandle) -> Res<Status> {
    blocking(move || {
        let st = app.state::<AppState>();
        let (state, devices, receivers) = with_store(&st, |s| {
            Ok((s.sync_state()?, s.sync_devices()?, s.sync_receivers()?))
        })?;
        let has_key = state
            .as_ref()
            .is_some_and(|s| matches!(backup::key_in_vault(&st, &s.sync_id), Ok(Some(_))));
        Ok(Status {
            has_key,
            running: st.sync.running(),
            devices,
            receivers,
            waiting: st.sync.0.last.lock().map_or(0, |r| r.waiting),
            drive_ready: state.is_none() && matches!(backup_access(&st), Ok(Some(_))),
            state,
        })
    })
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Where {
    Folder,
    Drive,
}

/// Acesso do backup no Drive, para não pedir o login duas vezes.
fn backup_access(st: &AppState) -> Res<Option<Access>> {
    match with_store(st, |s| s.backup_target())? {
        Some(t) if t.kind == TargetKind::GoogleDrive => drive::stored(st, &t.id),
        _ => Ok(None),
    }
}

fn access(app: &AppHandle) -> Res<Option<Access>> {
    if let Some(a) = backup_access(&app.state::<AppState>())?
        && a.quick().about().is_ok()
    {
        return Ok(Some(a));
    }
    drive::access_for_restore(app)
}

fn none_yet(st: &AppState) -> Res<()> {
    if with_store(st, |s| s.sync_state())?.is_some() {
        return Err(CmdError::new(
            "invalid_input",
            "Este dispositivo já está numa sincronização.".into(),
        ));
    }
    Ok(())
}

/// Guarda a chave, liga este dispositivo e começa a primeira rodada.
fn enter(
    app: &AppHandle,
    id: &str,
    key: &BackupKey,
    place: (SyncKind, String, Option<&Access>),
    content: bool,
    first: bool,
) -> Res<()> {
    let st = app.state::<AppState>();
    let (kind, path, access) = place;
    let go = || -> Res<()> {
        backup::store_key(&st, id, key)?;
        if let Some(a) = access {
            drive::store(&st, id, a)?;
        }
        with_store(&st, |s| {
            s.sync_setup(&NewSync {
                sync_id: id,
                kind,
                path: &path,
                content,
                name: &device_name(),
                platform: std::env::consts::OS,
                first,
            })
        })
    };
    if let Err(e) = go() {
        let _ = drive::forget(&st, id);
        let _ = backup::forget_key(&st, id);
        return Err(e);
    }
    start(app);
    Ok(())
}

/// Começa uma sincronização nova. `false` = diálogo fechado.
#[tauri::command]
pub async fn sync_create(app: AppHandle, place: Where, content: bool) -> Res<bool> {
    blocking(move || {
        let st = app.state::<AppState>();
        none_yet(&st)?;
        let id = uuid::Uuid::new_v4().hyphenated().to_string();
        let key = BackupKey::generate();
        match place {
            Where::Folder => {
                let Some(dir) = crate::pick_folder(&app, tr("Pasta que os dispositivos dividem", "Folder the devices share", "Carpeta que comparten los dispositivos"))
                else {
                    return Ok(false);
                };
                if dir.starts_with(&st.profile.location.root) {
                    return Err(CmdError::new(
                        "invalid_input",
                        "Esta é a pasta dos próprios e-mails. Escolha uma que os outros dispositivos também vejam."
                            .into(),
                    ));
                }
                let root = dir.join(sy::FOLDER).join(&id);
                std::fs::create_dir_all(&root)
                    .map_err(|e| place_err(mailflow_backup::dest_err(e)))?;
                sy::create(&LocalFolder::new(root.clone()), &work_dir(&st), &key, &id, unix_now())
                    .map_err(err)?;
                let path = root.to_string_lossy().into_owned();
                enter(&app, &id, &key, (SyncKind::Local, path, None), content, true)?;
            }
            Where::Drive => {
                let Some(a) = access(&app)? else {
                    return Ok(false);
                };
                let (email, _) = a
                    .quick()
                    .about()
                    .map_err(|e| place_err(mailflow_backup::dest_err(e)))?;
                sy::create(&open_drive(&a, &id, None)?, &work_dir(&st), &key, &id, unix_now())
                    .map_err(err)?;
                enter(&app, &id, &key, (SyncKind::GoogleDrive, email, Some(&a)), content, true)?;
            }
        }
        Ok(true)
    })
    .await
}

/// Entra numa sincronização que outro dispositivo criou.
#[tauri::command]
pub async fn sync_join(app: AppHandle, place: Where, key: String, content: bool) -> Res<bool> {
    blocking(move || {
        let st = app.state::<AppState>();
        none_yet(&st)?;
        let key = BackupKey::parse(&key).map_err(place_err)?;
        // Entre várias, a chave diz qual é.
        let mut refused = SyncError::Place(BackupError::NotFound);
        match place {
            Where::Folder => {
                let Some(dir) = crate::pick_folder(
                    &app,
                    tr(
                        "Pasta da sincronização",
                        "Sync folder",
                        "Carpeta de sincronización",
                    ),
                ) else {
                    return Ok(false);
                };
                for (path, m) in sy::find(&dir) {
                    match sy::check_key(&LocalFolder::new(path.clone()), &key, &m.sync_id) {
                        Ok(()) => {
                            let path = path.to_string_lossy().into_owned();
                            enter(
                                &app,
                                &m.sync_id,
                                &key,
                                (SyncKind::Local, path, None),
                                content,
                                false,
                            )?;
                            return Ok(true);
                        }
                        Err(e) => refused = e,
                    }
                }
            }
            Where::Drive => {
                let Some(a) = access(&app)? else {
                    return Ok(false);
                };
                let s = a.quick();
                let (email, _) = s
                    .about()
                    .map_err(|e| place_err(mailflow_backup::dest_err(e)))?;
                for id in mailflow_drive::find_ids(&s).map_err(place_err)? {
                    let d = open_drive(&a, &id, None)?;
                    match sy::read_marker(&d) {
                        Ok(m) if m.sync_id == id => {}
                        // A pasta de um backup.
                        Ok(_) | Err(SyncError::Place(BackupError::NotFound)) => continue,
                        Err(e) => {
                            refused = e;
                            continue;
                        }
                    }
                    match sy::check_key(&d, &key, &id) {
                        Ok(()) => {
                            enter(
                                &app,
                                &id,
                                &key,
                                (SyncKind::GoogleDrive, email, Some(&a)),
                                content,
                                false,
                            )?;
                            return Ok(true);
                        }
                        Err(e) => refused = e,
                    }
                }
            }
        }
        Err(err(refused))
    })
    .await
}

/// Novo login, quando o Google encerra o acesso.
#[tauri::command]
pub async fn sync_reconnect(app: AppHandle) -> Res<bool> {
    blocking(move || {
        let st = app.state::<AppState>();
        let s = state_of(&st)?;
        if s.kind != SyncKind::GoogleDrive {
            return Err(place_err(BackupError::NotFound));
        }
        let Some(a) = drive::access_for_restore(&app)? else {
            return Ok(false);
        };
        let m = sy::read_marker(&open_drive(&a, &s.sync_id, None)?).map_err(err)?;
        if m.sync_id != s.sync_id {
            return Err(place_err(BackupError::NotFound));
        }
        drive::store(&st, &s.sync_id, &a)?;
        start(&app);
        Ok(true)
    })
    .await
}

#[derive(Debug, Clone, Serialize)]
struct Done<'a> {
    error: Option<&'static str>,
    message: Option<&'static str>,
    #[serde(flatten)]
    report: &'a Report,
}

fn run_once(st: &AppState, s: &SyncState) -> Result<Report, &'static str> {
    let key = match backup::key_in_vault(st, &s.sync_id) {
        Ok(Some(k)) => k,
        Ok(None) => return Err("missing_key"),
        Err(e) => return Err(e.code()),
    };
    let dest: Box<dyn Destination> = match s.kind {
        SyncKind::Local => Box::new(LocalFolder::new(PathBuf::from(&s.path))),
        SyncKind::GoogleDrive => {
            let a = drive::stored(st, &s.sync_id)
                .map_err(|e| e.code())?
                .ok_or("sign_in")?;
            Box::new(
                open_drive(&a, &s.sync_id, Some(st.sync.0.cancel.clone())).map_err(|e| e.code())?,
            )
        }
    };
    let root: &Path = &st.profile.location.root;
    sy::run(
        &Job {
            engine: &st.engine,
            store: &st.store,
            root,
            work: &work_dir(st),
            now: unix_now(),
        },
        dest.as_ref(),
        &key,
        &st.sync.0.cancel,
    )
    .map_err(|e| e.code())
}

/// Uma rodada sem janela. Devolve as contas que receberam mensagens.
#[cfg(target_os = "android")]
pub fn run_headless(st: &AppState) -> Vec<String> {
    let Ok(s) = state_of(st) else {
        return Vec::new();
    };
    let result = run_once(st, &s);
    let _ = with_store(st, |s| s.sync_finish(result.as_ref().err().copied()));
    result
        .map(|r| r.accounts.into_iter().collect())
        .unwrap_or_default()
}

/// Uma rodada inteira. Devolve se vieram mensagens novas.
fn round(app: &AppHandle) -> bool {
    let st = app.state::<AppState>();
    let Some(guard) = st.sync.begin() else {
        return false;
    };
    let Ok(s) = state_of(&st) else { return false };
    let _ = app.emit("sync_started", ());
    let result = run_once(&st, &s);
    let error = result.as_ref().err().copied();
    if error != Some("cancelled") {
        let _ = with_store(&st, |s| s.sync_finish(error));
    }
    let report = result.unwrap_or_default();
    for id in &report.accounts {
        mail_cmds::spawn_index_soon(app, &st.engine, &st.mail_busy, id);
    }
    if report.changed {
        let _ = app.emit("conversations_changed", ());
    }
    drop(guard);
    let _ = app.emit(
        "sync_done",
        Done {
            error,
            message: error.map(text),
            report: &report,
        },
    );
    let news = !report.accounts.is_empty();
    if let Ok(mut l) = st.sync.0.last.lock() {
        *l = report;
    }
    news
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let worker = app.clone();
            let news = tauri::async_runtime::spawn_blocking(move || round(&worker)).await;
            if !news.unwrap_or(false) {
                return;
            }
            tokio::time::sleep(AFTER_MAIL).await;
        }
    });
}

#[tauri::command]
pub async fn sync_run(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    state_of(&state)?;
    if state.sync.running() {
        return Err(busy());
    }
    start(&app);
    Ok(())
}

#[tauri::command]
pub async fn sync_cancel(state: State<'_, AppState>) -> Res<()> {
    state.sync.0.cancel.store(true, Ordering::SeqCst);
    Ok(())
}

/// Sai da sincronização. E-mails, pastas e marcas daqui ficam; os outros
/// dispositivos continuam.
#[tauri::command]
pub async fn sync_forget(state: State<'_, AppState>) -> Res<()> {
    let Some(_guard) = state.sync.begin() else {
        return Err(busy());
    };
    let s = state_of(&state)?;
    with_store(&state, |db| db.sync_forget())?;
    if s.kind == SyncKind::GoogleDrive {
        drive::forget(&state, &s.sync_id)?;
    }
    // Tudo o que ela abre já está aqui; para voltar, outro aparelho a mostra.
    backup::forget_key(&state, &s.sync_id)
}

#[tauri::command]
pub async fn sync_key_show(app: AppHandle) -> Res<String> {
    blocking(move || {
        let st = app.state::<AppState>();
        let s = state_of(&st)?;
        backup::key_in_vault(&st, &s.sync_id)?
            .map(|k| k.secret_text())
            .ok_or_else(|| CmdError::new("missing_key", text("missing_key").into()))
    })
    .await
}

#[tauri::command]
pub async fn sync_set_content(app: AppHandle, state: State<'_, AppState>, on: bool) -> Res<()> {
    with_store(&state, |s| s.sync_set_content(on))?;
    start(&app);
    Ok(())
}

#[tauri::command]
pub async fn sync_clear_conflicts(state: State<'_, AppState>) -> Res<()> {
    with_store(&state, |s| s.sync_clear_conflicts())
}

#[tauri::command]
pub async fn sync_revoke(app: AppHandle, state: State<'_, AppState>, device: String) -> Res<()> {
    with_store(&state, |s| s.sync_revoke(&device))?;
    start(&app);
    Ok(())
}

#[tauri::command]
pub async fn sync_receive_here(
    app: AppHandle,
    state: State<'_, AppState>,
    account: String,
) -> Res<()> {
    with_store(&state, |s| s.sync_receive_here(&account))?;
    start(&app);
    Ok(())
}

pub fn start_background(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST).await;
        loop {
            let on = with_store(&app.state::<AppState>(), |s| s.sync_state());
            // Retirado ou sem chave: insistir não resolve.
            let on = matches!(on, Ok(Some(s))
                if !matches!(s.last_error.as_deref(), Some("revoked" | "missing_key")));
            let mut wait = EVERY;
            if on {
                let worker = app.clone();
                let news = tauri::async_runtime::spawn_blocking(move || round(&worker)).await;
                if news.unwrap_or(false) {
                    wait = AFTER_MAIL;
                }
            }
            tokio::time::sleep(wait).await;
        }
    });
}
