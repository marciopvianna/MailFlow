//! Exportar `.eml` e trazer de volta uma conta ou conversa do backup, sem
//! servidor: perfis e destinos temporários.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use mailflow_backup as bk;
use mailflow_engine::{Engine, EngineError, Secrets};
use mailflow_storage::Store;
use mailflow_storage::backup::TargetKind;
use mailflow_storage::export::ExportScope;

const TARGET: &str = "0a1b2c3d-3333-4333-8333-333333333333";

struct NoSecrets;
impl Secrets for NoSecrets {
    fn password(&self, _: &str) -> Result<String, EngineError> {
        Err(EngineError::MissingSecret)
    }
}

struct Env {
    root: PathBuf,
    store: Arc<Mutex<Store>>,
    engine: Engine,
    account: String,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn mail(id: &str, subject: &str, to: &str) -> String {
    let reply = if id == "a2" {
        "In-Reply-To: <a1@example.org>\r\n"
    } else {
        ""
    };
    format!(
        "{reply}From: Ana <ana@example.org>\r\nTo: {to}\r\nSubject: {subject}\r\nMessage-ID: <{id}@example.org>\r\nDate: Fri, 18 Dec 2026 10:00:00 +0000\r\n\r\ncorpo {id}\r\n"
    )
}

fn env() -> Env {
    let root = std::env::temp_dir().join(format!("mf-export-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(root.join("database")).unwrap();
    let store = Store::open(&root.join("database/mailflow.sqlite3")).unwrap();
    let account = store.local_account_ensure("eu@example.org").unwrap();
    let store = Arc::new(Mutex::new(store));
    let engine = Engine::new(store.clone(), root.clone(), Arc::new(NoSecrets));
    for (id, s) in [("a1", "Contrato"), ("a2", "Re: Contrato"), ("b1", "=1+1")] {
        assert!(
            engine
                .take_back(&account, mail(id, s, "eu@example.org").as_bytes(), false)
                .unwrap()
        );
    }
    engine.index_account(&account, &|_| {}).unwrap();
    Env {
        root,
        store,
        engine,
        account,
    }
}

impl Env {
    fn conversation(&self, title: &str) -> i64 {
        let s = self.store.lock().unwrap();
        let a = s.saved_accounts().unwrap()[0].id;
        s.saved_conversations(a, title, 10).unwrap()[0].id
    }
}

#[test]
fn exported_files_are_the_original_bytes_with_a_list() {
    let e = env();
    let out = e.root.join("saida");
    let rows = e.engine.export_rows(ExportScope::All).unwrap();
    assert_eq!(rows.len(), 3);
    let go = |rows: &[_], out: &std::path::Path| {
        let _ = std::fs::create_dir(out);
        let mut create = |name: &str| std::fs::File::create_new(out.join(name));
        e.engine.export(
            rows,
            None,
            &mut create,
            &AtomicBool::new(false),
            &mut |_, _| {},
        )
    };
    let r = go(&rows, &out).unwrap();
    assert_eq!((r.messages, r.problems), (3, 0));
    let mut got: Vec<Vec<u8>> = std::fs::read_dir(&out)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().unwrap() == "eml")
        .map(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            assert!(name.starts_with("2026-12-18_") && !name.contains("Contrato"));
            std::fs::read(p).unwrap()
        })
        .collect();
    got.sort();
    let mut want: Vec<Vec<u8>> = [("a1", "Contrato"), ("a2", "Re: Contrato"), ("b1", "=1+1")]
        .iter()
        .map(|(i, s)| mail(i, s, "eu@example.org").into_bytes())
        .collect();
    want.sort();
    assert_eq!(got, want);
    let list = std::fs::read_to_string(out.join("lista.csv")).unwrap();
    assert_eq!(list.lines().count(), 4);
    assert!(list.contains("\"'=1+1\""));
    // Nunca grava por cima de uma pasta que já existe.
    assert!(go(&rows, &out).is_err());

    // Um arquivo estragado fica de fora e é contado.
    let one = e
        .engine
        .export_rows(ExportScope::Conversation(e.conversation("1+1")))
        .unwrap();
    assert_eq!(one.len(), 1);
    let rel = e
        .store
        .lock()
        .unwrap()
        .eml_ref(&one[0].eml_id)
        .unwrap()
        .rel_path;
    std::fs::write(e.root.join(rel), b"outro").unwrap();
    let r = go(&rows, &e.root.join("saida2")).unwrap();
    assert_eq!((r.messages, r.problems), (2, 1));
}

#[test]
fn one_conversation_comes_back_from_the_backup() {
    let e = env();
    let dir = e.root.join("copia");
    std::fs::create_dir_all(&dir).unwrap();
    let dest = bk::LocalFolder::new(dir);
    let key = bk::BackupKey::generate();
    let work = e.root.join("tmp");
    bk::create(&dest, &work, TARGET, 1).unwrap();
    e.store
        .lock()
        .unwrap()
        .backup_target_set(TARGET, TargetKind::Local, "x")
        .unwrap();
    let db = e.root.join("database/mailflow.sqlite3");
    let never = AtomicBool::new(false);
    let snap = bk::run(
        &bk::Job {
            store: &e.store,
            root: &e.root,
            database: &db,
            work: &work,
            target_id: TARGET,
            app_version: "teste",
            now: 1_800_000_000,
        },
        &dest,
        &key,
        &never,
        &mut |_| {},
    )
    .unwrap()
    .snapshot;

    // Todos os arquivos daqui se perdem.
    std::fs::remove_dir_all(e.root.join("accounts")).unwrap();
    e.store
        .lock()
        .unwrap()
        .eml_recover(&e.root, mailflow_storage::eml::RecoveryMode::Full)
        .unwrap();
    assert_eq!(e.store.lock().unwrap().eml_stats().unwrap().complete, 0);

    let old = e.root.join("ponto.sqlite3");
    bk::extract_database(&dest, &key, TARGET, &snap, &old).unwrap();
    let old = Store::open(&old).unwrap();
    let account = old.saved_accounts().unwrap().remove(0);
    assert_eq!((account.messages, &account.mail_id), (3, &e.account));
    let found = old.saved_conversations(account.id, "CONTRATO", 10).unwrap();
    assert_eq!((found.len(), found[0].messages), (1, 2));
    let want: HashSet<String> = old
        .saved_messages(account.id, Some(found[0].id))
        .unwrap()
        .into_iter()
        .map(|m| m.sha256)
        .collect();
    let mut back = 0;
    let mut again = 0;
    for n in [&mut back, &mut again] {
        let got = bk::extract(
            &dest,
            &key,
            TARGET,
            &snap,
            &want,
            &never,
            &mut |_| {},
            &mut |_, raw| {
                *n += u32::from(e.engine.take_back(&e.account, raw, false).unwrap());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(got.good, want);
        assert!(got.damaged_packs.is_empty());
    }
    assert_eq!((back, again), (2, 0), "repetir não duplica");
    let stats = e.store.lock().unwrap().eml_stats().unwrap();
    assert_eq!((stats.complete, stats.missing), (2, 1));
    let rows = e
        .engine
        .export_rows(ExportScope::Conversation(e.conversation("contrato")))
        .unwrap();
    assert_eq!(rows.len(), 2);
    for r in rows {
        e.engine.export_bytes(&r.eml_id).unwrap();
    }
}
