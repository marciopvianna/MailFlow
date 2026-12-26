//! Importação de EML, MBOX e pastas do Thunderbird, sem rede (ADR 0018).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use mailflow_core::{ConversationQuery, ConversationSummary};
use mailflow_engine::import::{Group, ImportReport, scan};
use mailflow_engine::{Engine, EngineError, Secrets};
use mailflow_storage::Store;

struct NoSecrets;

impl Secrets for NoSecrets {
    fn password(&self, _: &str) -> Result<String, EngineError> {
        Err(EngineError::MissingSecret)
    }
}

struct Ctx {
    engine: Engine,
    store: Arc<Mutex<Store>>,
    root: PathBuf,
}

impl Drop for Ctx {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn ctx() -> Ctx {
    let root = std::env::temp_dir().join(format!("mf-import-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(root.join("database")).unwrap();
    let store = Store::open(&root.join("database").join("mailflow.sqlite3")).unwrap();
    let store = Arc::new(Mutex::new(store));
    Ctx {
        engine: Engine::new(store.clone(), root.clone(), Arc::new(NoSecrets)),
        store,
        root,
    }
}

impl Ctx {
    fn put(&self, rel: &str, bytes: &[u8]) -> PathBuf {
        let p = self.root.join("origem").join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, bytes).unwrap();
        p
    }

    fn local(&self) -> String {
        let s = self.store.lock().unwrap();
        s.local_account_ensure("eu@example.org").unwrap()
    }

    fn import(&self, account: &str, groups: &[Group], folder: Option<i64>) -> ImportReport {
        let go = AtomicBool::new(false);
        let rep = self
            .engine
            .import(account, groups, folder, &go, &mut |done, total| {
                assert!(done <= total)
            })
            .unwrap();
        self.engine.index_account(account, &|_| {}).unwrap();
        rep
    }

    fn list(&self, folder_id: Option<i64>) -> Vec<ConversationSummary> {
        let q = ConversationQuery {
            folder_id,
            limit: 100,
            ..Default::default()
        };
        let s = self.store.lock().unwrap();
        s.conversations_list(&q).unwrap().items
    }

    /// Bytes de todos os `.eml` guardados.
    fn stored(&self) -> Vec<Vec<u8>> {
        fn walk(d: &Path, out: &mut Vec<Vec<u8>>) {
            for e in fs::read_dir(d).into_iter().flatten().flatten() {
                if e.path().is_dir() {
                    walk(&e.path(), out);
                } else {
                    out.push(fs::read(e.path()).unwrap());
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root.join("accounts"), &mut out);
        out
    }
}

fn find(roots: &[PathBuf]) -> Vec<Group> {
    scan(roots, &AtomicBool::new(false), &mut |_, _| {}).unwrap()
}

fn eml(id: &str, from: &str, subject: &str, reply_to: Option<&str>) -> String {
    let reply = reply_to
        .map(|r| format!("In-Reply-To: <{r}@x.org>\r\n"))
        .unwrap_or_default();
    format!(
        "From: {from}\r\nTo: eu@example.org\r\nSubject: {subject}\r\nMessage-ID: <{id}@x.org>\r\n{reply}Date: Tue, 10 Oct 2023 10:00:00 +0000\r\n\r\nTexto de {id}\r\n"
    )
}

fn mbox(items: &[&str]) -> Vec<u8> {
    items
        .iter()
        .map(|m| format!("From - Tue Oct 10 10:00:00 2023\r\n{m}\r\n"))
        .collect::<String>()
        .into_bytes()
}

#[test]
fn thunderbird_profile_becomes_conversations_once() {
    let c = ctx();
    let a = eml("a", "Ana <ana@x.org>", "Obra", None);
    let mozilla = format!("X-Mozilla-Status: 0001\r\nX-Mozilla-Status2: 00000000\r\n{a}");
    let gone = format!(
        "X-Mozilla-Status: 0009\r\n{}",
        eml("apagada", "x@x.org", "Apagada", None)
    );
    let reply = eml("b", "Eu <eu@example.org>", "Re: Obra", Some("a"));
    c.put("Mail/Local Folders/Inbox", &mbox(&[&mozilla, &gone]));
    c.put("Mail/Local Folders/Inbox.msf", b"indice do Thunderbird");
    c.put("Mail/Local Folders/Sent", &mbox(&[&reply]));
    c.put(
        "Mail/Local Folders/Clientes.sbd/Norte",
        &mbox(&[&eml("c", "Bia <bia@x.org>", "Norte", None)]),
    );
    c.put(
        "Mail/Local Folders/Trash",
        &mbox(&[&eml("d", "Caio <caio@x.org>", "Lixo", None)]),
    );
    c.put("Mail/Local Folders/vazia", b"");

    let root = c.root.join("origem").join("Mail");
    let before = fs::read(root.join("Local Folders/Inbox")).unwrap();
    let groups = find(std::slice::from_ref(&root));
    let seen: Vec<_> = groups
        .iter()
        .map(|g| (g.name.as_str(), g.messages, g.skip))
        .collect();
    assert_eq!(
        seen,
        [
            ("Local Folders / Clientes / Norte", 1, false),
            ("Local Folders / Inbox", 2, false),
            ("Local Folders / Sent", 1, false),
            ("Local Folders / Trash", 1, true),
        ]
    );
    let chosen: Vec<Group> = groups.into_iter().filter(|g| !g.skip).collect();
    let folder = c
        .store
        .lock()
        .unwrap()
        .folder_create("Importados", None)
        .unwrap();
    let account = c.local();
    let rep = c.import(&account, &chosen, Some(folder.id));
    assert_eq!((rep.added, rep.deleted, rep.existing), (3, 1, 0));

    let list = c.list(None);
    assert_eq!(list.len(), 2, "a resposta enviada entra na conversa");
    assert!(list.iter().all(|x| x.unread == 0));
    assert_eq!(c.list(Some(folder.id)).len(), 2);
    let obra = list.iter().find(|x| x.title == "Obra").unwrap();
    assert_eq!((obra.msg_count, obra.participants.as_str()), (2, "Ana"));
    // Os bytes guardados são os do arquivo, e o arquivo não muda.
    assert!(c.stored().contains(&mozilla.into_bytes()));
    assert_eq!(fs::read(root.join("Local Folders/Inbox")).unwrap(), before);

    // De novo, agora com a marca de lida diferente: nada entra.
    let changed = format!("X-Mozilla-Status: 0011\r\n{a}");
    c.put("Mail/Local Folders/Inbox", &mbox(&[&changed]));
    let again: Vec<Group> = find(&[root]).into_iter().filter(|g| !g.skip).collect();
    let rep = c.import(&account, &again, None);
    assert_eq!((rep.added, rep.existing), (0, 3));
    assert_eq!(c.list(None).len(), 2);
    // Sem conta conectada não há por onde responder.
    let s = c.store.lock().unwrap();
    assert!(s.mail_accounts().unwrap().is_empty());
    assert_eq!(s.reply_source(1).unwrap(), None);
}

#[test]
fn eml_files_maildir_and_junk_files() {
    let c = ctx();
    let one = c.put(
        "solta.eml",
        eml("a", "Ana <ana@x.org>", "Solta", None).as_bytes(),
    );
    let bad = c.put("foto.eml", &[0xFF, 0xD8, 0, 1, 2, 3]);
    c.put("pasta/leia.txt", b"nada de e-mail aqui");
    c.put(
        "pasta/Arquivo/cur/1700000000.M1.host",
        eml("b", "Bia <bia@x.org>", "Maildir", None).as_bytes(),
    );
    // Sem Message-ID: só bytes iguais contam como repetida.
    let plain = "From: ana@x.org\r\nSubject: Sem id\r\n\r\noi\r\n";
    c.put("pasta/x/1.eml", plain.as_bytes());
    c.put("pasta/x/2.eml", plain.as_bytes());
    c.put("pasta/x/3.eml", plain.replace("oi", "outra").as_bytes());

    let groups = find(&[one, bad, c.root.join("origem").join("pasta")]);
    let names: Vec<_> = groups
        .iter()
        .map(|g| (g.name.as_str(), g.messages))
        .collect();
    assert_eq!(names, [("Arquivo", 1), ("Arquivos .eml", 2), ("x", 3)]);
    let rep = c.import(&c.local(), &groups, None);
    assert_eq!((rep.added, rep.existing, rep.invalid), (4, 1, 1));
    assert_eq!(c.list(None).len(), 4);
}

#[test]
fn cancelled_import_keeps_what_entered_and_resumes() {
    let c = ctx();
    let all: Vec<String> = (0..20)
        .map(|i| eml(&format!("m{i}"), "Ana <ana@x.org>", &format!("N {i}"), None))
        .collect();
    let refs: Vec<&str> = all.iter().map(String::as_str).collect();
    let groups = find(&[c.put("tudo.mbox", &mbox(&refs))]);
    assert_eq!((groups[0].name.as_str(), groups[0].messages), ("tudo", 20));
    let account = c.local();
    let stop = AtomicBool::new(false);
    let mut calls = 0;
    let rep = c
        .engine
        .import(&account, &groups, None, &stop, &mut |_, _| {
            calls += 1;
            stop.store(calls == 5, Ordering::Relaxed);
        })
        .unwrap();
    assert!(rep.cancelled);
    assert_eq!(rep.added, 5);
    let rep = c.import(&account, &groups, None);
    assert_eq!((rep.added, rep.existing), (15, 5));
    assert_eq!(c.list(None).len(), 20);
    assert!(
        scan(
            &[c.root.join("origem")],
            &AtomicBool::new(true),
            &mut |_, _| {}
        )
        .is_none()
    );
}

/// Conversa guardada numa pasta pelo usuário não muda de lugar.
#[test]
fn import_folder_respects_the_users_choice() {
    let c = ctx();
    let account = c.local();
    let first = eml("a", "Ana <ana@x.org>", "Obra", None);
    c.import(&account, &find(&[c.put("1.eml", first.as_bytes())]), None);
    let id = c.list(None)[0].id;
    let (mine, imported) = {
        let s = c.store.lock().unwrap();
        let mine = s.folder_create("Minha", None).unwrap().id;
        s.conversation_update(
            id,
            &mailflow_core::ConversationPatch {
                folder_id: Some(Some(mine)),
                ..Default::default()
            },
        )
        .unwrap();
        (mine, s.folder_create("Importados", None).unwrap().id)
    };
    let reply = eml("b", "Ana <ana@x.org>", "Re: Obra", Some("a"));
    let groups = find(&[c.put("2.eml", reply.as_bytes())]);
    c.import(&account, &groups, Some(imported));
    assert_eq!(c.list(Some(mine)).len(), 1);
    assert_eq!(c.list(Some(mine))[0].msg_count, 2);
    assert!(c.list(Some(imported)).is_empty());
}

/// Tirar os importados da lista não apaga nada, e importar mais os devolve.
#[test]
fn imported_archive_leaves_the_list_without_losing_files() {
    let c = ctx();
    let acc = c.local();
    let a = c.put(
        "a.eml",
        eml("a", "Ana <ana@x.org>", "Obra", None).as_bytes(),
    );
    c.import(&acc, &find(&[a]), None);
    let files = c.stored();
    let found = |c: &Ctx| {
        let q = mailflow_core::SearchQuery {
            text: "obra".into(),
            limit: 10,
            ..Default::default()
        };
        c.store.lock().unwrap().search(&q).unwrap().items.len()
    };
    assert_eq!((c.list(None).len(), found(&c)), (1, 1));

    c.store
        .lock()
        .unwrap()
        .stored_account_set(&acc, false)
        .unwrap();
    assert_eq!((c.list(None).len(), found(&c)), (0, 0));
    assert_eq!(c.stored(), files);
    {
        let s = c.store.lock().unwrap();
        assert!(s.indexable_accounts().unwrap().is_empty());
        let kept = s.stored_accounts().unwrap();
        assert_eq!(
            (kept[0].messages, kept[0].local, kept[0].on_list),
            (1, true, false)
        );
    }
    c.store
        .lock()
        .unwrap()
        .stored_account_set(&acc, true)
        .unwrap();
    assert_eq!((c.list(None).len(), found(&c)), (1, 1));

    c.store
        .lock()
        .unwrap()
        .stored_account_set(&acc, false)
        .unwrap();
    assert_eq!(c.local(), acc, "o mesmo arquivo, sem criar outro");
    let b = c.put(
        "b.eml",
        eml("b", "Bia <bia@x.org>", "Outra", None).as_bytes(),
    );
    c.import(&acc, &find(&[b]), None);
    assert_eq!(c.list(None).len(), 2);
}
