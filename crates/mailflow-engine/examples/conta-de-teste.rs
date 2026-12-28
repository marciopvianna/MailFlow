//! Conta fictícia para o teste de longa duração (scripts/bench-24h.ps1), sempre
//! contra o GreenMail local e no perfil indicado por `MAILFLOW_DATA_DIR`.
//!
//!   conta-de-teste criar <endereço> <senha>   imprime o UUID da conta
//!   conta-de-teste conferir                   mensagens, conversas, .eml, integridade
//!   conta-de-teste apagar <uuid>              tira a senha do cofre do sistema
//!
//! `MAILFLOW_TESTE_PORTAS=<imaps>,<smtps>` troca as portas (padrão 3993,3465).

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use mailflow_core::account::*;
use mailflow_engine::{Engine, EngineError, Secrets};
use mailflow_mail::tls;
use mailflow_storage::Store;
use mailflow_storage::profile::{DataLocation, DataMode, Inputs, Profile, resolve};
use mailflow_vault::{SecretKind, SecretRef, Vault};

const HOST: &str = "127.0.0.1";
type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// Criar a conta não lê senhas; quem sincroniza é o app.
struct NoSecrets;
impl Secrets for NoSecrets {
    fn password(&self, _: &str) -> Result<String, EngineError> {
        Err(EngineError::MissingSecret)
    }
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["criar", email, password] => create(email, password),
        ["conferir"] => check(),
        ["apagar", id] => {
            let gone = Vault::native()?.delete(&SecretRef::new(id, SecretKind::Password)?)?;
            println!("{}", if gone { "apagada" } else { "não existia" });
            Ok(())
        }
        _ => Err("uso: criar <endereço> <senha> | conferir | apagar <uuid>".into()),
    }
}

/// Só aceita a pasta dada por `MAILFLOW_DATA_DIR`: nunca o perfil de alguém.
fn location() -> Res<DataLocation> {
    let location = resolve(&Inputs::system())?;
    if location.mode != DataMode::Environment {
        return Err("defina MAILFLOW_DATA_DIR com a pasta do teste".into());
    }
    Ok(location)
}

fn create(email: &str, password: &str) -> Res<()> {
    let profile = Profile::open(location()?)?;
    let store = Store::open(&profile.location.database_path())?;
    if !store.mail_accounts()?.is_empty() {
        return Err("o perfil já tem conta".into());
    }
    let server = |port: u16| -> Res<ServerConfig> {
        let sha256 = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(tls::probe_fingerprint(HOST, port))
            .map_err(|_| "o servidor de teste não respondeu")?;
        Ok(ServerConfig {
            host: HOST.into(),
            port,
            security: Security::Tls,
            username: email.into(),
            trust: TlsTrust::Pinned { sha256 },
        })
    };
    let ports = std::env::var("MAILFLOW_TESTE_PORTAS").unwrap_or_else(|_| "3993,3465".into());
    let (imaps, smtps) = ports.split_once(',').ok_or("portas inválidas")?;
    let settings = AccountSettings {
        display_name: "Teste de 24 horas".into(),
        email: email.into(),
        incoming_protocol: IncomingProtocol::Imap,
        incoming: server(imaps.parse()?)?,
        smtp: server(smtps.parse()?)?,
        sent_copy: SentCopy::None,
        signature: String::new(),
        signature_html: String::new(),
    };
    let engine = Engine::new(
        Arc::new(Mutex::new(store)),
        profile.location.root.clone(),
        Arc::new(NoSecrets),
    );
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
    let account = engine.create_account(&settings, now)?;
    let secret = SecretRef::new(&account.id, SecretKind::Password)?;
    Vault::native()?.set(&secret, password)?;
    println!("{}", account.id);
    Ok(())
}

/// Lê o banco direto e sem escrever: o app pode estar aberto.
fn check() -> Res<()> {
    let location = location()?;
    let db = rusqlite::Connection::open_with_flags(
        location.database_path(),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let count = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0));
    let integrity: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    println!(
        "mensagens={} conversas={} eml={} arquivos={} integridade={integrity}",
        count("SELECT count(*) FROM messages")?,
        count("SELECT count(*) FROM conversations")?,
        count("SELECT count(*) FROM eml_objects WHERE availability = 'complete'")?,
        eml_files(&location.root.join("accounts"))?,
    );
    Ok(())
}

fn eml_files(dir: &Path) -> std::io::Result<u64> {
    let mut total = 0;
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            total += eml_files(&path)?;
        } else if path.extension().is_some_and(|e| e == "eml") {
            total += 1;
        }
    }
    Ok(total)
}
