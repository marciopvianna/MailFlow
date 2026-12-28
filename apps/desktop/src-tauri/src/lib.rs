//! Camada Tauri: estado da aplicação, início do perfil e registro dos commands.

#[cfg(target_os = "android")]
mod android;
mod background;
mod backup_cmds;
mod commands;
mod compose_cmds;
#[cfg(any(test, target_os = "android"))]
mod documents;
mod drive_cmds;
mod export_cmds;
mod folder;
mod import_cmds;
mod mail_cmds;
mod retention_cmds;
mod selftest;
mod sync_cmds;
mod update_cmds;
mod viewer;

use std::fs::{File, OpenOptions};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use mailflow_engine::Engine;
use mailflow_storage::Store;
use mailflow_storage::eml::{RecoveryMode, RecoveryReport};
use mailflow_storage::profile::Profile;
use tauri::{Emitter, Manager, RunEvent};

/// Marca de execução: se existir ao abrir, o último encerramento não foi limpo
/// e a recuperação faz a varredura completa dos `.eml`.
pub(crate) const RUNNING_MARKER: &str = ".running";

/// Sem rede no WebView: todo tráfego vai para um proxy inexistente, sem
/// exceção para loopback. A UI só usa protocolos interceptados (ipc, asset,
/// mfview), que não passam pela rede. Bloqueia inclusive pré-conexões
/// especulativas que a CSP não impede (ADR 0009).
#[cfg(desktop)]
const NO_NETWORK_ARGS: &str = "--proxy-server=http://0.0.0.0:1 --proxy-bypass-list=<-loopback>";

/// Release: rede bloqueada. Debug: liberada, porque `tauri dev` carrega a UI
/// do Vite em localhost. O autoteste decide por conta própria.
#[cfg(desktop)]
fn webview_network_blocked(selftest: Option<&selftest::SelfTest>) -> bool {
    match selftest {
        Some(t) => t.mode.network_blocked(),
        None => !cfg!(debug_assertions),
    }
}

/// Pasta de dados e argumentos do WebView2, iguais para todas as janelas:
/// janelas que dividem a pasta com argumentos diferentes falham ao abrir
/// (0x8007139F). Dados dentro do perfil: o modo portátil não grava em
/// %LOCALAPPDATA% e perfis diferentes não disputam a mesma pasta.
#[cfg(desktop)]
pub fn webview_env(app: &tauri::AppHandle) -> (std::path::PathBuf, String) {
    let st = app.state::<AppState>();
    let mut args = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .and_then(|w| w.additional_browser_args.clone())
        .unwrap_or_default();
    if webview_network_blocked(st.selftest.as_deref()) {
        args = format!("{args} {NO_NETWORK_ARGS}");
    }
    let dir = st.profile.location.root.join("cache").join("webview");
    (dir, args.trim().to_string())
}

pub struct AppState {
    pub store: Arc<Mutex<Store>>,
    pub profile: Profile,
    pub recovery: Arc<Mutex<Option<RecoveryReport>>>,
    pub vault: mail_cmds::VaultCell,
    /// Sincronização e fila de envio das contas reais.
    pub engine: Engine,
    pub mail_busy: mail_cmds::Busy,
    /// Arquivo de marcas do benchmark (apenas com MAILFLOW_BENCH=1).
    pub bench: Option<Mutex<File>>,
    pub started: Instant,
    /// Autoteste de isolamento (só com MAILFLOW_SELFTEST).
    pub selftest: Option<Arc<selftest::SelfTest>>,
    /// Documento da pré-visualização da assinatura (só memória; servido pelo mfview).
    pub signature_preview: Mutex<String>,
    /// Anexos escolhidos no diálogo, por identificador (caminhos ficam aqui).
    pub picked: compose_cmds::Picked,
    pub backup: backup_cmds::BackupState,
    pub import: import_cmds::ImportState,
    pub export: export_cmds::ExportState,
    pub sync: sync_cmds::SyncRun,
}

/// Diálogo de escolher pasta do computador. No Android as pastas não têm caminho
/// (ver `folder`): é como cancelar, e a interface não oferece o que usa só isto.
pub(crate) fn pick_folder(app: &tauri::AppHandle, title: &str) -> Option<std::path::PathBuf> {
    #[cfg(desktop)]
    {
        use tauri_plugin_dialog::DialogExt;
        let picked = app.dialog().file().set_title(title).blocking_pick_folder();
        picked.and_then(|p| p.into_path().ok())
    }
    #[cfg(mobile)]
    {
        let _ = (app, title);
        None
    }
}

