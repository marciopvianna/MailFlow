//! Política de retenção (ADR 0022): ligar, ver o estado e a rodada de fundo.
//! Só o que o backup acabou de devolver inteiro pode sair do servidor.

use std::collections::HashSet;
use std::time::Duration;

use mailflow_backup as bk;
use mailflow_engine::RetentionPlan;
use mailflow_storage::backup::TargetKind;
use mailflow_storage::retention::Retention;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;
use crate::backup_cmds::{self as backup, Done, Kind, with_store};
use crate::commands::CmdError;
use crate::folder::Folder;
use crate::mail_cmds;

type Res<T> = Result<T, CmdError>;

const FIRST: Duration = Duration::from_secs(10 * 60);
const EVERY: Duration = Duration::from_secs(60 * 60);

/// Prazos oferecidos; 0 = só neste computador.
const DAYS: [u32; 5] = [0, 30, 90, 180, 365];

#[derive(Debug, Serialize)]
pub struct View {
    #[serde(flatten)]
    policy: Retention,
    /// O que falta para poder ligar ou continuar (código estável).
    block: Option<&'static str>,
    /// (prazo, mensagens que ele alcança hoje).
    reach: Vec<(u32, u32)>,
}

/// Além das condições do banco: a chave no cofre e um lugar que não se perca
/// junto com este computador.
fn block(st: &AppState, account: &str) -> Res<Option<&'static str>> {
    if let Some(b) = with_store(st, |s| s.retention_block(account))? {
        return Ok(Some(b));
    }
    let t = backup::target(st)?;
    if t.kind == TargetKind::Local
        && Folder::from_text(&t.path).same_disk(&st.profile.location.root)
    {
        return Ok(Some("backup_same_disk"));
    }
    if !matches!(backup::key_in_vault(st, &t.id), Ok(Some(_))) {
        return Ok(Some("missing_key"));
    }
    Ok(None)
}

#[tauri::command]
pub async fn retention_get(app: AppHandle, id: String) -> Res<View> {
    backup::blocking(move || {
        let st = app.state::<AppState>();
        let block = block(&st, &id)?;
        with_store(&st, |s| {
            Ok(View {
                policy: s.retention(&id)?,
                block,
                reach: DAYS
                    .iter()
                    .map(|d| Ok((*d, s.retention_reach(&id, *d, backup::unix_now())?)))
                    .collect::<Result<_, mailflow_core::CoreError>>()?,
            })
        })
    })
    .await
}

/// `accepted`: o usuário marcou que entendeu o que sai do servidor.
#[tauri::command]
pub async fn retention_set(
    app: AppHandle,
    id: String,
    days: Option<u32>,
    accepted: bool,
) -> Res<()> {
    backup::blocking(move || {
        let st = app.state::<AppState>();
        if let Some(d) = days {
            if !DAYS.contains(&d) || !accepted {
                return Err(CmdError::new(
                    "invalid_input",
                    "Confirme que entendeu antes de ligar a remoção.".into(),
                ));
            }
            if let Some(code) = block(&st, &id)? {
                return Err(CmdError::new(
                    code,
                    "Ainda falta uma condição para ligar a remoção.".into(),
                ));
            }
        }
        with_store(&st, |s| s.retention_set(&id, days))?;
        let _ = app.emit("mail_accounts_changed", ());
        Ok(())
    })
    .await
}

/// Lê de volta do último ponto de restauração tudo o que está no plano.
fn prove(app: &AppHandle, plan: &RetentionPlan) -> Res<HashSet<String>> {
    let st = app.state::<AppState>();
    // Uma operação de backup por vez: nada muda no destino durante a prova.
    let guard = st.backup.begin(Kind::Retention)?;
    let result = prove_now(&st, plan);
    // Só para a tela de backup reler o estado; o motivo fica na conta.
    backup::finish(app, Kind::Retention, guard, Ok(Done::default()));
    result
}

