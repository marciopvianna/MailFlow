//! Commands de backup e restauração (Fase 4, ADR 0017).
//!
//! Pastas são escolhidas só em diálogos do sistema, abertos aqui. A chave de
//! recuperação fica no cofre do SO e atravessa o IPC apenas quando o usuário
//! pede para vê-la ou a informa. Eventos (`backup_progress`, `backup_done`)
//! levam contagens e códigos.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mailflow_backup as bk;
use mailflow_backup::{BackupError, BackupKey, Destination, LocalFolder, Progress};
use mailflow_storage::backup::{BackupTarget, Frequency};
use mailflow_storage::profile::{self, DataMode};
use mailflow_vault::{SecretKind, SecretRef, Vault};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::AppState;
use crate::commands::{CmdError, unix_now};

type Res<T> = Result<T, CmdError>;

/// O agendador olha a cada tanto; falha não é repetida antes de uma hora.
const TICK: Duration = Duration::from_secs(5 * 60);
const FIRST_TICK: Duration = Duration::from_secs(2 * 60);
const RETRY_SECS: i64 = 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Backup,
    Verify,
    Restore,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Running {
    kind: Kind,
    done: u64,
    total: u64,
}

struct Source {
    /// (pasta do backup, identificação), na ordem mostrada.
    backups: Vec<(PathBuf, String)>,
    /// Chave informada nesta restauração, se não estava no cofre.
    typed: Option<String>,
}

#[derive(Default)]
struct Inner {
    running: Mutex<Option<Running>>,
    cancel: AtomicBool,
    source: Mutex<Option<Source>>,
    /// Perfil restaurado à espera da confirmação do usuário.
    restored: Mutex<Option<PathBuf>>,
}

#[derive(Default, Clone)]
pub struct BackupState(Arc<Inner>);

impl BackupState {
    fn running(&self) -> Option<Running> {
        self.0.running.lock().ok().and_then(|g| *g)
    }

    /// Uma operação de backup por vez.
    fn begin(&self, kind: Kind) -> Res<Guard> {
        let mut g = self.0.running.lock().map_err(|_| busy())?;
        if g.is_some() {
            return Err(busy());
        }
        *g = Some(Running {
            kind,
            done: 0,
            total: 0,
        });
        self.0.cancel.store(false, Ordering::SeqCst);
        Ok(Guard(self.clone()))
    }
}

struct Guard(BackupState);

impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(mut g) = self.0.0.running.lock() {
            *g = None;
        }
    }
}

fn busy() -> CmdError {
    CmdError::new(
        "busy",
        "Já há um backup ou uma restauração em andamento.".into(),
    )
}

impl From<BackupError> for CmdError {
    fn from(e: BackupError) -> Self {
        let text = match &e {
            BackupError::Core(c) => return CmdError::from_core(c),
            BackupError::Destination => {
                "A pasta do backup não está acessível. Conecte o disco ou a rede e tente de novo."
            }
            BackupError::NoSpace => "Não há espaço suficiente no disco.",
            BackupError::WrongKey => "Esta chave não é a deste backup.",
            BackupError::InvalidKey => {
                "Isto não é uma chave de recuperação. Ela começa com AGE-SECRET-KEY."
            }
            BackupError::Damaged => "Os arquivos do backup estão danificados ou foram alterados.",
            BackupError::Newer => "Este backup foi feito por uma versão mais nova do MailFlow.",
            BackupError::NotFound => "Não encontrei um backup do MailFlow nesta pasta.",
            BackupError::Cancelled => "Cancelado.",
            BackupError::Local => "Falha ao ler ou gravar arquivos neste computador.",
        };
        CmdError::new(e.code(), text.into())
    }
}

fn vault(st: &AppState) -> Res<&Vault> {
    st.vault
        .get_or_init(Vault::native)
        .as_ref()
        .map_err(|e| CmdError::new(e.code(), e.to_string()))
}

fn key_in_vault(st: &AppState, backup_id: &str) -> Res<Option<BackupKey>> {
    let fail = |e: mailflow_vault::VaultError| CmdError::new(e.code(), e.to_string());
    let r = SecretRef::new(backup_id, SecretKind::BackupKey).map_err(fail)?;
    match vault(st)?.get(&r).map_err(fail)? {
        Some(t) => Ok(Some(BackupKey::parse(&t)?)),
        None => Ok(None),
    }
}