/// Grava o resultado do autoteste em `logs/` e encerra o processo.
pub fn finish_selftest(app: &tauri::AppHandle, frame_loaded: bool, timed_out: bool) {
    let st = app.state::<AppState>();
    let Some(test) = &st.selftest else { return };
    let result = test.result(frame_loaded);
    let json = serde_json::to_string_pretty(&result).unwrap_or_default();
    println!("{json}");
    let name = format!("selftest-{}.json", result.mode.name());
    let _ = std::fs::write(st.profile.location.root.join("logs").join(name), json);
    let code = if timed_out {
        3
    } else if result.passed {
        0
    } else {
        2
    };
    app.exit(code);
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

/// Estado do app, igual com a janela aberta ou na sincronização em segundo plano.
fn app_state(profile: Profile, store: Store, started: Instant) -> AppState {
    // Também no serviço do Android, que abre o perfil sem a interface.
    if let Ok(s) = store.settings_get() {
        mailflow_core::lang::set_lang(s.lang);
    }
    let root = profile.location.root.clone();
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

    let store = Arc::new(Mutex::new(store));
    let vault: mail_cmds::VaultCell = Arc::new(OnceLock::new());
    let engine = Engine::new(
        Arc::clone(&store),
        root.clone(),
        Arc::new(mail_cmds::VaultSecrets(Arc::clone(&vault))),
    );
    AppState {
        store,
        profile,
        recovery: Arc::new(Mutex::new(None)),
        vault,
        engine,
        mail_busy: mail_cmds::Busy::default(),
        bench,
        started,
        selftest: selftest::SelfTest::from_env().map(Arc::new),
        signature_preview: Mutex::new(String::new()),
        picked: compose_cmds::Picked::default(),
        backup: backup_cmds::BackupState::default(),
        import: import_cmds::ImportState::default(),
        export: export_cmds::ExportState::default(),
        sync: sync_cmds::SyncRun::default(),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let started = Instant::now();
    #[cfg(target_os = "android")]
    let location = android::location().unwrap_or_else(|| fatal("sistema Android indisponível."));
    #[cfg(not(target_os = "android"))]
    let location = mailflow_storage::profile::resolve(&mailflow_storage::profile::Inputs::system())
        .unwrap_or_else(|e| fatal(&format!("não foi possível decidir a pasta de dados ({e}).")));
    let profile = background::open_profile(location).unwrap_or_else(|e| fatal(&format!("{e}.")));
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
    #[cfg(target_os = "android")]
    {
        android::drop_unused_copies(&store, &root.join("cache"));
        import_cmds::drop_copies(&root);
    }
    let state = app_state(profile, store, started);

    let app = tauri::Builder::default()
        // Diálogo de arquivos só pelo backend (attachments_pick): a capability
        // não concede comandos do plugin à UI.
        .plugin(tauri_plugin_dialog::init());
    // Só para ler e gravar os arquivos que o diálogo do Android devolve.
    #[cfg(target_os = "android")]
    let app = app.plugin(tauri_plugin_fs::init());
    let app = app
        .manage(state)
        .register_asynchronous_uri_scheme_protocol(viewer::SCHEME, |ctx, req, responder| {
            // Leitura do .eml e sanitização fora da thread da janela.
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                let st = app.state::<AppState>();
                responder.respond(viewer::handle(&app, &st, &req));
            });
        })
        .setup(move |app| {
            // A janela é criada aqui (create: false na configuração) para
            // acrescentar o bloqueio de rede aos argumentos do WebView.
            let config = app
                .config()
                .app
                .windows
                .iter()
                .find(|w| w.label == "main")
                .cloned()
                .ok_or("janela principal ausente na configuração")?;
            let window = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?;
            // No Android a rede do WebView é bloqueada na MainActivity.
            #[cfg(desktop)]
            let window = {
                let (dir, args) = webview_env(app.handle());
                window.data_directory(dir).additional_browser_args(&args)
            };
            window.build()?;

            if app.state::<AppState>().selftest.is_some() {
                // Vigia: se a página principal não reportar, o teste falha por tempo.
                let h = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(25));
                    finish_selftest(&h, false, true);
                });
            }
            #[cfg(target_os = "android")]
            background::app_ready(app.handle());
            if app.state::<AppState>().selftest.is_none() {
                mail_cmds::start_background(app.handle());
                backup_cmds::start_background(app.handle());
                export_cmds::start_background(app.handle());
                retention_cmds::start_background(app.handle());
                sync_cmds::start_background(app.handle());
                update_cmds::start_background(app.handle());
            }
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
            commands::conversation_update,
            commands::contacts_list,
            commands::contacts_suggest,
            commands::contact_conversations,
            commands::server_folders,
            commands::conversation_folders,
            commands::conversation_people,
            commands::sender_signature_view,
            commands::messages_page,
            commands::message_full_text,
            commands::message_original_meta,
            commands::message_link,
            commands::open_original_window,
            commands::original_view_url,
            commands::image_sender_set,
            commands::signature_preview,
            compose_cmds::attachments_pick,
            compose_cmds::attachment_discard,
            compose_cmds::compose_prepare,
            compose_cmds::compose_send,
            compose_cmds::draft_save,
            compose_cmds::draft_get,
            compose_cmds::draft_for_conversation,
            compose_cmds::drafts_list,
            compose_cmds::draft_delete,
            compose_cmds::attachment_save,
            commands::folders_list,
            commands::folder_create,
            commands::folder_rename,
            commands::folder_delete,
            commands::search,
            commands::unread_conversations,
            commands::filter_counts,
            commands::invites_range,
            commands::invite_respond,
            commands::settings_get,
            commands::settings_update,
            commands::app_info,
            commands::storage_status,
            commands::storage_set_location,
            commands::storage_reset_location,
            commands::vault_status,
            mail_cmds::mail_accounts,
            mail_cmds::mail_account_check,
            mail_cmds::mail_account_help,
            mail_cmds::mail_certificate_probe,
            mail_cmds::mail_account_add,
            mail_cmds::mail_account_update,
            mail_cmds::mail_account_remove,
            mail_cmds::mail_mailboxes,
            mail_cmds::mail_account_folders,
            mail_cmds::mail_folder_role_set,
            mail_cmds::stored_accounts,
            mail_cmds::stored_account_set,
            mail_cmds::mail_sync,
            mail_cmds::conversation_action,
            mail_cmds::conversations_action,
            mail_cmds::conversations_action_undo,
            commands::conversation_ids,
            commands::conversations_update,
            mail_cmds::message_trash,
            mail_cmds::conversation_move_targets,
            mail_cmds::conversation_action_undo,
            mail_cmds::mail_send,
            mail_cmds::mail_outgoing,
            mail_cmds::mail_outgoing_decide,
            backup_cmds::backup_status,
            backup_cmds::backup_setup,
            drive_cmds::backup_drive_setup,
            drive_cmds::backup_drive_reconnect,
            drive_cmds::backup_drive_help,
            backup_cmds::backup_run,
            backup_cmds::backup_verify,
            backup_cmds::backup_cancel,
            backup_cmds::backup_set_frequency,
            backup_cmds::backup_forget,
            backup_cmds::backup_key_show,
            backup_cmds::backup_key_save,
            backup_cmds::backup_key_confirm,
            backup_cmds::backup_restore_points,
            backup_cmds::backup_restore_preview,
            backup_cmds::backup_restore_run,
            backup_cmds::backup_restore_adopt,
            backup_cmds::backup_restore_undo,
            import_cmds::import_status,
            import_cmds::import_pick,
            import_cmds::import_run,
            import_cmds::import_cancel,
            import_cmds::import_clear,
            export_cmds::export_run,
            export_cmds::export_cancel,
            export_cmds::backup_pick_open,
            export_cmds::backup_pick_search,
            export_cmds::backup_pick_close,
            export_cmds::backup_pick_run,
            retention_cmds::retention_get,
            retention_cmds::retention_set,
            retention_cmds::retention_run,
            sync_cmds::sync_status,
            sync_cmds::sync_create,
            sync_cmds::sync_join,
            sync_cmds::sync_reconnect,
            sync_cmds::sync_run,
            sync_cmds::sync_cancel,
            sync_cmds::sync_forget,
            sync_cmds::sync_key_show,
            sync_cmds::sync_set_content,
            sync_cmds::sync_clear_conflicts,
            sync_cmds::sync_revoke,
            sync_cmds::sync_receive_here,
            update_cmds::update_check,
            update_cmds::update_page,
            background::background_get,
            background::background_set,
            commands::selftest_info,
            commands::selftest_canary,
            commands::selftest_finish,
            commands::bench_mode,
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
