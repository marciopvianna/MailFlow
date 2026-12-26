//! Aviso de versão nova (ADR 0028). Só consulta quando o usuário pede ou
//! deixou ligado; nunca baixa nem instala.

use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

use crate::AppState;
use crate::commands::CmdError;

const FIRST: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(24 * 3600);

async fn look() -> Result<Option<String>, CmdError> {
    tauri::async_runtime::spawn_blocking(|| mailflow_mail::update::check(env!("CARGO_PKG_VERSION")))
        .await
        .unwrap_or(Err(mailflow_mail::update::Unavailable))
        .map_err(|_| {
            CmdError::new(
                "offline",
                "Não consegui consultar as versões no GitHub. Confira a internet e tente de novo."
                    .into(),
            )
        })
}

/// Número da versão nova, ou nada se esta é a última.
#[tauri::command]
pub async fn update_check() -> Result<Option<String>, CmdError> {
    look().await
}

/// Abre a página de versões no navegador.
#[tauri::command]
pub async fn update_page() -> Result<(), CmdError> {
    if crate::drive_cmds::open_browser(mailflow_mail::update::RELEASES_PAGE) {
        return Ok(());
    }
    Err(CmdError::new(
        "no_browser",
        "Não consegui abrir o navegador.".into(),
    ))
}

pub fn start_background(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST).await;
        loop {
            let on = app
                .state::<AppState>()
                .store
                .lock()
                .ok()
                .and_then(|s| s.settings_get().ok())
                .is_some_and(|s| s.check_updates);
            // Sem internet: tenta de novo no dia seguinte, em silêncio.
            if on && let Ok(Some(version)) = look().await {
                let _ = app.emit("update_available", version);
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}
