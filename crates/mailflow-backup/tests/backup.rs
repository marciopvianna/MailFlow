//! Backup e restauração de ponta a ponta, com perfis e destinos temporários.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use mailflow_backup::*;
use mailflow_core::account::*;
use mailflow_storage::Store;
use mailflow_storage::backup::TargetKind;
use mailflow_storage::eml::no_faults;

const ACC: &str = "6f1c1f0e-1111-4111-8111-111111111111";
const ACC2: &str = "6f1c1f0e-2222-4222-8222-222222222222";
const ID: &str = "0a1b2c3d-3333-4333-8333-333333333333";

struct Env {
    base: PathBuf,
    store: Mutex<Store>,
    key: BackupKey,
    clock: std::cell::Cell<i64>,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn account(id: &str) -> MailAccount {
    let server = |h: &str| ServerConfig {
        host: h.into(),
        port: 993,
        security: Security::Tls,
        username: "u@example.org".into(),
        trust: TlsTrust::Platform,
    };
    MailAccount {
        id: id.into(),
        settings: AccountSettings {
            display_name: "Teste".into(),
            email: "u@example.org".into(),
            incoming_protocol: IncomingProtocol::Imap,
            incoming: server("imap.example.org"),
            smtp: server("smtp.example.org"),
            sent_copy: SentCopy::Append,
            signature: String::new(),
            signature_html: String::new(),
        },
        enabled: true,
        created_at: 1,
    }
}

impl Env {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!("mailflow-backup-{}", uuid::Uuid::new_v4()));
        let root = base.join("perfil");
        fs::create_dir_all(root.join("database")).unwrap();
        fs::create_dir_all(base.join("destino")).unwrap();
        let mut store = Store::open(&root.join("database/mailflow.sqlite3")).unwrap();
        store.mail_account_insert(&account(ACC)).unwrap();
        store.mail_account_insert(&account(ACC2)).unwrap();
        store
            .backup_target_set(
                ID,
                TargetKind::Local,
                &base.join("destino").to_string_lossy(),
            )
            .unwrap();
        let env = Env {
            store: Mutex::new(store),
            key: BackupKey::generate(),
            clock: std::cell::Cell::new(1_800_000_000),
            base,
        };
        create(&env.dest(), &env.work(), ID, 1_800_000_000).unwrap();
        env
    }

    fn root(&self) -> PathBuf {
        self.base.join("perfil")
    }
    fn work(&self) -> PathBuf {
        self.root().join("backups").join("tmp")
    }
    fn dest(&self) -> LocalFolder {
        LocalFolder::new(self.base.join("destino"))
    }

    fn mail(&self, acc: &str, body: &str) -> (String, PathBuf) {
        let e = self
            .store
            .lock()
            .unwrap()
            .eml_persist(&self.root(), acc, &mut body.as_bytes(), &no_faults)
            .unwrap();
        (e.id, self.root().join(e.rel_path))
    }

    fn run_on(&self, d: &dyn Destination, cancel: &AtomicBool) -> Res<RunReport> {
        self.clock.set(self.clock.get() + 60);
        let root = self.root();
        run(
            &Job {
                store: &self.store,
                root: &root,
                database: &root.join("database/mailflow.sqlite3"),
                work: &self.work(),
                target_id: ID,
                app_version: "teste",
                now: self.clock.get(),
            },
            d,
            &self.key,
            cancel,
            &mut |_| {},
        )
    }

    fn run(&self) -> Res<RunReport> {
        self.run_on(&self.dest(), &AtomicBool::new(false))
    }

    fn restore(&self, snapshot: &str, name: &str) -> Res<(RestoreReport, PathBuf)> {
        let to = self.base.join(name);
        restore(
            &self.dest(),
            &self.key,
            ID,
            snapshot,
            &to,
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .map(|r| (r, to))
    }

    fn verify(&self, snapshot: &str) -> Res<VerifyReport> {
        verify(
            &self.dest(),
            &self.key,
            ID,
            snapshot,
            &AtomicBool::new(false),
            &mut |_| {},
        )
    }
}

