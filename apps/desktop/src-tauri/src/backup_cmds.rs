//! Commands de backup e restauração (Fase 4, ADR 0017). O que é só do
//! Google Drive fica em `drive_cmds`.
//!
//! Pastas são escolhidas só em diálogos do sistema, abertos aqui. A chave de
//! recuperação fica no cofre do SO e atravessa o IPC apenas quando o usuário
//! pede para vê-la ou a informa. Eventos (`backup_progress`, `backup_done`)
//! levam contagens e códigos.

use mailflow_core::lang::tr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mailflow_backup as bk;
use mailflow_backup::{BackupError, BackupKey, Destination, Progress};
use mailflow_drive::DriveFolder;
use mailflow_storage::backup::{BackupTarget, Frequency, TargetKind};
use mailflow_storage::profile::{self, DataMode};
use mailflow_vault::{SecretKind, SecretRef, Vault};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::{DialogExt, FilePath};

use crate::AppState;
use crate::commands::CmdError;
pub(crate) use crate::commands::unix_now;
use crate::drive_cmds::{self as drive, Access, drive_err};
use crate::folder::{self, Folder};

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
    /// Esperando o login no navegador.
    Login,
    /// Trazendo de volta só uma conta ou conversa.
    Recover,
    /// Relendo cópias antes de remover do servidor (ADR 0022).
    Retention,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Running {
    kind: Kind,
    done: u64,
    total: u64,
}

#[derive(Clone)]
pub(crate) enum Place {
    Folder(Folder),
    Drive(Access),
}

struct Source {
    /// (onde está, identificação), na ordem mostrada.
    backups: Vec<(Place, String)>,
    /// Chave informada nesta restauração, se não estava no cofre.
    typed: Option<String>,
}

#[derive(Default)]
struct Inner {
    running: Mutex<Option<Running>>,
    cancel: Arc<AtomicBool>,
    source: Mutex<Option<Source>>,
    /// Perfil restaurado à espera da confirmação do usuário.
    restored: Mutex<Option<PathBuf>>,
}

#[derive(Default, Clone)]
pub struct BackupState(Arc<Inner>);

impl BackupState {
    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        self.0.cancel.clone()
    }

    pub fn running(&self) -> Option<Running> {
        self.0.running.lock().ok().and_then(|g| *g)
    }

    /// Uma operação de backup por vez.
    pub fn begin(&self, kind: Kind) -> Res<Guard> {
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

pub struct Guard(BackupState);

impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(mut g) = self.0.0.running.lock() {
            *g = None;
        }
    }
}

pub fn busy() -> CmdError {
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
            BackupError::SignIn => {
                "O acesso ao Google Drive expirou ou foi retirado. Entre de novo."
            }
            BackupError::ApiDisabled => {
                "A API do Google Drive não está ativada no seu projeto do Google Cloud. Ative e tente de novo em alguns minutos."
            }
            BackupError::Offline => "Sem conexão com o Google Drive. Confira a internet.",
            BackupError::Cancelled => "Cancelado.",
            BackupError::Local => "Falha ao ler ou gravar arquivos neste computador.",
        };
        CmdError::new(e.code(), text.into())
    }
}

pub fn vault(st: &AppState) -> Res<&Vault> {
    st.vault
        .get_or_init(Vault::native)
        .as_ref()
        .map_err(|e| CmdError::new(e.code(), e.to_string()))
}

pub(crate) fn key_in_vault(st: &AppState, backup_id: &str) -> Res<Option<BackupKey>> {
    let fail = |e: mailflow_vault::VaultError| CmdError::new(e.code(), e.to_string());
    let r = SecretRef::new(backup_id, SecretKind::BackupKey).map_err(fail)?;
    match vault(st)?.get(&r).map_err(fail)? {
        Some(t) => Ok(Some(BackupKey::parse(&t)?)),
        None => Ok(None),
    }
}