fn store_key(st: &AppState, backup_id: &str, key: &BackupKey) -> Res<()> {
    let fail = |e: mailflow_vault::VaultError| CmdError::new(e.code(), e.to_string());
    let r = SecretRef::new(backup_id, SecretKind::BackupKey).map_err(fail)?;
    vault(st)?.set(&r, &key.secret_text()).map_err(fail)?;
    // Sem a chave guardada o backup seria inútil: confere antes de seguir.
    if !key_in_vault(st, backup_id)?.is_some_and(|k| k.same_as(key)) {
        return Err(CmdError::new(
            "vault_failure",
            "O cofre do sistema não guardou a chave do backup.".into(),
        ));
    }
    Ok(())
}

fn missing_key() -> CmdError {
    CmdError::new(
        "missing_key",
        "A chave deste backup não está no cofre deste computador. Informe a chave de recuperação."
            .into(),
    )
}

fn with_store<T>(
    st: &AppState,
    f: impl FnOnce(&mut mailflow_storage::Store) -> Result<T, mailflow_core::CoreError>,
) -> Res<T> {
    let mut g = st
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?;
    f(&mut g).map_err(|e| CmdError::from_core(&e))
}

fn target(st: &AppState) -> Res<BackupTarget> {
    with_store(st, |s| s.backup_target())?
        .ok_or_else(|| CmdError::new("not_found", "Nenhum backup configurado.".into()))
}

/// Executa fora da thread da interface.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| CmdError::new("internal", "Operação interrompida.".into()))?
}

#[derive(Debug, Serialize)]
pub struct Status {
    target: Option<BackupTarget>,
    /// Falso com o disco externo desligado ou a pasta movida.
    reachable: bool,
    /// O destino está no mesmo disco dos e-mails.
    same_disk: bool,
    has_key: bool,
    running: Option<Running>,
    /// Restauração pronta, à espera de confirmação.
    restored: Option<String>,
    /// Perfil anterior, quando este veio de uma restauração.
    previous: Option<String>,
    /// Modo portátil ou de teste: a troca de perfil não se aplica.
    can_restore: bool,
}

fn same_disk(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let dev = |p: &Path| std::fs::metadata(p).map(|m| m.dev()).ok();
        dev(a).is_some() && dev(a) == dev(b)
    }
    #[cfg(not(unix))]
    {
        let drive = |p: &Path| {
            p.components()
                .next()
                .map(|c| c.as_os_str().to_ascii_lowercase())
        };
        drive(a) == drive(b)
    }
}

