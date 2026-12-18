//! Camada Tauri: estado da aplicação e registro dos commands.

mod commands;

use std::fs::{File, OpenOptions};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use mailflow_storage::Store;

pub struct AppState {
    pub store: Mutex<Store>,
    pub data_dir: PathBuf,
    /// Arquivo de marcas do benchmark (apenas com MAILFLOW_BENCH=1).
    pub bench: Option<Mutex<File>>,
    pub started: Instant,
}

/// Diretório de dados da Fase 0 (sintéticos). Pode ser trocado por
/// MAILFLOW_DATA_DIR, usado pelos scripts de benchmark.
fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("MAILFLOW_DATA_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("MailFlow-dev");
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(xdg).join("mailflow-dev");
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".local").join("share").join("mailflow-dev")
}

pub fn run() {
    let started = Instant::now();
    let dir = data_dir();
    std::fs::create_dir_all(&dir).expect("não foi possível criar o diretório de dados");
    let store = Store::open(&dir.join("mailflow-synthetic.sqlite3"))
        .expect("não foi possível abrir o banco local");
    let bench = if std::env::var_os("MAILFLOW_BENCH").is_some() {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("bench-marks.log"))
            .ok()
            .map(Mutex::new)
    } else {
        None
    };

    tauri::Builder::default()
        .manage(AppState {
            store: Mutex::new(store),
            data_dir: dir,
            bench,
            started,
        })
        .invoke_handler(tauri::generate_handler![
            commands::dataset_ensure,
            commands::accounts_list,
            commands::conversations_list,
            commands::conversation_get,
            commands::messages_page,
            commands::folders_list,
            commands::folder_create,
            commands::folder_rename,
            commands::search,
            commands::invites_range,
            commands::invite_respond,
            commands::settings_get,
            commands::settings_update,
            commands::bench_enabled,
            commands::bench_mark,
        ])
        .run(tauri::generate_context!())
        .expect("erro ao executar o MailFlow");
}