fn prove_now(st: &AppState, plan: &RetentionPlan) -> Res<HashSet<String>> {
    let t = backup::target(st)?;
    let told = backup::told(t.kind);
    let key = backup::key_in_vault(st, &t.id)?.ok_or_else(backup::missing_key)?;
    let dest = backup::open_target(st, &t, false)?;
    let last = bk::snapshots(dest.as_ref())
        .map_err(told)?
        .into_iter()
        .next()
        .ok_or(bk::BackupError::NotFound)?;
    let got = bk::extract(
        dest.as_ref(),
        &key,
        &t.id,
        &last.name,
        &plan.hashes(),
        &st.backup.cancel_flag(),
        &mut |_| {},
        &mut |_, _| Ok(()),
    )
    .map_err(told)?;
    if !got.damaged_packs.is_empty() {
        // O próximo backup envia de novo; até lá nada sai do servidor.
        with_store(st, |s| {
            s.backup_packs_forget(&t.id, &got.damaged_packs)?;
            s.backup_finish(&t.id, Some("damaged"), 0)
        })?;
        return Err(bk::BackupError::Damaged.into());
    }
    Ok(got.good)
}

async fn round(app: &AppHandle, id: &str) -> Res<()> {
    let (engine, busy) = {
        let st = app.state::<AppState>();
        (st.engine.clone(), st.mail_busy.clone())
    };
    let uncertain = engine.has_uncertain_removals(id)?;
    let on = with_store(&app.state::<AppState>(), |s| s.retention(id))?
        .days
        .is_some();
    if !on && !uncertain {
        return Ok(());
    }
    // Estado do servidor de agora: marcas, pastas e numeração.
    let synced = mail_cmds::run_sync(app, &engine, &busy, id).await?;
    let mut plan = RetentionPlan::default();
    let mut proven = HashSet::new();
    if on && synced.mailbox_errors.is_empty() {
        let (worker, account, planner) = (app.clone(), id.to_string(), engine.clone());
        (plan, proven) = backup::blocking(move || {
            let st = worker.state::<AppState>();
            let plan = planner.retention_plan(&account, backup::unix_now())?;
            if plan.is_empty() {
                return Ok(Default::default());
            }
            let result = match block(&st, &account)? {
                Some(code) => Err(code),
                None => prove(&worker, &plan).map_err(|e| e.code()),
            };
            match result {
                Ok(proven) => Ok((plan, proven)),
                // Sem prova não há remoção; o motivo aparece na conta.
                Err("busy" | "cancelled") => Ok(Default::default()),
                Err(code) => {
                    with_store(&st, |s| s.retention_note(&account, Some(code)))?;
                    Ok(Default::default())
                }
            }
        })
        .await?;
    }
    if plan.is_empty() && !uncertain {
        return Ok(());
    }
    let Some(_guard) = busy.take_account(id) else {
        return Ok(());
    };
    engine
        .retention_apply(id, &plan, &proven, backup::unix_now())
        .await?;
    Ok(())
}

/// Uma rodada por hora, uma conta por vez.
pub fn start_background(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST).await;
        loop {
            let accounts = with_store(&app.state::<AppState>(), |s| s.mail_accounts());
            for a in accounts.unwrap_or_default() {
                if a.account.enabled && a.last_error.is_none() {
                    let _ = round(&app, &a.account.id).await;
                    let _ = app.emit("mail_accounts_changed", ());
                }
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}

/// Rodada pedida na hora, só em perfil de teste (ver docs/TEST_PLAN.md).
#[tauri::command]
pub async fn retention_run(app: AppHandle, state: State<'_, AppState>, id: String) -> Res<()> {
    if state.profile.location.mode != mailflow_storage::profile::DataMode::Environment {
        return Err(CmdError::new(
            "not_allowed",
            "Só em perfil de teste.".into(),
        ));
    }
    round(&app, &id).await?;
    let _ = app.emit("mail_accounts_changed", ());
    Ok(())
}