/// Todos os `.eml` de um perfil: caminho relativo → bytes.
fn mails(root: &Path) -> HashMap<String, Vec<u8>> {
    fn walk(base: &Path, d: &Path, out: &mut HashMap<String, Vec<u8>>) {
        for e in fs::read_dir(d).unwrap().map(Result::unwrap) {
            if e.path().is_dir() {
                walk(base, &e.path(), out);
            } else {
                let rel = e
                    .path()
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, fs::read(e.path()).unwrap());
            }
        }
    }
    let mut out = HashMap::new();
    walk(root, &root.join("accounts"), &mut out);
    out
}

fn files(dir: PathBuf) -> Vec<PathBuf> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    v.sort();
    v
}

#[test]
fn round_trip_is_identical_and_incremental() {
    let env = Env::new();
    for i in 0..20 {
        env.mail(ACC, &format!("Subject: m{i}\r\n\r\ncorpo {i}\r\n"));
    }
    // Mesmo conteúdo nas duas contas: uma cópia só, dois arquivos na volta.
    env.mail(ACC2, "Subject: m1\r\n\r\ncorpo 1\r\n");
    let first = env.run().unwrap();
    assert_eq!((first.messages, first.added, first.problems), (21, 20, 0));

    let again = env.run().unwrap();
    assert_eq!((again.messages, again.added), (21, 0));
    assert_eq!(files(env.base.join("destino/packs")).len(), 1);

    env.store
        .lock()
        .unwrap()
        .retention_set(ACC, Some(30))
        .unwrap();
    env.mail(ACC, "Subject: nova\r\n\r\nnova\r\n");
    let third = env.run().unwrap();
    assert_eq!((third.messages, third.added), (22, 1));
    assert_eq!(snapshots(&env.dest()).unwrap().len(), 3);
    assert_eq!(snapshots(&env.dest()).unwrap()[0].name, third.snapshot);

    let p = preview(&env.dest(), &env.key, ID, &third.snapshot).unwrap();
    assert_eq!(p.messages, 22);
    let (rep, to) = env.restore(&third.snapshot, "volta").unwrap();
    assert_eq!((rep.messages, rep.missing), (22, 0));
    assert_eq!(mails(&to), mails(&env.root()));

    // O ponto mais antigo continua restaurável, sem a mensagem nova.
    let (rep, old) = env.restore(&first.snapshot, "antigo").unwrap();
    assert_eq!(rep.messages, 21);
    assert_eq!(mails(&old).len(), 21);

    // Só um pedaço do ponto, e nada quando o pacote está danificado.
    let want = env
        .store
        .lock()
        .unwrap()
        .backup_objects(ID)
        .unwrap()
        .into_keys()
        .take(3)
        .collect::<std::collections::HashSet<_>>();
    let part = || {
        extract(
            &env.dest(),
            &env.key,
            ID,
            &first.snapshot,
            &want,
            &AtomicBool::new(false),
            &mut |_| {},
            &mut |_, _| Ok(()),
        )
        .unwrap()
    };
    let n = part().good.len();
    assert!((2..=3).contains(&n), "a mensagem nova não está neste ponto");
    let pack = files(env.base.join("destino/packs"));
    let saved: Vec<_> = pack.iter().map(|p| fs::read(p).unwrap()).collect();
    for (p, raw) in pack.iter().zip(&saved) {
        fs::write(p, &raw[..raw.len() / 2]).unwrap();
    }
    let bad = part();
    assert!(bad.good.is_empty() && bad.damaged_packs.len() == 1);
    for (p, raw) in pack.iter().zip(&saved) {
        fs::write(p, raw).unwrap();
    }

    // O perfil restaurado continua o mesmo backup, sem reenviar nada.
    let back = Store::open(&to.join("database/mailflow.sqlite3")).unwrap();
    assert_eq!(back.mail_accounts().unwrap().len(), 2);
    assert_eq!(back.eml_stats().unwrap().complete, 22);
    assert_eq!(
        back.retention(ACC).unwrap().days,
        None,
        "um perfil restaurado nunca remove do servidor sozinho"
    );
    assert_eq!(back.backup_objects(ID).unwrap().len(), 21);
    assert!(!env.work().exists(), "temporários removidos");
}