fn shown(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

#[tauri::command]
pub async fn backup_status(app: AppHandle) -> Res<Status> {
    blocking(move || {
        let st = app.state::<AppState>();
        let t = with_store(&st, |s| s.backup_target())?;
        let loc = &st.profile.location;
        let (mut reachable, mut same, mut has_key) = (false, false, false);
        if let Some(t) = &t {
            let p = Path::new(&t.path);
            reachable = p.join("backup.json").is_file();
            same = same_disk(p, &loc.root);
            has_key = matches!(key_in_vault(&st, &t.id), Ok(Some(_)));
        }
        Ok(Status {
            target: t,
            reachable,
            same_disk: same,
            has_key,
            running: st.backup.running(),
            restored: st
                .backup
                .0
                .restored
                .lock()
                .ok()
                .and_then(|g| g.as_deref().map(shown)),
            previous: profile::previous_root(loc).as_deref().map(shown),
            can_restore: matches!(loc.mode, DataMode::Standard | DataMode::Custom),
        })
    })
    .await
}

/// Escolhe a pasta, cria a chave e prepara o destino. `false` = diálogo
/// fechado. O primeiro backup começa em seguida.
#[tauri::command]
pub async fn backup_setup(app: AppHandle) -> Res<bool> {
    blocking(move || {
        let st = app.state::<AppState>();
        if st.backup.running().is_some() {
            return Err(busy());
        }
        let picked = app
            .dialog()
            .file()
            .set_title("Guardar o backup nesta pasta")
            .blocking_pick_folder();
        let Some(dir) = picked.and_then(|p| p.into_path().ok()) else {
            return Ok(false);
        };
        if dir.starts_with(&st.profile.location.root) {
            return Err(CmdError::new(
                "invalid_input",
                "Esta é a pasta dos próprios e-mails. Escolha outra, de preferência em outro disco."
                    .into(),
            ));
        }
        let id = uuid::Uuid::new_v4().hyphenated().to_string();
        let root = dir.join(bk::FOLDER).join(&id);
        std::fs::create_dir_all(&root).map_err(|_| {
            CmdError::new(
                "destination",
                "Não foi possível gravar nesta pasta. Escolha outra.".into(),
            )
        })?;
        let key = BackupKey::generate();
        store_key(&st, &id, &key)?;
        let dest = LocalFolder::new(root.clone());
        bk::create(&dest, &work_dir(&st), &id, unix_now())?;
        with_store(&st, |s| s.backup_target_set(&id, &shown(&root)))?;
        start(&app, Kind::Backup)?;
        Ok(true)
    })
    .await
}

fn work_dir(st: &AppState) -> PathBuf {
    st.profile.location.root.join("backups").join("tmp")
}

#[derive(Debug, Clone, Default, Serialize)]
struct Done {
    kind: Option<Kind>,
    /// Código estável e texto, se falhou.
    error: Option<&'static str>,
    message: Option<String>,
    /// Mensagens no ponto de restauração, conferidas ou restauradas.
    messages: u64,
    /// Novas no backup.
    added: u64,
    /// Sem cópia, danificadas ou não devolvidas.
    problems: u64,
}

/// Emite o andamento no máximo quatro vezes por segundo.
fn reporter(app: &AppHandle, kind: Kind) -> impl FnMut(Progress) + use<> {
    let (app, state) = (app.clone(), app.state::<AppState>().backup.clone());
    let mut last: Option<Instant> = None;
    move |p| {
        if p.done < p.total && last.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
            return;
        }
        last = Some(Instant::now());
        let r = Running {
            kind,
            done: p.done,
            total: p.total,
        };
        if let Ok(mut g) = state.0.running.lock() {
            *g = Some(r);
        }
        let _ = app.emit("backup_progress", r);
    }
}

/// Começa backup ou conferência em segundo plano; o fim vem em `backup_done`.
fn start(app: &AppHandle, kind: Kind) -> Res<()> {
    let guard = app.state::<AppState>().backup.begin(kind)?;
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let result = match kind {
            Kind::Verify => verify_now(&app),
            _ => run_now(&app),
        };
        finish(&app, kind, guard, result);
    });
    Ok(())
}

fn finish(app: &AppHandle, kind: Kind, guard: Guard, result: Res<Done>) {
    let done = match result {
        Ok(d) => Done {
            kind: Some(kind),
            ..d
        },
        Err(e) => Done {
            kind: Some(kind),
            error: Some(e.code()),
            message: Some(e.message().to_string()),
            ..Done::default()
        },
    };
    // A interface relê o estado ao receber o evento: libera antes.
    drop(guard);
    let _ = app.emit("backup_done", done);
}

fn run_now(app: &AppHandle) -> Res<Done> {
    let st = app.state::<AppState>();
    let t = target(&st)?;
    let go = || -> Res<bk::RunReport> {
        let key = key_in_vault(&st, &t.id)?.ok_or_else(missing_key)?;
        let dest = LocalFolder::new(PathBuf::from(&t.path));
        let loc = &st.profile.location;
        Ok(bk::run(
            &bk::Job {
                store: &st.store,
                root: &loc.root,
                database: &loc.database_path(),
                work: &work_dir(&st),
                target_id: &t.id,
                app_version: env!("CARGO_PKG_VERSION"),
                now: unix_now(),
            },
            &dest,
            &key,
            &st.backup.0.cancel,
            &mut reporter(app, Kind::Backup),
        )?)
    };
    let r = go();
    match &r {
        Ok(rep) => with_store(&st, |s| s.backup_finish(&t.id, None, rep.problems))?,
        // Cancelar não é falha: o aviso anterior continua valendo.
        Err(e) if e.code() == "cancelled" => {}
        Err(e) => with_store(&st, |s| s.backup_finish(&t.id, Some(e.code()), 0))?,
    }
    r.map(|rep| Done {
        messages: rep.messages,
        added: rep.added,
        problems: rep.problems.into(),
        ..Done::default()
    })
}

