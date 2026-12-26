//! Dois ou três dispositivos simulados, cada um com perfil próprio, trocando
//! arquivos por uma pasta. O critério é sempre o mesmo: todos terminam iguais.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use mailflow_backup::{BackupKey, Destination, LocalFolder};
use mailflow_core::account::*;
use mailflow_engine::{Engine, EngineError, Secrets};
use mailflow_storage::Store;
use mailflow_storage::drafts::{DraftFile, DraftRow};
use mailflow_storage::eml::no_faults;
use mailflow_storage::mail::SummaryRow;
use mailflow_storage::sync::{NewSync, SyncKind};
use mailflow_sync::*;
use rusqlite::Connection;

const ID: &str = "0a1b2c3d-3333-4333-8333-333333333333";

struct NoSecrets;
impl Secrets for NoSecrets {
    fn password(&self, _: &str) -> Result<String, EngineError> {
        Err(EngineError::MissingSecret)
    }
}

/// O lugar comum e a chave.
struct World {
    base: PathBuf,
    key: BackupKey,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

impl World {
    fn new() -> World {
        let base = std::env::temp_dir().join(format!("mailflow-sync-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(base.join("comum")).unwrap();
        let w = World {
            base,
            key: BackupKey::generate(),
        };
        create(&w.dest(), &w.base.join("tmp"), &w.key, ID, 1).unwrap();
        w
    }

    fn dest(&self) -> LocalFolder {
        LocalFolder::new(self.base.join("comum"))
    }

    fn device(&self, name: &str, first: bool) -> Device<'_> {
        let d = Device::open(self, name);
        d.join(first);
        d
    }

    fn files(&self, dir: &str) -> Vec<String> {
        let mut v: Vec<String> = self
            .dest()
            .list(dir)
            .unwrap()
            .into_iter()
            .map(|f| f.0)
            .collect();
        v.sort();
        v
    }
}

struct Device<'w> {
    w: &'w World,
    root: PathBuf,
    store: Arc<Mutex<Store>>,
    engine: Engine,
    name: String,
    /// Identificadores locais, diferentes em cada dispositivo.
    imap: String,
    pop3: String,
}

fn settings(proto: IncomingProtocol) -> AccountSettings {
    let host = match proto {
        IncomingProtocol::Imap => "imap.example.org",
        IncomingProtocol::Pop3 => "pop.example.org",
    };
    let server = |h: &str| ServerConfig {
        host: h.into(),
        port: 993,
        security: Security::Tls,
        username: "u@example.org".into(),
        trust: TlsTrust::Platform,
    };
    AccountSettings {
        display_name: "Teste".into(),
        email: "u@example.org".into(),
        incoming_protocol: proto,
        incoming: server(host),
        smtp: server("smtp.example.org"),
        sent_copy: SentCopy::None,
        signature: String::new(),
        signature_html: String::new(),
    }
}

fn eml(mid: &str, extra: &str) -> String {
    format!(
        "Message-ID: <{mid}>\r\nFrom: Ana <ana@example.org>\r\nTo: u@example.org\r\n\
         Date: Fri, 18 Dec 2026 10:00:00 +0000\r\nSubject: Assunto {mid}\r\n{extra}\r\ncorpo {mid}\r\n"
    )
}

impl<'w> Device<'w> {
    fn open(w: &'w World, name: &str) -> Device<'w> {
        let root = w.base.join(name);
        fs::create_dir_all(root.join("database")).unwrap();
        let store = Arc::new(Mutex::new(
            Store::open(&root.join("database/mailflow.sqlite3")).unwrap(),
        ));
        let engine = Engine::new(Arc::clone(&store), root.clone(), Arc::new(NoSecrets));
        let mut ids = Vec::new();
        for p in [IncomingProtocol::Imap, IncomingProtocol::Pop3] {
            let id = uuid::Uuid::new_v4().to_string();
            store
                .lock()
                .unwrap()
                .mail_account_insert(&MailAccount {
                    id: id.clone(),
                    settings: settings(p),
                    enabled: true,
                    created_at: 1,
                })
                .unwrap();
            ids.push(id);
        }
        Device {
            w,
            root,
            store,
            engine,
            name: name.into(),
            pop3: ids.pop().unwrap(),
            imap: ids.pop().unwrap(),
        }
    }

    fn join(&self, first: bool) {
        self.db()
            .sync_setup(&NewSync {
                sync_id: ID,
                kind: SyncKind::Local,
                path: "x",
                content: true,
                name: &self.name,
                platform: "teste",
                first,
            })
            .unwrap();
    }

    fn db(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store.lock().unwrap()
    }

    fn sql(&self) -> Connection {
        Connection::open(self.root.join("database/mailflow.sqlite3")).unwrap()
    }

    fn one<T: rusqlite::types::FromSql>(&self, q: &str) -> T {
        self.sql().query_row(q, [], |r| r.get(0)).unwrap()
    }

    fn exec(&self, q: &str) {
        let n = self.sql().execute(q, []).unwrap();
        assert!(n > 0, "nada mudou: {q}");
    }

    fn index(&self) {
        let accounts = self.db().indexable_accounts().unwrap();
        for a in accounts {
            self.engine.index_account(&a, &|_| {}).unwrap();
        }
    }

    fn sync_on(&self, d: &dyn Destination) -> Result<Report, SyncError> {
        let work = self.root.join("sync-tmp");
        let r = run(
            &Job {
                engine: &self.engine,
                store: &self.store,
                root: &self.root,
                work: &work,
                now: 1_800_000_000,
            },
            d,
            &self.w.key,
            &AtomicBool::new(false),
        );
        assert!(!work.exists(), "sobra na pasta temporária");
        r
    }

    /// Uma rodada como a do app: traz, organiza, aplica o que esperava.
    fn sync(&self) -> Report {
        let r = self.sync_on(&self.w.dest()).unwrap();
        if !r.accounts.is_empty() {
            self.index();
        }
        r
    }

    /// Mensagem que as duas máquinas leem do mesmo servidor IMAP.
    fn imap_mail(&self, mid: &str) {
        let raw = eml(mid, "");
        let mut db = self.db();
        let id = db
            .eml_persist(&self.root, &self.imap, &mut raw.as_bytes(), &no_faults)
            .unwrap()
            .id;
        let s = SummaryRow {
            message_id: Some(mid.into()),
            from_addr: Some("ana@example.org".into()),
            sent_date: Some(1_797_588_000),
            ..SummaryRow::default()
        };
        // O caminho de importados dispensa um servidor de verdade no teste.
        db.import_record(&id, &self.imap, &s, "INBOX", false, None)
            .unwrap();
    }

    fn pop3_mail(&self, mid: &str, uidl: &str) {
        let raw = eml(mid, "");
        let mut db = self.db();
        let id = db
            .eml_persist(&self.root, &self.pop3, &mut raw.as_bytes(), &no_faults)
            .unwrap()
            .id;
        let s = SummaryRow {
            message_id: Some(mid.into()),
            from_addr: Some("ana@example.org".into()),
            sent_date: Some(1_797_588_000),
            ..SummaryRow::default()
        };
        db.mail_message_upsert(&id, &self.pop3, &s).unwrap();
        db.pop3_insert(&self.pop3, uidl, &id).unwrap();
    }

    fn draft(&self, id: &str, body: &str) {
        self.db()
            .draft_save(&DraftRow {
                id: id.into(),
                account_id: self.imap.clone(),
                eml_id: None,
                mode: "new".into(),
                to: "bia@example.org".into(),
                cc: String::new(),
                bcc: String::new(),
                subject: "Proposta".into(),
                body: body.into(),
                include_original: true,
                files: vec![DraftFile {
                    path: "C:/x/contrato.pdf".into(),
                    name: "contrato.pdf".into(),
                    size: 10,
                }],
                updated_at: 5,
            })
            .unwrap();
    }

    /// Tudo o que precisa ser igual em todos, sem identificadores locais.
    fn view(&self) -> Vec<String> {
        let c = self.sql();
        let mut out = Vec::new();
        for q in [
            "WITH RECURSIVE t(id, path) AS (
                 SELECT id, name FROM folders WHERE parent_id IS NULL
                 UNION ALL SELECT f.id, t.path || '/' || f.name FROM folders f JOIN t ON f.parent_id = t.id)
             SELECT 'pasta ' || path FROM t",
            "WITH RECURSIVE t(id, path) AS (
                 SELECT id, name FROM folders WHERE parent_id IS NULL
                 UNION ALL SELECT f.id, t.path || '/' || f.name FROM folders f JOIN t ON f.parent_id = t.id)
             SELECT 'conversa ' || c.title || ' fixa=' || c.pinned || ' seguir=' || c.follow_up
                    || ' nao_lidas=' || c.unread || ' arquivada=' || coalesce(c.archived_through, '-')
                    || ' pasta=' || coalesce((SELECT path FROM t WHERE id = c.folder_id), '-')
               FROM conversations c",
            "SELECT 'rascunho ' || id || ' ' || subject || ' ' || body FROM drafts",
            "SELECT 'imagens ' || address FROM image_senders",
        ] {
            let mut s = c.prepare(q).unwrap();
            let rows: Vec<String> = s
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            out.extend(rows);
        }
        out.sort();
        out
    }
}