#[test]
fn nothing_readable_on_the_destination() {
    let env = Env::new();
    env.mail(ACC, "Subject: segredo-visivel\r\n\r\nsegredo-visivel\r\n");
    env.run().unwrap();
    let key = env.key.secret_text();
    let mut stack = vec![env.base.join("destino")];
    while let Some(d) = stack.pop() {
        for f in files(d) {
            if f.is_dir() {
                stack.push(f);
                continue;
            }
            let raw = fs::read(&f).unwrap();
            for needle in ["segredo-visivel", "example.org", ACC, key.as_str()] {
                assert!(
                    !raw.windows(needle.len()).any(|w| w == needle.as_bytes()),
                    "{}",
                    f.display()
                );
            }
        }
    }
}

#[test]
fn queued_mail_is_not_resent_after_restore() {
    use mailflow_storage::mail::{SentCopyState, StoredEnvelope};
    let env = Env::new();
    let (eml, _) = env.mail(ACC, "Subject: saindo\r\n\r\nx\r\n");
    let env_addr = StoredEnvelope {
        from: "u@example.org".into(),
        to: vec!["a@example.org".into()],
    };
    let id = "0a1b2c3d-4444-4444-8444-444444444444";
    env.store
        .lock()
        .unwrap()
        .outgoing_insert(id, ACC, &eml, &env_addr, SentCopyState::Skipped)
        .unwrap();
    let r = env.run().unwrap();
    let (_, to) = env.restore(&r.snapshot, "volta").unwrap();
    let back = Store::open(&to.join("database/mailflow.sqlite3")).unwrap();
    assert_eq!(back.outgoing_get(id).unwrap().state.as_str(), "uncertain");
    assert!(back.outgoing_due(ACC, i64::MAX).unwrap().is_empty());
    let now = env.store.lock().unwrap().outgoing_get(id).unwrap();
    assert_eq!(now.state.as_str(), "queued", "o perfil em uso não muda");
}

/// Restaurar um backup antigo não pode mover mensagens no servidor de novo.
#[test]
fn restored_server_actions_never_run() {
    let env = Env::new();
    let (eml, _) = env.mail(ACC, "Subject: a\r\n\r\na\r\n");
    let db = rusqlite::Connection::open(env.base.join("perfil/database/mailflow.sqlite3")).unwrap();
    db.execute_batch(&format!(
        "INSERT OR IGNORE INTO mail_accounts(id, settings_json, created_at) VALUES ('{ACC}', '{{}}', 0);
         INSERT INTO mailboxes(id, account_id, name, role, selectable) VALUES
           (901, '{ACC}', 'INBOX', 'inbox', 1), (902, '{ACC}', 'Lixeira', 'trash', 1);
         INSERT INTO server_actions(batch, account_id, mailbox_id, uid_validity, uid, eml_id, op,
                                    target_mailbox_id, not_before, created_at, updated_at)
         VALUES (1, '{ACC}', 901, 1, 1, '{eml}', 'move', 902, 0, 0, 0);"
    ))
    .unwrap();
    assert!(env.store.lock().unwrap().actions_due(ACC, 1).unwrap());
    let r = env.run().unwrap();
    let (_, to) = env.restore(&r.snapshot, "volta").unwrap();
    let back = Store::open(&to.join("database/mailflow.sqlite3")).unwrap();
    assert!(!back.actions_due(ACC, i64::MAX).unwrap());
    assert_eq!(back.actions_recover().unwrap(), 0);
}

