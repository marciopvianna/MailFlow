//! Google Drive como destino do backup (ADR 0021).
//!
//! O login acontece no navegador do usuário. Credencial e token ficam no
//! cofre do SO, sob o identificador do backup, e nunca atravessam o IPC.

use mailflow_core::lang::tr;
#[cfg(not(target_os = "android"))]
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use mailflow_backup::{self as bk, BackupError};
use mailflow_drive::{Client, DriveFolder, Login, LoginError, Session, TIME_LIMIT, Urls};
use mailflow_storage::backup::TargetKind;
use mailflow_vault::{SecretKind, SecretRef, VaultError};
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::DialogExt;

use crate::AppState;
use crate::backup_cmds::{self as cmds, Kind, blocking, target, vault, with_store};
use crate::commands::{CmdError, unix_now};

type Res<T> = Result<T, CmdError>;

/// Acesso a uma conta, ainda sem dizer a qual backup.
#[derive(Clone)]
pub struct Access {
    client: Client,
    refresh: String,
}

impl Access {
    pub fn session(&self, cancel: Arc<AtomicBool>, wait: Duration) -> Session {
        Session::new(
            Urls::default(),
            self.client.clone(),
            self.refresh.clone(),
            cancel,
        )
        .with_wait(wait)
    }

    /// Para quem espera na tela: desiste em segundos, não em um minuto.
    pub fn quick(&self) -> Session {
        self.session(Arc::default(), Duration::from_millis(200))
    }
}

fn vault_err(e: VaultError) -> CmdError {
    CmdError::new(e.code(), e.to_string())
}

fn secret(st: &AppState, id: &str, kind: SecretKind) -> Res<Option<String>> {
    let r = SecretRef::new(id, kind).map_err(vault_err)?;
    vault(st)?.get(&r).map_err(vault_err)
}

fn stored_client(st: &AppState, id: &str) -> Res<Option<Client>> {
    Ok(secret(st, id, SecretKind::OAuthClient)?.and_then(|t| Client::from_secret(&t)))
}

pub fn stored(st: &AppState, id: &str) -> Res<Option<Access>> {
    let (client, refresh) = (
        stored_client(st, id)?,
        secret(st, id, SecretKind::OAuthRefresh)?,
    );
    Ok(client
        .zip(refresh)
        .map(|(client, refresh)| Access { client, refresh }))
}

pub fn store(st: &AppState, id: &str, a: &Access) -> Res<()> {
    for (kind, text) in [
        (SecretKind::OAuthClient, a.client.to_secret()),
        (SecretKind::OAuthRefresh, a.refresh.clone()),
    ] {
        let r = SecretRef::new(id, kind).map_err(vault_err)?;
        vault(st)?.set(&r, &text).map_err(vault_err)?;
    }
    Ok(())
}

pub fn forget(st: &AppState, id: &str) -> Res<()> {
    for kind in [SecretKind::OAuthClient, SecretKind::OAuthRefresh] {
        let r = SecretRef::new(id, kind).map_err(vault_err)?;
        vault(st)?.delete(&r).map_err(vault_err)?;
    }
    Ok(())
}

/// Credencial "App para computador" baixada do Google. `None` = diálogo fechado.
fn pick_client(app: &AppHandle) -> Res<Option<Client>> {
    let picked = app
        .dialog()
        .file()
        .set_title(tr(
            "Arquivo da credencial do Google",
            "Google credential file",
            "Archivo de la credencial de Google",
        ))
        // O Android filtra por tipo, e muitos provedores não conhecem o do JSON.
        .add_filter(
            tr(
                "Credencial (JSON)",
                "Credential (JSON)",
                "Credencial (JSON)",
            ),
            if cfg!(target_os = "android") {
                &[]
            } else {
                &["json"]
            },
        )
        .blocking_pick_file();
    const MAX: u64 = 64 * 1024;
    let Some(file) = picked else { return Ok(None) };
    #[cfg(target_os = "android")]
    let text = crate::android::read_text(app, file, MAX).ok();
    #[cfg(not(target_os = "android"))]
    let text = {
        let Ok(path) = file.into_path() else {
            return Ok(None);
        };
        let mut text = String::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(MAX).read_to_string(&mut text))
            .ok()
            .map(|_| text)
    };
    text.and_then(|t| Client::from_google_file(&t))
        .map(Some)
        .ok_or_else(|| {
            CmdError::new(
                "invalid_input",
                "Este arquivo não é uma credencial do tipo App para computador. Baixe o JSON na página Clientes do Google Cloud."
                    .into(),
            )
        })
}

