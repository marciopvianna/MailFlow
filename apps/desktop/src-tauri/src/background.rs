//! Sincronização com o app fechado e avisos, só no Android (ADR 0027).
//!
//! O sistema chama `SyncJob` (Background.kt) num processo separado. Com o app
//! fechado, ele abre o perfil, recebe mensagens e sai. Com o app aberto, o
//! perfil está bloqueado: o próprio app sincroniza. Aqui nada é enviado por
//! SMTP nem aplicado no servidor: isso só acontece com o app aberto.

use mailflow_storage::profile::{DataLocation, Profile, ProfileError};
use serde::Serialize;
use tauri::AppHandle;

use crate::commands::CmdError;

#[derive(Debug, Serialize)]
pub struct Background {
    /// Só existe no Android.
    available: bool,
    enabled: bool,
    /// O Android deixa o MailFlow mostrar avisos.
    allowed: bool,
}

#[cfg(not(target_os = "android"))]
pub fn open_profile(location: DataLocation) -> Result<Profile, ProfileError> {
    Profile::open(location)
}

#[cfg(target_os = "android")]
pub use phone::{app_ready, open_profile};

#[tauri::command]
pub async fn background_get() -> Result<Background, CmdError> {
    #[cfg(target_os = "android")]
    {
        let n = crate::android::notices_state().ok_or_else(unavailable)?;
        Ok(Background {
            available: true,
            enabled: n > 0,
            allowed: n > 1,
        })
    }
    #[cfg(not(target_os = "android"))]
    Ok(Background {
        available: false,
        enabled: false,
        allowed: false,
    })
}

#[tauri::command]
pub async fn background_set(app: AppHandle, on: bool) -> Result<(), CmdError> {
    #[cfg(target_os = "android")]
    {
        // Só o que chegar daqui em diante vira aviso.
        phone::mark_seen(&app);
        if crate::android::notices_set(on) {
            return Ok(());
        }
    }
    let _ = (app, on);
    Err(unavailable())
}

fn unavailable() -> CmdError {
    CmdError::new(
        "unavailable",
        "O sistema não aceitou a sincronização em segundo plano.".into(),
    )
}