fn verify_now(app: &AppHandle) -> Res<Done> {
    let st = app.state::<AppState>();
    let t = target(&st)?;
    let key = key_in_vault(&st, &t.id)?.ok_or_else(missing_key)?;
    let dest = LocalFolder::new(PathBuf::from(&t.path));
    dest.open("backup.json")
        .map_err(|_| BackupError::Destination)?;
    let last = bk::snapshots(&dest)?
        .into_iter()
        .next()
        .ok_or(BackupError::NotFound)?;
    let rep = bk::verify(
        &dest,
        &key,
        &t.id,
        &last.name,
        &st.backup.0.cancel,
        &mut reporter(app, Kind::Verify),
    )?;
    if rep.damaged_packs.is_empty() {
        with_store(&st, |s| s.backup_verified(&t.id))?;
    } else {
        // O próximo backup envia de novo o que estragou.
        with_store(&st, |s| {
            s.backup_packs_forget(&t.id, &rep.damaged_packs)?;
            s.backup_finish(&t.id, Some("damaged"), 0)
        })?;
    }
    Ok(Done {
        messages: rep.messages,
        problems: rep.damaged_messages,
        ..Done::default()
    })
}

#[tauri::command]
pub async fn backup_run(app: AppHandle) -> Res<()> {
    target(&app.state::<AppState>())?;
    start(&app, Kind::Backup)
}

#[tauri::command]
pub async fn backup_verify(app: AppHandle) -> Res<()> {
    target(&app.state::<AppState>())?;
    start(&app, Kind::Verify)
}

#[tauri::command]
pub async fn backup_cancel(state: State<'_, AppState>) -> Res<()> {
    state.backup.0.cancel.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub async fn backup_set_frequency(state: State<'_, AppState>, frequency: Frequency) -> Res<()> {
    let t = target(&state)?;
    with_store(&state, |s| s.backup_set_frequency(&t.id, frequency))
}

/// Para de usar o destino. As cópias e a chave no cofre ficam.
#[tauri::command]
pub async fn backup_forget(state: State<'_, AppState>) -> Res<()> {
    if state.backup.running().is_some() {
        return Err(busy());
    }
    let t = target(&state)?;
    with_store(&state, |s| s.backup_target_forget(&t.id))
}

/// Chave de recuperação, a pedido do usuário.
#[tauri::command]
pub async fn backup_key_show(app: AppHandle) -> Res<String> {
    blocking(move || {
        let st = app.state::<AppState>();
        let t = target(&st)?;
        Ok(key_in_vault(&st, &t.id)?
            .ok_or_else(missing_key)?
            .secret_text())
    })
    .await
}

/// Salva a chave num arquivo escolhido pelo usuário, fora da pasta do backup.
#[tauri::command]
pub async fn backup_key_save(app: AppHandle) -> Res<bool> {
    blocking(move || {
        let st = app.state::<AppState>();
        let t = target(&st)?;
        let key = key_in_vault(&st, &t.id)?.ok_or_else(missing_key)?;
        let picked = app
            .dialog()
            .file()
            .set_title("Salvar a chave de recuperação")
            .set_file_name("Chave do backup MailFlow.txt")
            .blocking_save_file();
        let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
            return Ok(false);
        };
        let folder = Path::new(&t.path).parent().unwrap_or(Path::new(&t.path));
        if path.starts_with(folder) {
            return Err(CmdError::new(
                "invalid_input",
                "Não guarde a chave junto do backup: quem achar a pasta abriria tudo. Escolha outro lugar."
                    .into(),
            ));
        }
        let text = format!(
            "# Chave de recuperação do backup do MailFlow\r\n\
             # Sem ela o backup não abre. Com ela, qualquer pessoa abre.\r\n\
             # Backup: {}\r\n{}\r\n",
            t.id,
            key.secret_text()
        );
        mailflow_storage::eml::write_durable(&path, text.as_bytes()).map_err(|_| {
            CmdError::new(
                "local_io",
                "Não foi possível gravar nesse lugar. Escolha outra pasta.".into(),
            )
        })?;
        Ok(true)
    })
    .await
}