fn login_err(e: LoginError) -> CmdError {
    let (code, text) = match e {
        LoginError::Cancelled => ("cancelled", "Login cancelado."),
        LoginError::Timeout => (
            "timeout",
            "O login não foi concluído em cinco minutos. Tente de novo.",
        ),
        LoginError::Denied => (
            "sign_in",
            "O Google não deu a permissão. No login, marque o acesso aos arquivos do MailFlow no Drive.",
        ),
        LoginError::Offline => (
            "offline",
            "Sem conexão com o Google. Confira a internet e tente de novo.",
        ),
        LoginError::Rejected => (
            "sign_in",
            "O Google recusou a credencial. Confira se ela ainda existe no Google Cloud.",
        ),
        LoginError::Local => (
            "local_io",
            "Não foi possível esperar a resposta do navegador neste computador.",
        ),
    };
    CmdError::new(code, text.into())
}

/// Páginas do Google Cloud para criar a credencial. Endereços fixos: a
/// interface só diz qual das duas.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelpPage {
    Credential,
    Api,
}

#[tauri::command]
pub async fn backup_drive_help(page: HelpPage) -> Res<()> {
    let url = match page {
        HelpPage::Credential => "https://console.cloud.google.com/auth/overview/personal",
        HelpPage::Api => "https://console.cloud.google.com/apis/library/drive.googleapis.com",
    };
    if open_browser(url) {
        Ok(())
    } else {
        Err(no_browser())
    }
}

pub fn no_browser() -> CmdError {
    CmdError::new("browser", "Não foi possível abrir o navegador.".into())
}

/// Abre o navegador padrão. Só recebe endereços montados pelo MailFlow.
pub fn open_browser(url: &str) -> bool {
    let ours = [
        "https://accounts.google.com/",
        "https://console.cloud.google.com/",
        "https://myaccount.google.com/",
        mailflow_mail::update::RELEASES_PAGE,
    ];
    ours.iter().any(|o| url.starts_with(o)) && browse(url)
}

/// Abre um link de e-mail, depois que a pessoa confirmou o endereço.
pub fn open_mail_link(url: &str) -> bool {
    mailflow_mail::designed::web_link(url) && browse(url)
}

fn browse(url: &str) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (verb, target) = (wide("open"), wide(url));
        // SAFETY: textos UTF-16 terminados em zero, vivos durante a chamada.
        let r = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        r as usize > 32
    }
    #[cfg(target_os = "android")]
    {
        crate::android::browse(url)
    }
    #[cfg(not(any(windows, target_os = "android")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .is_ok()
    }
}

/// Login no navegador. Aparece como operação em andamento, com "Cancelar".
fn sign_in(app: &AppHandle, client: Client) -> Res<Access> {
    let st = app.state::<AppState>();
    let _guard = st.backup.begin(Kind::Login)?;
    let (login, url) = Login::begin(Urls::default(), client.clone()).map_err(login_err)?;
    if !open_browser(&url) {
        return Err(no_browser());
    }
    let _ = app.emit("backup_progress", st.backup.running());
    let tokens = login
        .finish(&st.backup.cancel_flag(), TIME_LIMIT)
        .map_err(login_err)?;
    Ok(Access {
        client,
        refresh: tokens.refresh,
    })
}