#[cfg(target_os = "android")]
mod phone {
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, Once, OnceLock};
    use std::time::{Duration, Instant, SystemTime};

    use jni::EnvUnowned;
    use jni::objects::{JClass, JObject, JString};
    use mailflow_core::lang::tr;
    use mailflow_storage::Store;
    use tauri::Manager;

    use super::*;
    use crate::{AppState, android, mail_cmds, sync_cmds};

    /// Pedido do app para o processo em segundo plano soltar o perfil.
    const STOP: &str = "stop-background";
    const WAIT: Duration = Duration::from_secs(8);
    /// Pedido mais velho que isto sobrou de uma abertura interrompida.
    const STALE: Duration = Duration::from_secs(20);
    /// E-mail mais antigo que isto não vira aviso.
    const RECENT_SECS: i64 = 2 * 86_400;
    const NAMES: usize = 4;

    static APP: OnceLock<AppHandle> = OnceLock::new();

    pub fn app_ready(app: &AppHandle) {
        let _ = APP.set(app.clone());
    }

    fn stop_file(root: &Path) -> PathBuf {
        root.join("cache").join(STOP)
    }

    /// Abre o perfil; se a sincronização em segundo plano o estiver usando,
    /// pede que ela saia e espera.
    pub fn open_profile(location: DataLocation) -> Result<Profile, ProfileError> {
        let stop = stop_file(&location.root);
        let limit = Instant::now() + WAIT;
        let r = loop {
            match Profile::open(location.clone()) {
                Err(ProfileError::Locked) if Instant::now() < limit => {
                    let _ = std::fs::write(&stop, b"");
                    std::thread::sleep(Duration::from_millis(50));
                }
                r => break r,
            }
        };
        let _ = std::fs::remove_file(&stop);
        r
    }

    fn stop_asked(stop: &Path) -> bool {
        std::fs::metadata(stop)
            .and_then(|m| m.modified())
            .is_ok_and(|t| {
                SystemTime::now()
                    .duration_since(t)
                    .is_ok_and(|age| age < STALE)
            })
    }

    fn take(store: &Arc<Mutex<Store>>) -> String {
        let since = mail_cmds::now() - RECENT_SECS;
        let Some(new) = store
            .lock()
            .ok()
            .and_then(|s| s.take_unnoticed(since, NAMES).ok())
        else {
            return String::new();
        };
        // Quantidade, título e nome do canal; depois, um remetente por linha.
        let title = match new.count {
            1 => tr("1 mensagem nova", "1 new message", "1 mensaje nuevo").to_string(),
            n => format!(
                "{n} {}",
                tr("mensagens novas", "new messages", "mensajes nuevos")
            ),
        };
        let channel = tr("Mensagens novas", "New messages", "Mensajes nuevos");
        let mut out = format!("{}\n{title}\n{channel}", new.count);
        for name in new.senders {
            out.push('\n');
            out.extend(name.chars().filter(|c| !c.is_control()).take(60));
        }
        out
    }

    pub fn mark_seen(app: &AppHandle) {
        let _ = take(&app.state::<AppState>().store);
    }

    /// Contas que se atualizam sozinhas: ligadas, já sincronizadas uma vez
    /// (a primeira carga é grande e fica para o app aberto) e sem erro que
    /// dependa do usuário.
    fn due(st: &AppState) -> Vec<String> {
        let Ok(s) = st.store.lock() else {
            return Vec::new();
        };
        s.mail_accounts()
            .unwrap_or_default()
            .into_iter()
            .filter(|a| {
                a.account.enabled
                    && a.last_sync_at.is_some()
                    && !mail_cmds::needs_user(a.last_error.as_deref())
            })
            .map(|a| a.account.id)
            .collect()
    }

    /// App fechado. `None` = o perfil está em uso pelo app.
    fn closed() -> Option<String> {
        let location = android::location()?;
        let root = location.root.clone();
        let stop = stop_file(&root);
        if stop_asked(&stop) {
            return None;
        }
        let profile = match Profile::open(location) {
            Ok(p) => p,
            Err(ProfileError::Locked) => return None,
            Err(_) => return Some(String::new()),
        };
        // Interrompido no meio, o app confere todos os arquivos ao abrir.
        let marker = root.join(crate::RUNNING_MARKER);
        let ours = !marker.exists();
        if std::fs::File::create(&marker).is_err() {
            return Some(String::new());
        }
        let working = Arc::new(());
        let watch = Arc::downgrade(&working);
        std::thread::spawn(move || {
            while watch.upgrade().is_some() {
                if stop_asked(&stop) {
                    // O usuário abriu o app: sair já é seguro (ADR 0007) e
                    // solta o bloqueio do perfil na hora.
                    std::process::exit(0);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let database = profile.location.database_path();
        let text = Store::open(&database)
            .ok()
            .map(|store| work(&crate::app_state(profile, store, Instant::now())))
            .unwrap_or_default();
        if ours {
            let _ = std::fs::remove_file(&marker);
        }
        drop(working);
        Some(text)
    }

    fn work(st: &AppState) -> String {
        for id in due(st) {
            let ok = tauri::async_runtime::block_on(st.engine.sync_account(&id, &|_| {})).is_ok();
            if ok {
                let _ = st.engine.index_account(&id, &|_| {});
            }
        }
        for id in sync_cmds::run_headless(st) {
            let _ = st.engine.index_account(&id, &|_| {});
        }
        take(&st.store)
    }

    /// App aberto, fora da tela.
    fn open() -> String {
        let Some(app) = APP.get() else {
            return String::new();
        };
        let st = app.state::<AppState>();
        tauri::async_runtime::block_on(async {
            for id in due(&st) {
                if mail_cmds::run_sync(app, &st.engine, &st.mail_busy, &id)
                    .await
                    .is_ok()
                {
                    mail_cmds::index_finished(&st.mail_busy, &id).await;
                }
            }
        });
        sync_cmds::start(app);
        take(&st.store)
    }

    fn text<'l>(env: &mut EnvUnowned<'l>, s: Option<String>) -> JString<'l> {
        env.with_env(|env| -> Result<_, jni::errors::Error> {
            match s {
                Some(s) => env.new_string(s),
                None => Ok(JString::null()),
            }
        })
        .resolve::<jni::errors::LogErrorAndDefault>()
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_app_mailflow_desktop_Native_closed<'l>(
        mut env: EnvUnowned<'l>,
        _: JClass<'l>,
        context: JObject<'l>,
    ) -> JString<'l> {
        static READY: Once = Once::new();
        READY.call_once(|| {
            env.with_env(|env| -> Result<(), jni::errors::Error> {
                let vm = env.get_java_vm()?;
                let context = env.new_global_ref(&context)?;
                // SAFETY: este processo só tem o serviço (sem Activity), então
                // ninguém mais registra o contexto; a referência não é liberada.
                unsafe {
                    ndk_context::initialize_android_context(
                        vm.get_raw().cast(),
                        context.into_raw().cast(),
                    );
                }
                Ok(())
            })
            .resolve::<jni::errors::LogErrorAndDefault>();
        });
        let r = std::panic::catch_unwind(closed).unwrap_or(Some(String::new()));
        text(&mut env, r)
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_app_mailflow_desktop_Native_open<'l>(
        mut env: EnvUnowned<'l>,
        _: JClass<'l>,
    ) -> JString<'l> {
        let r = std::panic::catch_unwind(open).unwrap_or_default();
        text(&mut env, Some(r))
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_app_mailflow_desktop_Native_seen<'l>(
        _: EnvUnowned<'l>,
        _: JClass<'l>,
    ) {
        let _ = std::panic::catch_unwind(|| {
            if let Some(app) = APP.get() {
                mark_seen(app);
            }
        });
    }
}