/// O usuário prova que guardou a chave: ela é comparada e abre o último
/// ponto de restauração. Também devolve a chave ao cofre, se ela faltava.
#[tauri::command]
pub async fn backup_key_confirm(app: AppHandle, text: String) -> Res<()> {
    blocking(move || {
        let st = app.state::<AppState>();
        let t = target(&st)?;
        let typed = BackupKey::parse(&text)?;
        let dest = LocalFolder::new(PathBuf::from(&t.path));
        let last = bk::snapshots(&dest)?.into_iter().next().ok_or_else(|| {
            CmdError::new(
                "not_found",
                "Espere o primeiro backup terminar para confirmar a chave.".into(),
            )
        })?;
        bk::preview(&dest, &typed, &t.id, &last.name)?;
        if !key_in_vault(&st, &t.id)?.is_some_and(|k| k.same_as(&typed)) {
            store_key(&st, &t.id, &typed)?;
        }
        with_store(&st, |s| s.backup_key_confirmed(&t.id))
    })
    .await
}

#[derive(Debug, Serialize)]
pub struct Point {
    /// Posição do backup na pasta e nome do ponto.
    backup: usize,
    snapshot: String,
    has_key: bool,
}

/// Pontos de restauração do backup em uso (`pick = false`) ou de uma pasta
/// escolhida agora. `None` = diálogo fechado.
#[tauri::command]
pub async fn backup_restore_points(app: AppHandle, pick: bool) -> Res<Option<Vec<Point>>> {
    blocking(move || {
        let st = app.state::<AppState>();
        let folder = if pick {
            let picked = app
                .dialog()
                .file()
                .set_title("Pasta onde está o backup do MailFlow")
                .blocking_pick_folder();
            match picked.and_then(|p| p.into_path().ok()) {
                Some(p) => p,
                None => return Ok(None),
            }
        } else {
            PathBuf::from(target(&st)?.path)
        };
        if !folder.is_dir() {
            return Err(BackupError::Destination.into());
        }
        let found = bk::find_backups(&folder)?;
        let mut points = Vec::new();
        for (i, (dir, m)) in found.iter().enumerate() {
            let has_key = matches!(key_in_vault(&st, &m.backup_id), Ok(Some(_)));
            points.extend(
                bk::snapshots(&LocalFolder::new(dir.clone()))?
                    .into_iter()
                    .map(|s| Point {
                        backup: i,
                        snapshot: s.name,
                        has_key,
                    }),
            );
        }
        if points.is_empty() {
            return Err(BackupError::NotFound.into());
        }
        points.sort_by(|a, b| b.snapshot.cmp(&a.snapshot));
        if let Ok(mut g) = st.backup.0.source.lock() {
            *g = Some(Source {
                backups: found.into_iter().map(|(p, m)| (p, m.backup_id)).collect(),
                typed: None,
            });
        }
        Ok(Some(points))
    })
    .await
}

/// Pasta, identificação e chave do backup escolhido para restaurar.
fn source(st: &AppState, index: usize) -> Res<(LocalFolder, String, BackupKey)> {
    let (dir, id, typed) = {
        let g = st.backup.0.source.lock().map_err(|_| busy())?;
        let s = g.as_ref().ok_or(BackupError::NotFound)?;
        let (dir, id) = s.backups.get(index).ok_or(BackupError::NotFound)?.clone();
        (dir, id, s.typed.clone())
    };
    let key = match typed {
        Some(t) => BackupKey::parse(&t)?,
        None => key_in_vault(st, &id)?.ok_or_else(missing_key)?,
    };
    Ok((LocalFolder::new(dir), id, key))
}

#[derive(Debug, Serialize)]
pub struct RestorePreview {
    #[serde(flatten)]
    preview: bk::Preview,
    target: String,
    free_bytes: Option<u64>,
}

/// Pasta nova ao lado da atual.
fn restore_target(st: &AppState) -> Res<PathBuf> {
    let loc = &st.profile.location;
    if !matches!(loc.mode, DataMode::Standard | DataMode::Custom) {
        return Err(CmdError::new(
            "not_allowed",
            "Neste modo a pasta é definida fora do MailFlow, e a restauração não se aplica.".into(),
        ));
    }
    let parent = loc.root.parent().unwrap_or(&loc.root);
    let target = parent.join(format!("MailFlow-restaurado-{}", bk::stamp(unix_now())));
    if !profile::check_location(&target).is_empty() {
        return Err(CmdError::new(
            "not_allowed",
            "A pasta atual está num local inadequado para restaurar.".into(),
        ));
    }
    Ok(target)
}