/// Escolhe a credencial, faz o login e prepara a pasta no Drive. `false` =
/// diálogo fechado. O primeiro backup começa em seguida.
#[tauri::command]
pub async fn backup_drive_setup(app: AppHandle) -> Res<bool> {
    blocking(move || {
        let st = app.state::<AppState>();
        if st.backup.running().is_some() {
            return Err(cmds::busy());
        }
        let Some(client) = pick_client(&app)? else {
            return Ok(false);
        };
        let access = sign_in(&app, client)?;
        let s = access.quick();
        let (email, _) = s.about().map_err(|e| drive_err(bk::dest_err(e)))?;
        let id = uuid::Uuid::new_v4().hyphenated().to_string();
        let before = cmds::folder_in_use(&st)?;
        let prepare = || -> Res<()> {
            cmds::store_key(&st, &id, &bk::BackupKey::generate())?;
            store(&st, &id, &access)?;
            let dest = DriveFolder::new(s, &id)?;
            bk::create(&dest, &cmds::work_dir(&st), &id, unix_now()).map_err(drive_err)?;
            with_store(&st, |s| {
                s.backup_target_set(&id, TargetKind::GoogleDrive, &email)
            })
        };
        if let Err(e) = prepare() {
            // Backup que não chegou a existir: não deixa segredo órfão.
            let _ = forget(&st, &id);
            let _ = cmds::forget_key(&st, &id);
            return Err(e);
        }
        if let Some(b) = before {
            cmds::let_go(&b, None);
        }
        cmds::start(&app, Kind::Backup)?;
        Ok(true)
    })
    .await
}

/// Novo login para o backup em uso, quando o Google encerra o acesso.
#[tauri::command]
pub async fn backup_drive_reconnect(app: AppHandle) -> Res<bool> {
    blocking(move || {
        let st = app.state::<AppState>();
        let t = target(&st)?;
        if t.kind != TargetKind::GoogleDrive {
            return Err(BackupError::NotFound.into());
        }
        let client = match stored_client(&st, &t.id)? {
            Some(c) => c,
            None => match pick_client(&app)? {
                Some(c) => c,
                None => return Ok(false),
            },
        };
        let access = sign_in(&app, client)?;
        let dest = DriveFolder::new(access.quick(), &t.id)?;
        match bk::read_marker(&dest) {
            Ok(m) if m.backup_id == t.id => {}
            Ok(_) | Err(BackupError::NotFound) => {
                return Err(CmdError::new(
                    "not_found",
                    "Este backup não está nesta conta do Google. Entre com a conta usada antes, ou pare de usar este backup e comece outro."
                        .into(),
                ));
            }
            Err(e) => return Err(drive_err(e)),
        }
        store(&st, &t.id, &access)?;
        cmds::start(&app, Kind::Backup)?;
        Ok(true)
    })
    .await
}

/// Credencial e login para restaurar em outro computador.
pub fn access_for_restore(app: &AppHandle) -> Res<Option<Access>> {
    match pick_client(app)? {
        Some(c) => sign_in(app, c).map(Some),
        None => Ok(None),
    }
}

/// Erros do Drive com texto próprio: aqui não há disco para conectar.
pub fn drive_err(e: BackupError) -> CmdError {
    let text = match &e {
        BackupError::Destination => {
            "O backup não foi encontrado nesta conta do Google Drive, ou o Google recusou o acesso."
        }
        BackupError::NoSpace => "Não há espaço suficiente na conta do Google ou neste computador.",
        BackupError::NotFound => {
            "Não encontrei um backup do MailFlow nesta conta. A credencial precisa ser do mesmo projeto do Google usado no backup."
        }
        _ => return e.into(),
    };
    CmdError::new(e.code(), text.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_opens_only_the_google_login() {
        for bad in [
            "http://accounts.google.com/",
            "https://accounts.google.com.exemplo.org/",
            "file:///C:/x.exe",
            "calc.exe",
        ] {
            assert!(!open_browser(bad), "{bad}");
        }
    }
}