pub fn store_key(st: &AppState, backup_id: &str, key: &BackupKey) -> Res<()> {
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

/// Só para um backup que não chegou a ser criado.
pub fn forget_key(st: &AppState, backup_id: &str) -> Res<()> {
    let fail = |e: mailflow_vault::VaultError| CmdError::new(e.code(), e.to_string());
    let r = SecretRef::new(backup_id, SecretKind::BackupKey).map_err(fail)?;
    vault(st)?.delete(&r).map_err(fail).map(|_| ())
}

pub(crate) fn missing_key() -> CmdError {
    CmdError::new(
        "missing_key",
        "A chave deste backup não está no cofre deste computador. Informe a chave de recuperação."
            .into(),
    )
}

pub fn with_store<T>(
    st: &AppState,
    f: impl FnOnce(&mut mailflow_storage::Store) -> Result<T, mailflow_core::CoreError>,
) -> Res<T> {
    let mut g = st
        .store
        .lock()
        .map_err(|_| CmdError::new("storage", "Banco indisponível.".into()))?;
    f(&mut g).map_err(|e| CmdError::from_core(&e))
}

pub fn target(st: &AppState) -> Res<BackupTarget> {
    with_store(st, |s| s.backup_target())?
        .ok_or_else(|| CmdError::new("not_found", "Nenhum backup configurado.".into()))
}

/// Destino do backup em uso. `quick` = alguém espera na tela.
pub(crate) fn open_target(
    st: &AppState,
    t: &BackupTarget,
    quick: bool,
) -> Res<Box<dyn Destination>> {
    match t.kind {
        TargetKind::Local => Ok(Folder::from_text(&t.path).dest()),
        TargetKind::GoogleDrive => {
            let a = drive::stored(st, &t.id)?.ok_or(BackupError::SignIn)?;
            let s = if quick {
                a.quick()
            } else {
                a.session(st.backup.cancel_flag(), Duration::from_secs(1))
            };
            Ok(Box::new(DriveFolder::new(s, &t.id)?))
        }
    }
}

pub(crate) type Told = fn(BackupError) -> CmdError;

/// Texto do erro conforme o destino.
pub(crate) fn told(kind: TargetKind) -> Told {
    match kind {
        TargetKind::Local => CmdError::from,
        TargetKind::GoogleDrive => drive_err,
    }
}

/// Executa fora da thread da interface.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| CmdError::new("internal", "Operação interrompida.".into()))?
}

#[derive(Debug, Serialize)]
pub struct Status {
    target: Option<BackupTarget>,
    /// Falso com o disco externo desligado, a pasta movida ou o login vencido.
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

#[cfg_attr(target_os = "android", allow(dead_code))]
pub(crate) fn same_disk(a: &Path, b: &Path) -> bool {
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
            match t.kind {
                TargetKind::Local => {
                    let f = Folder::from_text(&t.path);
                    reachable = f.dest().open("backup.json").is_ok();
                    same = f.same_disk(&loc.root);
                }
                // Sem rede aqui: basta haver acesso guardado e aceito.
                TargetKind::GoogleDrive => {
                    reachable = t.last_error.as_deref() != Some("sign_in")
                        && matches!(drive::stored(&st, &t.id), Ok(Some(_)));
                }
            }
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
            // No celular a troca de perfil ainda não foi testada: volta por
            // conta ou por conversa.
            can_restore: cfg!(desktop) && matches!(loc.mode, DataMode::Standard | DataMode::Custom),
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
        let picked = folder::pick(
            &app,
            tr(
                "Guardar o backup nesta pasta",
                "Keep the backup in this folder",
                "Guardar la copia de seguridad en esta carpeta",
            ),
        )?;
        let Some(dir) = picked else {
            return Ok(false);
        };
        if dir.inside(&st.profile.location.root) {
            return Err(CmdError::new(
                "invalid_input",
                "Esta é a pasta dos próprios e-mails. Escolha outra, de preferência em outro disco."
                    .into(),
            ));
        }
        let id = uuid::Uuid::new_v4().hyphenated().to_string();
        let refused = |_| {
            CmdError::new(
                "destination",
                "Não foi possível gravar nesta pasta. Escolha outra.".into(),
            )
        };
        let before = folder_in_use(&st)?;
        let root = dir
            .sub(bk::FOLDER)
            .and_then(|d| d.sub(&id))
            .and_then(|d| d.keep().map(|()| d))
            .map_err(refused)?;
        let prepare = || -> Res<()> {
            store_key(&st, &id, &BackupKey::generate())?;
            bk::create(root.dest().as_ref(), &work_dir(&st), &id, unix_now())?;
            with_store(&st, |s| {
                s.backup_target_set(&id, TargetKind::Local, &root.text())
            })
        };
        if let Err(e) = prepare() {
            // Backup que não chegou a existir: não deixa segredo nem acesso.
            let _ = forget_key(&st, &id);
            let_go(&root.text(), before.as_deref());
            return Err(e);
        }
        if let Some(b) = before {
            let_go(&b, Some(&root.text()));
        }
        start(&app, Kind::Backup)?;
        Ok(true)
    })
    .await
}