/// Abre o ponto escolhido e diz o que ele traz, sem gravar nada.
#[tauri::command]
pub async fn backup_restore_preview(
    app: AppHandle,
    backup: usize,
    snapshot: String,
    key: Option<String>,
) -> Res<RestorePreview> {
    blocking(move || {
        let st = app.state::<AppState>();
        if let Some(k) = key {
            BackupKey::parse(&k)?;
            if let Ok(mut g) = st.backup.0.source.lock()
                && let Some(s) = g.as_mut()
            {
                s.typed = Some(k);
            }
        }
        let (dest, id, key) = source(&st, backup)?;
        let target = restore_target(&st)?;
        Ok(RestorePreview {
            preview: bk::preview(&dest, &key, &id, &snapshot)?,
            free_bytes: target.parent().and_then(profile::free_space),
            target: shown(&target),
        })
    })
    .await
}

/// Restaura numa pasta nova. O perfil em uso não é tocado; a troca só
/// acontece em `backup_restore_adopt`.
#[tauri::command]
pub async fn backup_restore_run(app: AppHandle, backup: usize, snapshot: String) -> Res<()> {
    let guard = app.state::<AppState>().backup.begin(Kind::Restore)?;
    tauri::async_runtime::spawn_blocking(move || {
        let go = || -> Res<Done> {
            let st = app.state::<AppState>();
            let (dest, id, key) = source(&st, backup)?;
            let target = restore_target(&st)?;
            let rep = bk::restore(
                &dest,
                &key,
                &id,
                &snapshot,
                &target,
                &st.backup.0.cancel,
                &mut reporter(&app, Kind::Restore),
            )?;
            // Primeira abertura com varredura completa dos arquivos.
            let _ = std::fs::write(target.join(crate::RUNNING_MARKER), b"");
            // O perfil restaurado continua este backup: precisa da chave.
            store_key(&st, &id, &key)?;
            if let Ok(mut g) = st.backup.0.restored.lock() {
                *g = Some(target);
            }
            Ok(Done {
                messages: rep.messages,
                problems: rep.missing,
                ..Done::default()
            })
        };
        let r = go();
        finish(&app, Kind::Restore, guard, r);
    });
    Ok(())
}

/// Passa a usar o perfil restaurado na próxima abertura.
#[tauri::command]
pub async fn backup_restore_adopt(state: State<'_, AppState>) -> Res<()> {
    let target = state
        .backup
        .0
        .restored
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .ok_or(BackupError::NotFound)?;
    profile::adopt_restored_root(&state.profile.location, &target)
        .map_err(|e| CmdError::from_core(&e))
}

/// Volta ao perfil de antes da restauração na próxima abertura.
#[tauri::command]
pub async fn backup_restore_undo(state: State<'_, AppState>) -> Res<()> {
    profile::return_to_previous(&state.profile.location).map_err(|e| CmdError::from_core(&e))
}

/// Está na hora de um backup automático?
fn due(t: &BackupTarget, now: i64) -> bool {
    let Some(every) = t.frequency.interval() else {
        return false;
    };
    t.last_ok_at.is_none_or(|at| now - at >= every)
        && t.last_attempt_at.is_none_or(|at| now - at >= RETRY_SECS)
}

pub fn start_background(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_TICK).await;
        loop {
            let t = with_store(&app.state::<AppState>(), |s| s.backup_target());
            if let Ok(Some(t)) = t
                && due(&t, unix_now())
            {
                // Ocupado agora: fica para a próxima volta.
                let _ = start(&app, Kind::Backup);
            }
            tokio::time::sleep(TICK).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_respects_interval_and_retry() {
        let now = 1_000_000;
        let mut t = BackupTarget {
            id: String::new(),
            path: String::new(),
            frequency: Frequency::Daily,
            created_at: 0,
            key_confirmed_at: None,
            last_ok_at: None,
            last_attempt_at: None,
            last_error: None,
            last_problems: 0,
            last_verified_at: None,
        };
        assert!(due(&t, now));
        t.last_attempt_at = Some(now - 60);
        assert!(!due(&t, now), "falha recente espera");
        t.last_attempt_at = Some(now - 4000);
        assert!(due(&t, now));
        t.last_ok_at = Some(now - 4000);
        assert!(!due(&t, now));
        t.last_ok_at = Some(now - 90_000);
        assert!(due(&t, now));
        t.frequency = Frequency::Weekly;
        assert!(!due(&t, now));
        t.frequency = Frequency::Off;
        t.last_ok_at = None;
        assert!(!due(&t, now));
    }
}