fn settle(all: &[&Device<'_>]) {
    for _ in 0..4 {
        for d in all {
            d.sync();
        }
    }
    for d in &all[1..] {
        assert_eq!(all[0].view(), d.view(), "{} x {}", all[0].name, d.name);
    }
}

fn two_with_mail(w: &World) -> (Device<'_>, Device<'_>) {
    let a = w.device("a", true);
    for m in ["m1@x", "m2@x"] {
        a.imap_mail(m);
    }
    a.index();
    let b = w.device("b", false);
    for m in ["m2@x", "m1@x"] {
        b.imap_mail(m);
    }
    b.index();
    (a, b)
}

#[test]
fn organisation_travels_both_ways() {
    let w = World::new();
    let (a, b) = two_with_mail(&w);
    let top = a.db().folder_create("Clientes", None).unwrap().id;
    a.db().folder_create("Norte", Some(top)).unwrap();
    a.exec("UPDATE conversations SET folder_id = (SELECT id FROM folders WHERE name = 'Norte'), pinned = 1 WHERE title LIKE '%m1%'");
    a.exec("INSERT INTO image_senders VALUES ('ana@example.org', 1)");
    settle(&[&a, &b]);
    assert!(
        b.view()
            .iter()
            .any(|l| l.contains("pasta=Clientes/Norte") && l.contains("fixa=1"))
    );

    b.exec("UPDATE conversations SET follow_up = 1, archived_through = 99 WHERE title LIKE '%m2%'");
    b.exec("UPDATE folders SET name = 'Sul' WHERE name = 'Norte'");
    b.exec("DELETE FROM image_senders");
    settle(&[&a, &b]);
    assert!(a.view().contains(&"pasta Clientes/Sul".to_string()));
    assert!(
        a.view()
            .iter()
            .any(|l| l.contains("m2") && l.contains("seguir=1") && l.contains("arquivada=99"))
    );

    // Desfazer também viaja, e rodada sem mudança não publica nada.
    a.exec("UPDATE conversations SET pinned = 0, folder_id = NULL WHERE pinned = 1");
    settle(&[&a, &b]);
    let before = w.files("events");
    assert_eq!((a.sync().sent, b.sync().sent), (0, 0));
    assert_eq!(w.files("events"), before);
}

#[test]
fn mark_waits_for_the_conversation_to_arrive() {
    let w = World::new();
    let a = w.device("a", true);
    a.imap_mail("m1@x");
    a.index();
    a.exec("UPDATE conversations SET pinned = 1");
    a.sync();
    let b = w.device("b", false);
    b.sync();
    b.imap_mail("m1@x");
    b.index();
    // Chegou antes da conversa: não pode ser entendido como "desafixada aqui".
    settle(&[&b, &a]);
    assert_eq!(b.one::<i64>("SELECT pinned FROM conversations"), 1);
}

#[test]
fn same_folder_created_twice_becomes_one() {
    let w = World::new();
    let (a, b) = two_with_mail(&w);
    for (d, m) in [(&a, "m1"), (&b, "m2")] {
        let f = d.db().folder_create("Projetos", None).unwrap().id;
        d.db().folder_create(m, Some(f)).unwrap();
        d.exec(&format!(
            "UPDATE conversations SET folder_id = {f} WHERE title LIKE '%{m}%'"
        ));
    }
    settle(&[&a, &b]);
    assert_eq!(
        a.one::<i64>("SELECT count(*) FROM folders WHERE name = 'Projetos'"),
        1
    );
    assert_eq!(a.one::<i64>("SELECT count(*) FROM folders"), 3);
    assert_eq!(
        a.one::<i64>("SELECT count(*) FROM conversations WHERE folder_id IS NOT NULL"),
        2
    );
}

#[test]
fn deleted_folder_does_not_come_back_and_mail_stays() {
    let w = World::new();
    let (a, b) = two_with_mail(&w);
    let f = a.db().folder_create("Velha", None).unwrap().id;
    a.exec(&format!("UPDATE conversations SET folder_id = {f}"));
    settle(&[&a, &b]);
    // B, desligado, renomeia depois de A apagar.
    a.db().folder_delete(f).unwrap();
    a.sync();
    b.exec("UPDATE folders SET name = 'Nova'");
    settle(&[&a, &b]);
    assert_eq!(b.one::<i64>("SELECT count(*) FROM folders"), 0);
    assert_eq!(b.one::<i64>("SELECT count(*) FROM conversations"), 2);
}

#[test]
fn concurrent_drafts_keep_both_texts() {
    let w = World::new();
    let (a, b) = two_with_mail(&w);
    let id = "11111111-1111-4111-8111-111111111111";
    a.draft(id, "base");
    settle(&[&a, &b]);
    assert!(
        b.one::<String>("SELECT attachments_json FROM drafts")
            .contains("\"path\":\"\"")
    );
    // Uma edição depois da outra não é conflito.
    b.draft(id, "segunda");
    settle(&[&a, &b]);
    assert_eq!(a.one::<i64>("SELECT count(*) FROM drafts"), 1);
    assert_eq!(a.one::<String>("SELECT body FROM drafts"), "segunda");
    // Os dois mexem sem se ver.
    a.draft(id, "versao A");
    b.draft(id, "versao B");
    settle(&[&a, &b]);
    let mut bodies: Vec<String> = a
        .sql()
        .prepare("SELECT body FROM drafts")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    bodies.sort();
    assert_eq!(bodies, ["versao A", "versao B"]);
    // Apagado de um lado, editado do outro: o texto sobrevive como cópia.
    let other: String = a.one(&format!("SELECT id FROM drafts WHERE id <> '{id}'"));
    a.db().draft_delete(&other).unwrap();
    settle(&[&a, &b]);
    a.db().draft_delete(id).unwrap();
    b.draft(id, "texto novo");
    settle(&[&a, &b]);
    assert_eq!(a.one::<i64>("SELECT count(*) FROM drafts"), 1);
    assert_eq!(a.one::<String>("SELECT body FROM drafts"), "texto novo");
}

#[test]
fn pop3_mail_and_reading_travel_and_only_one_receives() {
    let w = World::new();
    let a = w.device("a", true);
    for (m, u) in [("p1@x", "u1"), ("p2@x", "u2")] {
        a.pop3_mail(m, u);
    }
    a.index();
    assert_eq!(a.sync().messages_out, 2);
    assert_eq!(a.sync().messages_out, 0, "não publica de novo");
    assert_eq!(w.files("packs").len(), 1);

    let b = Device::open(&w, "b");
    b.join(false);
    assert!(
        b.db().sync_pop3_elsewhere(&b.pop3).unwrap(),
        "espera saber quem recebe"
    );
    assert_eq!(b.sync().messages_in, 2);
    assert_eq!(b.sync().messages_out, 0, "o que chegou não volta");
    assert_eq!(
        b.one::<i64>("SELECT count(*) FROM conversations WHERE unread = 1"),
        2
    );
    // Os bytes são os mesmos do original.
    assert_eq!(
        a.one::<String>(
            "SELECT group_concat(sha256) FROM (SELECT sha256 FROM eml_objects ORDER BY 1)"
        ),
        b.one::<String>(
            "SELECT group_concat(sha256) FROM (SELECT sha256 FROM eml_objects ORDER BY 1)"
        )
    );
    assert!(b.db().sync_pop3_elsewhere(&b.pop3).unwrap());
    assert!(!a.db().sync_pop3_elsewhere(&a.pop3).unwrap());
    assert_eq!(
        b.db().pop3_known(&b.pop3).unwrap().len(),
        2,
        "assume sem baixar de novo"
    );

    let c = b.one::<i64>("SELECT id FROM conversations WHERE title LIKE '%p1%'");
    b.db().pop3_set_seen(c, true).unwrap();
    settle(&[&a, &b]);
    assert_eq!(
        a.one::<i64>("SELECT count(*) FROM conversations WHERE unread = 1"),
        1
    );

    b.db().sync_receive_here(&b.pop3).unwrap();
    settle(&[&a, &b]);
    assert!(a.db().sync_pop3_elsewhere(&a.pop3).unwrap());
    assert!(!b.db().sync_pop3_elsewhere(&b.pop3).unwrap());
}

#[test]
fn retention_waits_for_the_other_devices() {
    let w = World::new();
    let a = w.device("a", true);
    a.pop3_mail("p1@x", "u1");
    a.index();
    let block = |d: &Device<'_>, acc: &str, pop3| d.db().sync_retention_block(acc, pop3).unwrap();
    assert_eq!(block(&a, &a.pop3, true), Some("sync_pending"));
    a.sync();
    a.db().sync_finish(None).unwrap();
    assert_eq!(block(&a, &a.pop3, true), None);
    assert_eq!(block(&a, &a.imap, false), Some("sync_imap"));
    a.db().sync_finish(Some("offline")).unwrap();
    assert_eq!(block(&a, &a.pop3, true), Some("sync_pending"));
    a.db().sync_finish(None).unwrap();
    let b = w.device("b", false);
    b.sync();
    assert_eq!(block(&b, &b.pop3, true), Some("sync_receiver"));
    a.db().sync_set_content(false).unwrap();
    assert_eq!(block(&a, &a.pop3, true), Some("sync_content"));
    a.db().sync_forget().unwrap();
    assert_eq!(block(&a, &a.imap, false), None);
}

#[test]
fn sent_mail_is_never_sent_again() {
    let w = World::new();
    let a = w.device("a", true);
    // Enviada por uma conta POP3: nenhum servidor guarda cópia.
    let raw = eml("s1@x", "").replace("From: Ana <ana@example.org>", "From: u@example.org");
    let id = a
        .db()
        .eml_persist(&a.root, &a.pop3, &mut raw.as_bytes(), &no_faults)
        .unwrap()
        .id;
    let queue = |state: &str| {
        a.exec(&format!(
            "INSERT OR REPLACE INTO outgoing_queue(id, account_id, eml_id, envelope_json, state, attempts, created_at, updated_at)
             VALUES ('q', '{}', '{id}', '{{}}', '{state}', 1, 1, 1)",
            a.pop3
        ))
    };
    queue("queued");
    assert_eq!(a.sync().messages_out, 0, "ainda não foi aceita");
    queue("accepted");
    assert_eq!(a.sync().messages_out, 1);
    let b = w.device("b", false);
    assert_eq!(b.sync().messages_in, 1);
    assert_eq!(
        b.one::<i64>("SELECT count(*) FROM messages WHERE is_sent = 1"),
        1
    );
    assert_eq!(b.one::<i64>("SELECT count(*) FROM outgoing_queue"), 0);
}

#[test]
fn revoked_device_stops_and_hands_over_pop3() {
    let w = World::new();
    let (a, b) = two_with_mail(&w);
    settle(&[&a, &b]);
    b.db().sync_receive_here(&b.pop3).unwrap();
    settle(&[&a, &b]);
    let b_id = b.db().sync_state().unwrap().unwrap().device_id;
    a.db().sync_revoke(&b_id).unwrap();
    a.sync();
    assert!(!a.db().sync_pop3_elsewhere(&a.pop3).unwrap());
    let before = w.files("events");
    b.db().folder_create("Depois", None).unwrap();
    assert!(matches!(b.sync_on(&w.dest()), Err(SyncError::Revoked)));
    assert_eq!(w.files("events"), before, "retirado não publica");
    a.sync();
    assert_eq!(a.one::<i64>("SELECT count(*) FROM folders"), 0);
    assert!(
        a.db()
            .sync_devices()
            .unwrap()
            .iter()
            .any(|d| d.id == b_id && d.revoked)
    );
}

#[test]
fn late_device_catches_up_after_consolidation() {
    let w = World::new();
    let (a, b) = two_with_mail(&w);
    settle(&[&a, &b]);
    let f = a.db().folder_create("P0", None).unwrap().id;
    for i in 1..=70 {
        a.exec(&format!("UPDATE folders SET name = 'P{i}' WHERE id = {f}"));
        a.sync();
        if i == 20 {
            b.sync();
        }
    }
    let me = a.db().sync_state().unwrap().unwrap().device_id;
    let own = w
        .files("events")
        .iter()
        .filter(|n| n.starts_with(&me))
        .count();
    assert!(own < 64, "{own}");
    let c = w.device("c", false);
    c.imap_mail("m1@x");
    c.imap_mail("m2@x");
    c.index();
    settle(&[&a, &b, &c]);
    assert_eq!(c.one::<String>("SELECT name FROM folders"), "P70");
}

#[test]
fn restored_database_gets_a_new_identity_and_loses_nothing() {
    let w = World::new();
    let (a, b) = two_with_mail(&w);
    settle(&[&a, &b]);
    let old = a.db().sync_state().unwrap().unwrap().device_id;
    let copy = w.base.join("copia.sqlite3");
    a.sql()
        .execute("VACUUM INTO ?1", [copy.to_str().unwrap()])
        .unwrap();
    a.db().folder_create("Depois da copia", None).unwrap();
    settle(&[&a, &b]);

    // O mesmo banco, de antes da pasta, volta a rodar.
    let c = Device {
        w: &w,
        root: a.root.clone(),
        store: Arc::new(Mutex::new(Store::open(&copy).unwrap())),
        engine: a.engine.clone(),
        name: "restaurado".into(),
        imap: a.imap.clone(),
        pop3: a.pop3.clone(),
    };
    c.db().folder_create("Do restaurado", None).unwrap();
    c.sync();
    assert_ne!(c.db().sync_state().unwrap().unwrap().device_id, old);
    b.sync();
    c.sync();
    for d in ["Depois da copia", "Do restaurado"] {
        assert_eq!(
            b.one::<i64>(&format!("SELECT count(*) FROM folders WHERE name = '{d}'")),
            1
        );
        let n: i64 = Connection::open(&copy)
            .unwrap()
            .query_row("SELECT count(*) FROM folders WHERE name = ?1", [d], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(n, 1, "{d}");
    }
    drop(c);
    fs::remove_file(copy).ok();
}

/// Falha na enésima operação.
struct Flaky {
    inner: LocalFolder,
    left: AtomicUsize,
}

impl Flaky {
    fn tick(&self) -> io::Result<()> {
        if self
            .left
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_err()
        {
            return Err(io::ErrorKind::ConnectionReset.into());
        }
        Ok(())
    }
}

impl Destination for Flaky {
    fn put(&self, n: &str, p: &Path) -> io::Result<()> {
        self.tick()?;
        self.inner.put(n, p)?;
        // O arquivo chegou, mas a confirmação se perdeu.
        self.tick()
    }
    fn open(&self, n: &str) -> io::Result<Box<dyn io::Read>> {
        self.tick()?;
        self.inner.open(n)
    }
    fn list(&self, d: &str) -> io::Result<Vec<(String, u64)>> {
        self.tick()?;
        self.inner.list(d)
    }
    fn remove(&self, n: &str) -> io::Result<()> {
        self.tick()?;
        self.inner.remove(n)
    }
    fn free_space(&self) -> Option<u64> {
        None
    }
}

#[test]
fn a_drop_at_any_point_loses_nothing() {
    let w = World::new();
    let (a, b) = two_with_mail(&w);
    a.pop3_mail("p1@x", "u1");
    a.index();
    a.db().folder_create("Clientes", None).unwrap();
    a.exec("UPDATE conversations SET pinned = 1 WHERE title LIKE '%m1%'");
    for d in [&a, &b] {
        for n in 0..40 {
            let f = Flaky {
                inner: w.dest(),
                left: AtomicUsize::new(n),
            };
            if d.sync_on(&f).is_ok() {
                break;
            }
            assert!(n < 39, "nunca termina");
        }
        d.index();
    }
    settle(&[&a, &b]);
    assert!(b.view().iter().any(|l| l.contains("p1")));
    assert!(b.view().contains(&"pasta Clientes".to_string()));
}

#[test]
fn damaged_or_foreign_files_change_nothing() {
    let w = World::new();
    let (a, b) = two_with_mail(&w);
    a.db().folder_create("Clientes", None).unwrap();
    a.sync();
    let dir = w.base.join("comum/events");
    let name = w.files("events")[0].clone();
    let good = fs::read(dir.join(&name)).unwrap();
    let mut bad = good.clone();
    let mid = bad.len() / 2;
    bad[mid] ^= 1;
    fs::write(dir.join(&name), &bad).unwrap();
    assert_eq!(b.sync_on(&w.dest()).unwrap_err().code(), "damaged");
    assert_eq!(b.one::<i64>("SELECT count(*) FROM folders"), 0);
    fs::remove_file(dir.join(&name)).unwrap();
    // Um lote com o nome de outro dispositivo.
    let me = a.db().sync_state().unwrap().unwrap().device_id;
    let forged = name.replace(&me, "0a1b2c3d-9999-4999-8999-999999999999");
    fs::write(dir.join(&forged), &good).unwrap();
    assert_eq!(b.sync_on(&w.dest()).unwrap_err().code(), "damaged");
    fs::remove_file(dir.join(&forged)).unwrap();
    // Volta o certo: segue como se nada tivesse acontecido.
    fs::write(dir.join(&name), &good).unwrap();
    settle(&[&a, &b]);
    assert_eq!(b.one::<i64>("SELECT count(*) FROM folders"), 1);
    // Chave errada e lugar vazio são recusados.
    assert_eq!(
        check_key(&w.dest(), &BackupKey::generate(), ID)
            .unwrap_err()
            .code(),
        "wrong_key"
    );
    check_key(&w.dest(), &w.key, ID).unwrap();
    fs::remove_file(w.base.join("comum/sync.json")).unwrap();
    assert_eq!(b.sync_on(&w.dest()).unwrap_err().code(), "not_found");
}

/// Três dispositivos mexendo ao acaso, sincronizando fora de ordem.
#[test]
fn random_work_always_converges() {
    // Mais rodadas: MAILFLOW_SYNC_SEEDS=60.
    let seeds = std::env::var("MAILFLOW_SYNC_SEEDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(6u64);
    for seed in 1..=seeds {
        let w = World::new();
        let (a, b) = two_with_mail(&w);
        let c = w.device("c", false);
        c.imap_mail("m1@x");
        c.imap_mail("m2@x");
        c.index();
        let all = [&a, &b, &c];
        let mut x = seed * 7919;
        let mut next = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        let id = "11111111-1111-4111-8111-111111111111";
        for step in 0..45 {
            let d = all[next(3) as usize];
            let pick = |t: &str| {
                format!(
                    "(SELECT id FROM {t} ORDER BY id LIMIT 1 OFFSET {})",
                    step % 2
                )
            };
            match next(9) {
                0 => drop(d.db().folder_create(["Um", "Dois", "Tres"][next(3) as usize], None)),
                1 => drop(d.sql().execute(&format!("UPDATE folders SET name = 'R{step}' WHERE id = {}", pick("folders")), [])),
                2 => drop(d.sql().execute(&format!("DELETE FROM folders WHERE id = {}", pick("folders")), [])),
                3 => drop(d.sql().execute(&format!("UPDATE conversations SET pinned = 1 - pinned, folder_id = {} WHERE id = {}", pick("folders"), pick("conversations")), [])),
                4 => drop(d.sql().execute(&format!("UPDATE conversations SET follow_up = 1 - follow_up, archived_through = {step} WHERE id = {}", pick("conversations")), [])),
                5 => d.draft(id, &format!("texto {step}")),
                _ => drop(d.sync()),
            }
        }
        settle(&all);
    }
}

/// Custo de procurar mudanças numa caixa grande. Rodar com `--release --ignored`.
#[test]
#[ignore = "medição"]
fn cost_of_looking_for_changes() {
    let w = World::new();
    let a = w.device("a", true);
    a.pop3_mail("m1@x", "u1");
    a.index();
    a.db().folder_create("Clientes", None).unwrap();
    // 15 mil conversas, 5 mil com alguma marca, mil mensagens POP3.
    let c = a.sql();
    c.execute_batch(
        "PRAGMA foreign_keys = OFF; BEGIN;
         CREATE TEMP TABLE n AS WITH RECURSIVE n(i) AS (SELECT 1000 UNION ALL SELECT i + 1 FROM n WHERE i < 16000) SELECT i FROM n;",
    )
    .unwrap();
    let copy = |table: &str, key: &str, set: &[(&str, &str)], count: &str| {
        let cols: Vec<String> = c
            .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let exprs: Vec<String> = cols
            .iter()
            .map(|c| {
                set.iter()
                    .find(|(k, _)| k == c)
                    .map_or(format!("t.{c}"), |(_, v)| (*v).to_string())
            })
            .collect();
        c.execute(
            &format!(
                "INSERT INTO {table} SELECT {} FROM (SELECT * FROM {table} ORDER BY {key} LIMIT 1) t, n WHERE {count}",
                exprs.join(", ")
            ),
            [],
        )
        .unwrap();
    };
    copy(
        "eml_objects",
        "id",
        &[
            ("id", "'e' || i"),
            ("rel_path", "'p' || i"),
            ("sha256", "printf('%064d', i)"),
        ],
        "1",
    );
    copy(
        "mail_messages",
        "eml_id",
        &[("eml_id", "'e' || i"), ("message_id", "'m' || i")],
        "1",
    );
    copy(
        "conversations",
        "id",
        &[
            ("id", "i"),
            ("thread_key", "'t' || i"),
            ("pinned", "i % 9 = 0"),
            ("archived_through", "CASE WHEN i % 4 = 0 THEN i END"),
        ],
        "1",
    );
    copy(
        "messages",
        "id",
        &[
            ("id", "i"),
            ("conversation_id", "i"),
            ("eml_id", "'e' || i"),
        ],
        "1",
    );
    copy(
        "pop3_messages",
        "uidl",
        &[
            ("uidl", "'u' || i"),
            ("eml_id", "'e' || i"),
            ("seen", "i % 2"),
        ],
        "i < 2000",
    );
    c.execute_batch("COMMIT").unwrap();
    drop(c);
    let time = |what: &str| {
        let t = std::time::Instant::now();
        a.db().sync_reconcile(true).unwrap();
        println!("{what}: {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    };
    time("primeira vez (tudo é novo)");
    println!("eventos: {}", a.db().sync_outbox(1_000_000).unwrap().len());
    let mut idle: Vec<f64> = (0..9)
        .map(|_| {
            let t = std::time::Instant::now();
            a.db().sync_reconcile(true).unwrap();
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    idle.sort_by(f64::total_cmp);
    println!(
        "sem mudança: mediana {:.0} ms, pior {:.0} ms",
        idle[4], idle[8]
    );
}