/// Devolve ao sistema o acesso a uma pasta que não é mais usada. `used` = a
/// que continua em uso.
pub(crate) fn let_go(unused: &str, used: Option<&str>) {
    // O acesso é da pasta escolhida, que pode ser a mesma nas duas.
    let tree = |s: &str| s.split("/document/").next().map(str::to_string);
    if used.is_none_or(|u| tree(u) != tree(unused)) {
        Folder::from_text(unused).let_go();
    }
}

/// Pasta do backup em uso, se for uma pasta.
pub(crate) fn folder_in_use(st: &AppState) -> Res<Option<String>> {
    let t = with_store(st, |s| s.backup_target())?;
    Ok(t.filter(|t| t.kind == TargetKind::Local).map(|t| t.path))
}

pub fn work_dir(st: &AppState) -> PathBuf {
    st.profile.location.root.join("backups").join("tmp")
}

#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Done {
    pub(crate) kind: Option<Kind>,
    /// Código estável e texto, se falhou.
    pub(crate) error: Option<&'static str>,
    pub(crate) message: Option<String>,
    /// Mensagens no ponto de restauração, conferidas ou restauradas.
    pub(crate) messages: u64,
    /// Novas no backup.
    pub(crate) added: u64,
    /// Sem cópia, danificadas ou não devolvidas.
    pub(crate) problems: u64,
}