#[test]
fn wrong_key_and_tampering_are_told_apart() {
    let env = Env::new();
    env.mail(ACC, "Subject: a\r\n\r\na\r\n");
    let s = env.run().unwrap().snapshot;
    let other = BackupKey::generate();
    assert!(matches!(
        preview(&env.dest(), &other, ID, &s),
        Err(BackupError::WrongKey)
    ));

    let dir = env.base.join("destino/snapshots");
    let mac = dir.join(format!("{s}.mac"));
    let good = fs::read(&mac).unwrap();
    // Manifesto sem assinatura, com a de outro, ou trocado por outro ponto.
    fs::remove_file(&mac).unwrap();
    assert!(matches!(env.restore(&s, "x"), Err(BackupError::Damaged)));
    fs::write(&mac, "00".repeat(32)).unwrap();
    assert!(matches!(env.restore(&s, "x"), Err(BackupError::Damaged)));
    fs::write(&mac, &good).unwrap();
    for ext in ["json.zst.age", "mac"] {
        fs::copy(
            dir.join(format!("{s}.{ext}")),
            dir.join(format!("20300101T000000Z-aaaaaaaa.{ext}")),
        )
        .unwrap();
    }
    assert!(matches!(
        env.restore("20300101T000000Z-aaaaaaaa", "x"),
        Err(BackupError::Damaged)
    ));
    assert!(!env.base.join("x").exists());
    assert!(matches!(
        env.restore("../../perfil", "x"),
        Err(BackupError::Destination)
    ));
    env.restore(&s, "ok").unwrap();

    // Banco alterado interrompe tudo e não deixa pasta pela metade.
    let db = dir.join(format!("{s}.sqlite3.zst.age"));
    let mut raw = fs::read(&db).unwrap();
    let mid = raw.len() - 100;
    raw[mid] ^= 1;
    fs::write(&db, raw).unwrap();
    assert!(matches!(env.restore(&s, "y"), Err(BackupError::Damaged)));
    let left: Vec<_> = files(env.base.clone())
        .into_iter()
        .filter(|p| p.to_string_lossy().contains("restauracao"))
        .collect();
    assert!(left.is_empty());
}

#[test]
fn damaged_pack_loses_only_its_messages_and_heals() {
    let env = Env::new();
    env.mail(ACC, "Subject: a\r\n\r\na\r\n");
    env.run().unwrap();
    env.mail(ACC, "Subject: b\r\n\r\nb\r\n");
    let s = env.run().unwrap().snapshot;
    assert_eq!(env.verify(&s).unwrap().damaged_messages, 0);

    let packs = files(env.base.join("destino/packs"));
    assert_eq!(packs.len(), 2);
    let mut raw = fs::read(&packs[0]).unwrap();
    let last = raw.len() - 1;
    raw[last] ^= 1;
    fs::write(&packs[0], raw).unwrap();

    let v = env.verify(&s).unwrap();
    assert_eq!((v.damaged_messages, v.damaged_packs.len()), (1, 1));
    let (rep, to) = env.restore(&s, "parte").unwrap();
    assert_eq!((rep.messages, rep.missing), (1, 1));
    assert_eq!(mails(&to).len(), 1, "nada pela metade fica na pasta");
    let back = Store::open(&to.join("database/mailflow.sqlite3")).unwrap();
    assert_eq!(back.eml_stats().unwrap().missing, 1);

    // O app esquece o pacote ruim e o próximo backup o refaz.
    env.store
        .lock()
        .unwrap()
        .backup_packs_forget(ID, &v.damaged_packs)
        .unwrap();
    let r = env.run().unwrap();
    assert_eq!((r.added, r.messages), (1, 2));
    assert_eq!(env.verify(&r.snapshot).unwrap().damaged_messages, 0);

    // Pacote apagado à mão: percebido sozinho.
    fs::remove_file(files(env.base.join("destino/packs")).pop().unwrap()).unwrap();
    for p in files(env.base.join("destino/packs")) {
        fs::remove_file(p).unwrap();
    }
    let r = env.run().unwrap();
    assert_eq!((r.added, r.rebuilt), (2, 2));
    assert_eq!(env.restore(&r.snapshot, "curado").unwrap().0.messages, 2);
}

