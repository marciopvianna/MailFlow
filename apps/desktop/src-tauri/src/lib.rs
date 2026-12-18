//! Camada Tauri: estado da aplicação, início do perfil e registro dos commands.

mod commands;

use std::fs::{File, OpenOptions};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use mailflow_storage::Store;
use mailflow_storage::eml::{RecoveryMode, RecoveryReport};
use mailflow_storage::profile::{self, Inputs, Profile};
use mailflow_vault::{Vault, VaultError};
use tauri::{Emitter, Manager, RunEvent};

/// Marca de execução: se existir ao abrir, o último encerramento não foi limpo
/// e a recuperação faz a varredura completa dos `.eml`.
const RUNNING_MARKER: &str = ".running";

pub struct AppState {
    pub store: Arc<Mutex<Store>>,
    pub profile: Profile,
    pub recovery: Arc<Mutex<Option<RecoveryReport>>>,
    pub vault: OnceLock<Result<Vault, VaultError>>,
    /// Arquivo de marcas do benchmark (apenas com MAILFLOW_BENCH=1).
    pub bench: Option<Mutex<File>>,
    pub started: Instant,
}

/// Erro fatal antes da janela existir: avisa o usuário e encerra.
fn fatal(msg: &str) -> ! {
    eprintln!("MailFlow: {msg}");
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        let w =
            |s: &str| -> Vec<u16> { std::ffi::OsStr::new(s).encode_wide().chain([0]).collect() };
        let (text, title) = (w(msg), w("MailFlow"));
        // SAFETY: buffers UTF-16 terminados em zero, válidos durante a chamada; sem janela-mãe.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    std::process::exit(1);
}

pub fn run() {
    let started = Instant::now();
    let location = profile::resolve(&Inputs::system())
        .unwrap_or_else(|e| fatal(&format!("não foi possível decidir a pasta de dados ({e}).")));
    let profile = Profile::open(location).unwrap_or_else(|e| fatal(&format!("{e}.")));
    let root = profile.location.root.clone();

    let marker = root.join(RUNNING_MARKER);
    let mode = if marker.exists() {
        RecoveryMode::Full
    } else {
        RecoveryMode::Quick
    };
    if let Err(e) = File::create(&marker) {
        eprintln!("MailFlow: marca de execução não criada ({})", e.kind());
    }

    let store = Store::open(&profile.location.database_path())
        .unwrap_or_else(|e| fatal(&format!("não foi possível abrir o banco local ({e}).")));
    let bench = if std::env::var_os("MAILFLOW_BENCH").is_some() {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join("bench-marks.log"))
            .ok()
            .map(Mutex::new)
    } else {
        None
    };

    let state = AppState {
        store: Arc::new(Mutex::new(store)),
        profile,
        recovery: Arc::new(Mutex::new(None)),
        vault: OnceLock::new(),
        bench,
        started,
    };

    let app = tauri::Builder::default()
        .manage(state)
        .setup(move |app| {
            // Recuperação fora da thread da janela; o resultado vira evento.
            let st = app.state::<AppState>();
            let (store, slot, root) = (
                Arc::clone(&st.store),
                Arc::clone(&st.recovery),
                st.profile.location.root.clone(),
            );
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let result = store
                    .lock()
                    .map_err(|_| ())
                    .and_then(|mut s| s.eml_recover(&root, mode).map_err(|_| ()));
                match result {
                    Ok(report) => {
                        if let Ok(mut g) = slot.lock() {
                            *g = Some(report.clone());
                        }
                        let _ = handle.emit("storage_recovered", report);
                    }
                    Err(()) => {
                        let _ = handle.emit("storage_warning", "recovery_failed");
                    }
                }
            });
            Ok(())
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
            commands::app_info,
            commands::storage_status,
            commands::storage_set_location,
            commands::storage_reset_location,
            commands::vault_status,
            commands::bench_enabled,
            commands::bench_mark,
        ])
        .build(tauri::generate_context!())
        .unwrap_or_else(|e| fatal(&format!("erro ao iniciar a interface ({e}).")));

    app.run(move |_, event| {
        if let RunEvent::Exit = event {
            // Encerramento limpo: o próximo início faz só a recuperação rápida.
            let _ = std::fs::remove_file(&marker);
        }
    });
}