/// Emite o andamento no máximo quatro vezes por segundo.
pub(crate) fn reporter(app: &AppHandle, kind: Kind) -> impl FnMut(Progress) + use<> {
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
pub fn start(app: &AppHandle, kind: Kind) -> Res<()> {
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

pub(crate) fn finish(app: &AppHandle, kind: Kind, guard: Guard, result: Res<Done>) {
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
        let dest = open_target(&st, &t, false)?;
        let loc = &st.profile.location;
        bk::run(
            &bk::Job {
                store: &st.store,
                root: &loc.root,
                database: &loc.database_path(),
                work: &work_dir(&st),
                target_id: &t.id,
                app_version: env!("CARGO_PKG_VERSION"),
                now: unix_now(),
            },
            dest.as_ref(),
            &key,
            &st.backup.0.cancel,
            &mut reporter(app, Kind::Backup),
        )
        .map_err(told(t.kind))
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
    let dest = open_target(&st, &t, false)?;
    let told = told(t.kind);
    dest.open("backup.json")
        .map_err(|e| told(bk::dest_err(e)))?;
    let last = bk::snapshots(dest.as_ref())
        .map_err(told)?
        .into_iter()
        .next()
        .ok_or(BackupError::NotFound)?;
    let rep = bk::verify(
        dest.as_ref(),
        &key,
        &t.id,
        &last.name,
        &st.backup.0.cancel,
        &mut reporter(app, Kind::Verify),
    )
    .map_err(told)?;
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

/// Para de usar o destino. As cópias e a chave no cofre ficam; o acesso ao
/// Google Drive sai deste computador.
#[tauri::command]
pub async fn backup_forget(state: State<'_, AppState>) -> Res<()> {
    if state.backup.running().is_some() {
        return Err(busy());
    }
    let t = target(&state)?;
    if t.kind == TargetKind::GoogleDrive {
        drive::forget(&state, &t.id)?;
    }
    with_store(&state, |s| s.backup_target_forget(&t.id))?;
    if t.kind == TargetKind::Local {
        let_go(&t.path, None);
    }
    Ok(())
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
fn key_not_saved() -> CmdError {
    CmdError::new(
        "local_io",
        "Não foi possível gravar nesse lugar. Escolha outra pasta.".into(),
    )
}

fn key_beside() -> CmdError {
    CmdError::new(
        "invalid_input",
        "Não guarde a chave junto do backup: quem achar a pasta abriria tudo. Escolha outro lugar."
            .into(),
    )
}

#[cfg(target_os = "android")]
fn write_key(app: &AppHandle, to: FilePath, t: &BackupTarget, text: &str) -> Res<()> {
    if t.kind == TargetKind::Local
        && let FilePath::Url(url) = &to
        && crate::documents::beside(url.as_str(), &t.path)
    {
        // O diálogo do Android já criou o arquivo, vazio.
        use crate::documents::Documents;
        let _ = crate::android::Saf.delete(url.as_str());
        return Err(key_beside());
    }
    crate::android::write_out(app, to, text.as_bytes()).map_err(|_| key_not_saved())
}

#[cfg(not(target_os = "android"))]
fn write_key(_: &AppHandle, to: FilePath, t: &BackupTarget, text: &str) -> Res<()> {
    let path = to.into_path().map_err(|_| key_not_saved())?;
    let folder = Path::new(&t.path).parent().unwrap_or(Path::new(&t.path));
    if t.kind == TargetKind::Local && path.starts_with(folder) {
        return Err(key_beside());
    }
    mailflow_storage::eml::write_durable(&path, text.as_bytes()).map_err(|_| key_not_saved())
}

#[tauri::command]
pub async fn backup_key_save(app: AppHandle) -> Res<bool> {
    blocking(move || {
        let st = app.state::<AppState>();
        let t = target(&st)?;
        let key = key_in_vault(&st, &t.id)?.ok_or_else(missing_key)?;
        let picked = app
            .dialog()
            .file()
            .set_title(tr(
                "Salvar a chave de recuperação",
                "Save the recovery key",
                "Guardar la clave de recuperación",
            ))
            .set_file_name(tr(
                "Chave do backup MailFlow.txt",
                "MailFlow backup key.txt",
                "Clave de la copia MailFlow.txt",
            ))
            .blocking_save_file();
        let text = format!(
            "# {}\r\n# {}\r\n# Backup: {}\r\n{}\r\n",
            tr(
                "Chave de recuperação do backup do MailFlow",
                "Recovery key for the MailFlow backup",
                "Clave de recuperación de la copia de seguridad de MailFlow",
            ),
            tr(
                "Sem ela o backup não abre. Com ela, qualquer pessoa abre.",
                "Without it the backup does not open. With it, anyone can open it.",
                "Sin ella la copia no se abre. Con ella, cualquiera puede abrirla.",
            ),
            t.id,
            key.secret_text()
        );
        let Some(to) = picked else { return Ok(false) };
        write_key(&app, to, &t, &text)?;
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
        let dest = open_target(&st, &t, true)?;
        let told = told(t.kind);
        let last = bk::snapshots(dest.as_ref())
            .map_err(told)?
            .into_iter()
            .next()
            .ok_or_else(|| {
                CmdError::new(
                    "not_found",
                    "Espere o primeiro backup terminar para confirmar a chave.".into(),
                )
            })?;
        bk::preview(dest.as_ref(), &typed, &t.id, &last.name).map_err(told)?;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// O backup em uso.
    Current,
    /// Uma pasta escolhida agora.
    Folder,
    /// Uma conta do Google Drive, com login agora.
    Drive,
}

/// Backups encontrados na origem pedida. `None` = diálogo fechado.
fn look_for(app: &AppHandle, st: &AppState, from: Origin) -> Res<Option<Vec<(Place, String)>>> {
    let current = match from {
        Origin::Current => Some(target(st)?),
        _ => None,
    };
    if let Some(t) = &current
        && t.kind == TargetKind::GoogleDrive
    {
        let a = drive::stored(st, &t.id)?.ok_or(BackupError::SignIn)?;
        return Ok(Some(vec![(Place::Drive(a), t.id.clone())]));
    }
    if from == Origin::Drive {
        let Some(a) = drive::access_for_restore(app)? else {
            return Ok(None);
        };
        let found = mailflow_drive::find_backups(&|| a.quick()).map_err(drive_err)?;
        return Ok(Some(
            found
                .into_iter()
                .map(|m| (Place::Drive(a.clone()), m.backup_id))
                .collect(),
        ));
    }
    let folder = if from == Origin::Folder {
        let picked = folder::pick(
            app,
            tr(
                "Pasta onde está o backup do MailFlow",
                "Folder with the MailFlow backup",
                "Carpeta con la copia de MailFlow",
            ),
        )?;
        match picked {
            Some(p) => p,
            None => return Ok(None),
        }
    } else {
        Folder::from_text(&current.map(|t| t.path).unwrap_or_default())
    };
    if !folder.exists() {
        return Err(BackupError::Destination.into());
    }
    Ok(Some(
        folder
            .backups()?
            .into_iter()
            .map(|(p, m)| (Place::Folder(p), m.backup_id))
            .collect(),
    ))
}

/// Abre um backup para restaurar, com o texto de erro do lugar dele.
pub(crate) fn open_place(
    place: &Place,
    id: &str,
    long: Option<Arc<AtomicBool>>,
) -> Res<(Box<dyn Destination>, Told)> {
    Ok(match place {
        Place::Folder(p) => (p.dest(), CmdError::from),
        Place::Drive(a) => {
            let s = match long {
                Some(cancel) => a.session(cancel, Duration::from_secs(1)),
                None => a.quick(),
            };
            (Box::new(DriveFolder::new(s, id)?), drive_err)
        }
    })
}

/// Pontos de restauração de onde o usuário pediu. `None` = diálogo fechado.
#[tauri::command]
pub async fn backup_restore_points(app: AppHandle, from: Origin) -> Res<Option<Vec<Point>>> {
    blocking(move || {
        let st = app.state::<AppState>();
        let Some(found) = look_for(&app, &st, from)? else {
            return Ok(None);
        };
        let mut points = Vec::new();
        for (i, (place, id)) in found.iter().enumerate() {
            let has_key = matches!(key_in_vault(&st, id), Ok(Some(_)));
            let (dest, told) = open_place(place, id, None)?;
            points.extend(
                bk::snapshots(dest.as_ref())
                    .map_err(told)?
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
                backups: found,
                typed: None,
            });
        }
        Ok(Some(points))
    })
    .await
}

/// Guarda na memória, só para esta restauração, a chave digitada.
pub(crate) fn keep_typed_key(st: &AppState, key: Option<String>) -> Res<()> {
    let Some(k) = key else { return Ok(()) };
    BackupKey::parse(&k)?;
    if let Ok(mut g) = st.backup.0.source.lock()
        && let Some(s) = g.as_mut()
    {
        s.typed = Some(k);
    }
    Ok(())
}

/// Lugar, identificação e chave do backup escolhido para restaurar.
pub(crate) fn source(st: &AppState, index: usize) -> Res<(Place, String, BackupKey)> {
    let (place, id, typed) = {
        let g = st.backup.0.source.lock().map_err(|_| busy())?;
        let s = g.as_ref().ok_or(BackupError::NotFound)?;
        let (place, id) = s.backups.get(index).ok_or(BackupError::NotFound)?.clone();
        (place, id, s.typed.clone())
    };
    let key = match typed {
        Some(t) => BackupKey::parse(&t)?,
        None => key_in_vault(st, &id)?.ok_or_else(missing_key)?,
    };
    Ok((place, id, key))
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
        keep_typed_key(&st, key)?;
        let (place, id, key) = source(&st, backup)?;
        let (dest, told) = open_place(&place, &id, None)?;
        let target = restore_target(&st)?;
        Ok(RestorePreview {
            preview: bk::preview(dest.as_ref(), &key, &id, &snapshot).map_err(told)?,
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
            let (place, id, key) = source(&st, backup)?;
            let (dest, told) = open_place(&place, &id, Some(st.backup.cancel_flag()))?;
            let target = restore_target(&st)?;
            let rep = bk::restore(
                dest.as_ref(),
                &key,
                &id,
                &snapshot,
                &target,
                &st.backup.0.cancel,
                &mut reporter(&app, Kind::Restore),
            )
            .map_err(told)?;
            // Primeira abertura com varredura completa dos arquivos.
            let _ = std::fs::write(target.join(crate::RUNNING_MARKER), b"");
            // O perfil restaurado continua este backup: precisa da chave.
            store_key(&st, &id, &key)?;
            if let Place::Drive(a) = &place {
                drive::store(&st, &id, a)?;
            }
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
            kind: TargetKind::Local,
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