#[test]
fn unplugged_destination_is_not_recreated() {
    let env = Env::new();
    env.mail(ACC, "Subject: a\r\n\r\na\r\n");
    env.run().unwrap();
    let (d, away) = (env.base.join("destino"), env.base.join("guardado"));
    fs::rename(&d, &away).unwrap();
    assert!(matches!(env.run(), Err(BackupError::Destination)));
    assert!(!d.exists());
    fs::create_dir(&d).unwrap();
    assert!(
        matches!(env.run(), Err(BackupError::Destination)),
        "pasta vazia não é o backup"
    );
    fs::remove_dir(&d).unwrap();
    fs::rename(&away, &d).unwrap();
    assert_eq!(env.run().unwrap().added, 0);
}

#[test]
fn altered_or_missing_files_are_reported_never_copied() {
    let env = Env::new();
    let (_, kept) = env.mail(ACC, "Subject: copiada antes\r\n\r\n1\r\n");
    env.run().unwrap();
    // Some do disco depois de copiada: continua no backup.
    fs::remove_file(kept).unwrap();
    let (_, bad) = env.mail(ACC, "Subject: alterada\r\n\r\n2\r\n");
    fs::write(&bad, "outra coisa").unwrap();
    let (_, gone) = env.mail(ACC, "Subject: sumiu\r\n\r\n3\r\n");
    fs::remove_file(gone).unwrap();
    let r = env.run().unwrap();
    assert_eq!((r.messages, r.added, r.problems), (1, 0, 2));
    let (rep, to) = env.restore(&r.snapshot, "volta").unwrap();
    assert_eq!((rep.messages, rep.missing), (1, 2));
    let m = mails(&to);
    assert_eq!(m.len(), 1);
    assert!(m.values().next().unwrap().starts_with(b"Subject: copiada"));
}

/// Destino que falha a partir da enésima gravação, com outro erro por vez.
struct Failing<'a> {
    inner: LocalFolder,
    left: AtomicUsize,
    kind: io::ErrorKind,
    cancel: Option<&'a AtomicBool>,
}

impl Destination for Failing<'_> {
    fn put(&self, name: &str, from: &Path) -> io::Result<()> {
        if self.left.load(Ordering::SeqCst) == 0 {
            if let Some(c) = self.cancel {
                c.store(true, Ordering::SeqCst);
                return self.inner.put(name, from);
            }
            return Err(self.kind.into());
        }
        self.left.fetch_sub(1, Ordering::SeqCst);
        self.inner.put(name, from)
    }
    fn open(&self, name: &str) -> io::Result<Box<dyn Read>> {
        self.inner.open(name)
    }
    fn list(&self, dir: &str) -> io::Result<Vec<(String, u64)>> {
        self.inner.list(dir)
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        self.inner.remove(name)
    }
    fn free_space(&self) -> Option<u64> {
        None
    }
}

#[test]
fn interruption_at_any_write_keeps_the_previous_backup() {
    let env = Env::new();
    env.mail(ACC, "Subject: base\r\n\r\n0\r\n");
    let good = env.run().unwrap().snapshot;
    // Gravações de um backup: pacote, banco, assinatura, manifesto.
    for n in 0..4 {
        env.mail(ACC, &format!("Subject: n{n}\r\n\r\n{n}\r\n"));
        for kind in [io::ErrorKind::StorageFull, io::ErrorKind::ConnectionReset] {
            let d = Failing {
                inner: env.dest(),
                left: AtomicUsize::new(n),
                kind,
                cancel: None,
            };
            let e = env.run_on(&d, &AtomicBool::new(false)).unwrap_err();
            let want = if kind == io::ErrorKind::StorageFull {
                "no_space"
            } else {
                "destination"
            };
            // Com o pacote já enviado na tentativa anterior há uma gravação a menos.
            assert_eq!(e.code(), want, "gravação {n}");
            assert_eq!(snapshots(&env.dest()).unwrap().len(), 1);
            if n == 3 {
                break;
            }
        }
        assert_eq!(env.verify(&good).unwrap().damaged_messages, 0);
    }
    let r = env.run().unwrap();
    assert_eq!((r.messages, r.problems), (5, 0));
    assert_eq!(env.restore(&r.snapshot, "fim").unwrap().0.messages, 5);
}

#[test]
fn cancelled_run_resumes_from_finished_packs() {
    let env = Env::new();
    // Três pacotes de ~20 MB.
    for i in 0..3u8 {
        env.mail(
            ACC,
            &format!("Subject: g{i}\r\n\r\n{}", (b'a' + i) as char)
                .repeat(1)
                .chars()
                .chain(std::iter::repeat_n((b'a' + i) as char, 20 * 1024 * 1024))
                .collect::<String>(),
        );
    }
    let cancel = AtomicBool::new(false);
    let d = Failing {
        inner: env.dest(),
        left: AtomicUsize::new(1),
        kind: io::ErrorKind::Other,
        cancel: Some(&cancel),
    };
    assert!(matches!(
        env.run_on(&d, &cancel),
        Err(BackupError::Cancelled)
    ));
    assert!(snapshots(&env.dest()).unwrap().is_empty());
    let r = env.run().unwrap();
    assert_eq!(
        (r.messages, r.added),
        (3, 2),
        "o primeiro pacote foi aproveitado"
    );
    assert_eq!(files(env.base.join("destino/packs")).len(), 3);
    assert_eq!(env.verify(&r.snapshot).unwrap().damaged_messages, 0);
}

#[test]
fn finds_the_backup_from_any_level() {
    let env = Env::new();
    let up = env.base.join("disco");
    let inner = up.join(FOLDER).join(ID);
    fs::create_dir_all(inner.parent().unwrap()).unwrap();
    fs::rename(env.base.join("destino"), &inner).unwrap();
    for from in [&up, &up.join(FOLDER), &inner] {
        let f = find_backups(from).unwrap();
        assert_eq!(
            (f.len(), &f[0].0, f[0].1.backup_id.as_str()),
            (1, &inner, ID)
        );
    }
    assert!(matches!(
        find_backups(&env.root()),
        Err(BackupError::NotFound)
    ));
    let newer =
        r#"{"format":99,"backup_id":"0a1b2c3d-3333-4333-8333-333333333333","created_at":1}"#;
    fs::write(inner.join("backup.json"), newer).unwrap();
    assert!(matches!(find_backups(&inner), Err(BackupError::Newer)));
}

/// Quem volta de um backup não pode repetir a numeração dos eventos.
#[test]
fn restored_profile_asks_for_a_new_sync_identity() {
    let e = Env::new();
    e.mail(ACC, "Subject: a\r\n\r\nx");
    e.store
        .lock()
        .unwrap()
        .sync_setup(&mailflow_storage::sync::NewSync {
            sync_id: ID,
            kind: mailflow_storage::sync::SyncKind::Local,
            path: "x",
            content: true,
            name: "a",
            platform: "teste",
            first: true,
        })
        .unwrap();
    let rep = e.run().unwrap();
    let (_, to) = e.restore(&rep.snapshot, "novo").unwrap();
    let s = Store::open(&to.join("database/mailflow.sqlite3")).unwrap();
    assert!(s.sync_state().unwrap().unwrap().renew);
}
