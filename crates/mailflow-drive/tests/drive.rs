//! Backup, conferência e restauração contra um Google Drive simulado, com
//! quedas de rede, sessão perdida, token vencido e espaço esgotado.
//! Nenhum teste fala com o Google.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use mailflow_backup::*;
use mailflow_core::account::*;
use mailflow_drive::*;
use mailflow_storage::Store;
use mailflow_storage::backup::TargetKind;
use mailflow_storage::eml::no_faults;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const ACC: &str = "6f1c1f0e-1111-4111-8111-111111111111";
const ID: &str = "0a1b2c3d-3333-4333-8333-333333333333";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Up {
    /// Guarda metade da parte e derruba a conexão.
    Cut,
    /// Guarda tudo, mas a resposta não chega.
    Mute,
    Busy,
    /// Sessão desconhecida.
    Lost,
    Quota,
    /// Guarda um byte trocado.
    Corrupt,
}

#[derive(Default, Clone)]
struct Item {
    id: String,
    name: String,
    mime: String,
    props: HashMap<String, String>,
    data: Vec<u8>,
    at: u64,
}

#[derive(Default)]
struct World {
    items: Vec<Item>,
    sessions: HashMap<String, (Item, u64)>,
    seq: u64,
    /// Token aceito; trocar equivale a vencer.
    token: String,
    revoked: bool,
    disabled: bool,
    down: bool,
    uploads: VecDeque<Up>,
    /// Quantas leituras são cortadas ao meio.
    cut_reads: usize,
    no_hash: bool,
    challenge: Option<String>,
    scope: Option<String>,
    renewals: usize,
}

struct Fake {
    world: Arc<Mutex<World>>,
    base: String,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn unescape(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        match b[i] {
            b'%' => {
                out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap()
}

fn pairs(q: &str) -> HashMap<String, String> {
    q.split('&')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (unescape(k), unescape(v)))
        .collect()
}

struct Req {
    method: String,
    path: String,
    query: HashMap<String, String>,
    head: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_req(r: &mut BufReader<TcpStream>) -> Option<Req> {
    let mut line = String::new();
    r.read_line(&mut line).ok().filter(|n| *n > 0)?;
    let mut it = line.split_whitespace();
    let (method, target) = (it.next()?.to_string(), it.next()?.to_string());
    let mut head = HashMap::new();
    loop {
        let mut l = String::new();
        r.read_line(&mut l).ok()?;
        let l = l.trim_end();
        if l.is_empty() {
            break;
        }
        let (k, v) = l.split_once(':')?;
        head.insert(k.to_ascii_lowercase(), v.trim().to_string());
    }
    assert!(!head.contains_key("transfer-encoding"), "tamanho declarado");
    let n = head
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; n];
    r.read_exact(&mut body).ok()?;
    let (path, q) = target.split_once('?').unwrap_or((&target, ""));
    Some(Req {
        method,
        path: path.to_string(),
        query: pairs(q),
        head,
        body,
    })
}

struct Answer {
    status: u16,
    head: Vec<(String, String)>,
    body: Vec<u8>,
    /// Corta depois de tantos bytes do corpo.
    cut: Option<usize>,
}

fn ok(v: Value) -> Answer {
    status(200, v)
}
fn status(status: u16, v: Value) -> Answer {
    Answer {
        status,
        head: vec![],
        body: v.to_string().into_bytes(),
        cut: None,
    }
}
fn refused(code: u16, reason: &str) -> Answer {
    status(code, json!({"error": {"errors": [{"reason": reason}]}}))
}

impl World {
    fn show(&self, i: &Item) -> Value {
        let mut v = json!({"id": i.id, "name": i.name, "createdTime": format!("{:012}", i.at),
            "appProperties": i.props});
        if !i.mime.ends_with("folder") {
            v["size"] = json!(i.data.len().to_string());
            if !self.no_hash {
                v["sha256Checksum"] = json!(hex(&Sha256::digest(&i.data)));
            }
        }
        v
    }

    fn item(&mut self, meta: &[u8]) -> Item {
        let m: Value = serde_json::from_slice(meta).unwrap();
        self.seq += 1;
        Item {
            id: format!("f{}", self.seq),
            name: m["name"].as_str().unwrap().into(),
            mime: m["mimeType"].as_str().unwrap_or("bin").into(),
            props: serde_json::from_value(m["appProperties"].clone()).unwrap(),
            data: vec![],
            at: self.seq,
        }
    }

    /// `None` = derruba a conexão sem responder.
    fn answer(&mut self, r: &Req, base: &str) -> Option<Answer> {
        if self.down {
            return None;
        }
        if r.path == "/token" {
            let f = pairs(std::str::from_utf8(&r.body).unwrap());
            assert_eq!(f["client_id"], "1-a.apps.googleusercontent.com");
            if f["grant_type"] == "authorization_code" {
                let c = URL_SAFE_NO_PAD.encode(Sha256::digest(f["code_verifier"].as_bytes()));
                if self.challenge.as_deref() != Some(&c) || f["code"] != "4/codigo" {
                    return Some(status(400, json!({"error": "invalid_grant"})));
                }
                let scope = self.scope.clone().unwrap_or_default();
                return Some(ok(
                    json!({"access_token": "x", "expires_in": 3600, "refresh_token": "guardar", "scope": scope}),
                ));
            }
            if self.revoked {
                return Some(status(400, json!({"error": "invalid_grant"})));
            }
            self.renewals += 1;
            return Some(ok(json!({"access_token": self.token, "expires_in": 3600})));
        }
        if let Some(id) = r.path.strip_prefix("/sessao/") {
            assert!(!r.head.contains_key("authorization"));
            return self.receive(id.to_string(), r);
        }
        if r.head.get("authorization") != Some(&format!("Bearer {}", self.token)) {
            return Some(refused(401, "authError"));
        }
        if self.disabled {
            return Some(refused(403, "accessNotConfigured"));
        }
        Some(match (r.method.as_str(), r.path.as_str()) {
            ("GET", "/drive/v3/about") => ok(json!({
                "user": {"emailAddress": "teste@example.org"},
                "storageQuota": {"limit": "1000000000", "usage": "1000"}})),
            ("GET", "/drive/v3/files") => self.search(r),
            ("POST", "/drive/v3/files") => {
                let i = self.item(&r.body);
                self.items.push(i.clone());
                ok(self.show(&i))
            }
            ("POST", "/upload/drive/v3/files") => {
                let i = self.item(&r.body);
                let size = r.head["x-upload-content-length"].parse().unwrap();
                let mut a = ok(json!({}));
                a.head
                    .push(("Location".into(), format!("{base}/sessao/{}", i.id)));
                self.sessions.insert(i.id.clone(), (i, size));
                a
            }
            (m, p) => {
                let id = p.strip_prefix("/drive/v3/files/").unwrap();
                let Some(at) = self.items.iter().position(|i| i.id == id) else {
                    return Some(refused(404, "notFound"));
                };
                if m == "DELETE" {
                    self.items.remove(at);
                    return Some(Answer {
                        status: 204,
                        head: vec![],
                        body: vec![],
                        cut: None,
                    });
                }
                assert_eq!(r.query["alt"], "media");
                let from = r
                    .head
                    .get("range")
                    .map(|v| v["bytes=".len()..v.len() - 1].parse::<usize>().unwrap());
                let body = self.items[at].data[from.unwrap_or(0)..].to_vec();
                let cut = (self.cut_reads > 0).then(|| {
                    self.cut_reads -= 1;
                    body.len() / 2
                });
                Answer {
                    status: if from.is_some() { 206 } else { 200 },
                    head: vec![],
                    body,
                    cut,
                }
            }
        })
    }

    /// Duas páginas sempre que há mais de um resultado.
    fn search(&self, r: &Req) -> Answer {
        let q = &r.query["q"];
        assert!(q.contains("trashed = false"));
        let want: Vec<(&str, &str)> = q
            .split("key='")
            .skip(1)
            .map(|p| {
                let (k, rest) = p.split_once('\'').unwrap();
                (k, rest.split('\'').nth(1).unwrap())
            })
            .collect();
        let folder = q.contains("mimeType = '");
        let all: Vec<Value> = self
            .items
            .iter()
            .filter(|i| i.mime.ends_with("folder") == folder)
            .filter(|i| {
                want.iter()
                    .all(|(k, v)| i.props.get(*k).map(String::as_str) == Some(*v))
            })
            .map(|i| self.show(i))
            .collect();
        match (r.query.get("pageToken"), all.len()) {
            (None, 2..) => ok(json!({"files": all[..1], "nextPageToken": "p2"})),
            (Some(_), _) => ok(json!({"files": all[1..]})),
            _ => ok(json!({"files": all})),
        }
    }

    fn receive(&mut self, id: String, r: &Req) -> Option<Answer> {
        let Some((mut item, size)) = self.sessions.remove(&id) else {
            // Já terminada: o Google responde com o arquivo pronto.
            return Some(match self.items.iter().find(|i| i.id == id) {
                Some(i) => ok(self.show(i)),
                None => refused(404, "notFound"),
            });
        };
        let range = r.head["content-range"].strip_prefix("bytes ").unwrap();
        let mut act = None;
        if !range.starts_with('*') {
            let from: usize = range.split('-').next().unwrap().parse().unwrap();
            assert_eq!(from, item.data.len(), "continua de onde parou");
            act = self.uploads.pop_front();
            let mut part = r.body.as_slice();
            match act {
                Some(Up::Cut) => part = &part[..part.len() / 2],
                Some(Up::Lost) => return Some(refused(404, "notFound")),
                Some(Up::Quota) => return Some(refused(403, "storageQuotaExceeded")),
                Some(Up::Busy) => part = &[],
                _ => {}
            }
            item.data.extend_from_slice(part);
            if act == Some(Up::Corrupt) {
                item.data[0] ^= 1;
            }
        }
        let done = item.data.len() as u64 == size;
        let shown = self.show(&item);
        let got = item.data.len();
        if done {
            self.items.push(item);
        } else {
            self.sessions.insert(id, (item, size));
        }
        match act {
            Some(Up::Cut | Up::Mute) => None,
            Some(Up::Busy) => Some(refused(503, "backendError")),
            _ if done => Some(ok(shown)),
            _ => {
                let mut a = status(308, json!({}));
                a.body.clear();
                if got > 0 {
                    a.head
                        .push(("Range".into(), format!("bytes=0-{}", got - 1)));
                }
                Some(a)
            }
        }
    }
}

fn serve(s: TcpStream, world: &Mutex<World>, base: &str) {
    let mut out = s.try_clone().unwrap();
    let mut r = BufReader::new(s);
    while let Some(req) = read_req(&mut r) {
        let Some(a) = world.lock().unwrap().answer(&req, base) else {
            return;
        };
        let mut h = format!("HTTP/1.1 {} X\r\n", a.status);
        if a.status != 204 {
            h += &format!("Content-Length: {}\r\n", a.body.len());
        }
        for (k, v) in &a.head {
            h += &format!("{k}: {v}\r\n");
        }
        h += "\r\n";
        let body = &a.body[..a.cut.unwrap_or(a.body.len())];
        if out.write_all(h.as_bytes()).is_err() || out.write_all(body).is_err() || a.cut.is_some() {
            return;
        }
    }
}

impl Fake {
    fn new() -> Self {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let world = Arc::new(Mutex::new(World {
            token: "t1".into(),
            ..World::default()
        }));
        let (w, b) = (world.clone(), base.clone());
        std::thread::spawn(move || {
            for s in l.incoming().map_while(Result::ok) {
                let (w, b) = (w.clone(), b.clone());
                std::thread::spawn(move || serve(s, &w, &b));
            }
        });
        Fake { world, base }
    }

    fn w(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap()
    }

    fn urls(&self) -> Urls {
        Urls {
            auth: format!("{}/auth", self.base),
            token: format!("{}/token", self.base),
            api: self.base.clone(),
        }
    }

    fn session(&self, cancel: &Arc<AtomicBool>) -> Session {
        Session::new(self.urls(), client(), "guardar".into(), cancel.clone())
            .with_wait(Duration::from_millis(2))
    }

    fn folder(&self) -> DriveFolder {
        DriveFolder::new(self.session(&Arc::default()), ID).unwrap()
    }

    /// Nomes guardados numa subpasta.
    fn names(&self, dir: &str) -> Vec<String> {
        self.w()
            .items
            .iter()
            .filter(|i| !i.mime.ends_with("folder") && i.props["mailflow_dir"] == dir)
            .map(|i| i.name.clone())
            .collect()
    }
}

fn client() -> Client {
    Client::from_google_file(
        r#"{"installed":{"client_id":"1-a.apps.googleusercontent.com","client_secret":"s"}}"#,
    )
    .unwrap()
}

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

impl Env {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!("mailflow-drive-{}", uuid::Uuid::new_v4()));
        let root = base.join("perfil");
        fs::create_dir_all(root.join("database")).unwrap();
        let mut store = Store::open(&root.join("database/mailflow.sqlite3")).unwrap();
        let server = |h: &str| ServerConfig {
            host: h.into(),
            port: 993,
            security: Security::Tls,
            username: "u@example.org".into(),
            trust: TlsTrust::Platform,
        };
        store
            .mail_account_insert(&MailAccount {
                id: ACC.into(),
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
            })
            .unwrap();
        store
            .backup_target_set(ID, TargetKind::GoogleDrive, "teste@example.org")
            .unwrap();
        Env {
            store: Mutex::new(store),
            key: BackupKey::generate(),
            clock: std::cell::Cell::new(1_800_000_000),
            base,
        }
    }

    fn root(&self) -> PathBuf {
        self.base.join("perfil")
    }
    fn work(&self) -> PathBuf {
        self.root().join("backups").join("tmp")
    }

    fn mail(&self, body: &str) {
        self.store
            .lock()
            .unwrap()
            .eml_persist(&self.root(), ACC, &mut body.as_bytes(), &no_faults)
            .unwrap();
    }

    fn create(&self, f: &Fake) {
        create(&f.folder(), &self.work(), ID, 1_800_000_000).unwrap();
    }

    fn run(&self, d: &dyn Destination) -> Res<RunReport> {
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
            &AtomicBool::new(false),
            &mut |_| {},
        )
    }

    fn verify(&self, d: &dyn Destination, snapshot: &str) -> Res<VerifyReport> {
        let no = AtomicBool::new(false);
        verify(d, &self.key, ID, snapshot, &no, &mut |_| {})
    }

    fn restore(&self, d: &dyn Destination, snapshot: &str, name: &str) -> Res<RestoreReport> {
        let no = AtomicBool::new(false);
        let to = self.base.join(name);
        restore(d, &self.key, ID, snapshot, &to, &no, &mut |_| {})
    }
}

fn mails(root: &Path) -> HashMap<PathBuf, Vec<u8>> {
    fn walk(base: &Path, d: &Path, out: &mut HashMap<PathBuf, Vec<u8>>) {
        for e in fs::read_dir(d).unwrap().map(Result::unwrap) {
            if e.path().is_dir() {
                walk(base, &e.path(), out);
            } else {
                let rel = e.path().strip_prefix(base).unwrap().to_path_buf();
                out.insert(rel, fs::read(e.path()).unwrap());
            }
        }
    }
    let mut out = HashMap::new();
    walk(root, &root.join("accounts"), &mut out);
    out
}

/// Conteúdo que não comprime, para o pacote passar de uma parte.
fn noise(bytes: usize) -> String {
    let mut out = String::with_capacity(bytes + 64);
    let mut h = Sha256::digest(b"semente");
    while out.len() < bytes {
        h = Sha256::digest(h);
        out += &hex(&h);
    }
    out
}

fn temp(bytes: &[u8]) -> PathBuf {
    let p = std::env::temp_dir().join(format!("mailflow-drive-{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&p, bytes).unwrap();
    p
}

#[test]
fn round_trip_is_identical_and_incremental() {
    let (f, env) = (Fake::new(), Env::new());
    for i in 0..20 {
        env.mail(&format!("Subject: m{i}\r\n\r\ncorpo {i}\r\n"));
    }
    env.create(&f);
    let first = env.run(&f.folder()).unwrap();
    assert_eq!((first.messages, first.added, first.problems), (20, 20, 0));
    env.mail("Subject: nova\r\n\r\nnova\r\n");
    let second = env.run(&f.folder()).unwrap();
    assert_eq!((second.added, second.rebuilt), (1, 0));
    assert_eq!(f.names("packs").len(), 2);

    let d = f.folder();
    assert_eq!(snapshots(&d).unwrap()[0].name, second.snapshot);
    let v = env.verify(&d, &second.snapshot).unwrap();
    assert_eq!((v.messages, v.damaged_messages), (21, 0));
    // Outro computador: acha o backup só pela conta.
    let cancel = Arc::default();
    let found = mailflow_drive::find_backups(&|| f.session(&cancel)).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].backup_id, ID);
    let r = env.restore(&d, &second.snapshot, "volta").unwrap();
    assert_eq!((r.messages, r.missing), (21, 0));
    assert_eq!(mails(&env.base.join("volta")), mails(&env.root()));

    // Nada legível no Drive além do marcador e do aviso.
    for i in &f.w().items {
        if !matches!(i.name.as_str(), "backup.json" | "LEIA-ME.txt") {
            assert!(!i.data.windows(5).any(|w| w == b"corpo"), "{}", i.name);
        }
    }
}

#[test]
fn upload_survives_every_kind_of_failure() {
    let f = Fake::new();
    let data = noise(20 * 1024 * 1024).into_bytes();
    let p = temp(&data);
    for (n, plan) in [
        vec![Up::Cut],
        vec![Up::Busy, Up::Cut, Up::Busy],
        // Última parte guardada, resposta perdida: não pode duplicar.
        vec![Up::Mute, Up::Mute, Up::Mute],
        vec![Up::Cut, Up::Lost],
    ]
    .into_iter()
    .enumerate()
    {
        f.w().uploads = plan.into();
        let d = f.folder();
        d.put(&format!("packs/p{n}.age"), &p).unwrap();
        assert!(f.w().uploads.is_empty());
        let w = f.w();
        let mine: Vec<&Item> = w
            .items
            .iter()
            .filter(|i| i.name == format!("p{n}.age"))
            .collect();
        assert_eq!(mine.len(), 1);
        assert!(mine[0].data == data);
    }
    fs::remove_file(p).unwrap();
}

#[test]
fn corrupted_upload_is_refused_and_removed() {
    let f = Fake::new();
    let p = temp(b"conteudo");
    for no_hash in [false, true] {
        f.w().no_hash = no_hash;
        f.w().uploads = [Up::Corrupt].into();
        assert!(f.folder().put("packs/x.age", &p).is_err());
        assert!(f.names("packs").is_empty());
        f.folder().put("packs/x.age", &p).unwrap();
        f.folder().remove("packs/x.age").unwrap();
        assert!(f.names("packs").is_empty());
    }
    fs::remove_file(p).unwrap();
}

#[test]
fn reads_resume_after_a_cut() {
    let f = Fake::new();
    let data = noise(300_000).into_bytes();
    let p = temp(&data);
    let d = f.folder();
    d.put("packs/x.age", &p).unwrap();
    f.w().cut_reads = 3;
    let mut got = Vec::new();
    d.open("packs/x.age")
        .unwrap()
        .read_to_end(&mut got)
        .unwrap();
    assert!(got == data);
    assert_eq!(f.w().cut_reads, 0);
    fs::remove_file(p).unwrap();
}

#[test]
fn expired_access_is_renewed_and_lost_access_asks_for_login() {
    let (f, env) = (Fake::new(), Env::new());
    env.mail("Subject: a\r\n\r\na\r\n");
    env.create(&f);
    let d = f.folder();
    env.run(&d).unwrap();
    f.w().token = "t2".into();
    env.mail("Subject: b\r\n\r\nb\r\n");
    let r = env.run(&d).unwrap();
    assert_eq!(r.messages, 2);

    f.w().revoked = true;
    assert_eq!(env.run(&f.folder()).unwrap_err().code(), "sign_in");
    f.w().revoked = false;
    f.w().disabled = true;
    assert_eq!(env.run(&f.folder()).unwrap_err().code(), "api_disabled");
}

#[test]
fn full_drive_and_no_network_keep_the_previous_backup() {
    let (f, env) = (Fake::new(), Env::new());
    env.mail("Subject: a\r\n\r\na\r\n");
    env.create(&f);
    let good = env.run(&f.folder()).unwrap().snapshot;
    env.mail("Subject: b\r\n\r\nb\r\n");
    // Pacote, banco, assinatura e manifesto.
    for n in 0..4 {
        f.w().uploads = std::iter::repeat_n(Up::Cut, 0).collect();
        let mut plan: VecDeque<Up> = VecDeque::new();
        // `Mute` numa parte única é um envio que deu certo.
        plan.extend(std::iter::repeat_n(Up::Mute, n));
        plan.push_back(Up::Quota);
        f.w().uploads = plan;
        let e = env.run(&f.folder());
        // O pacote já enviado é aproveitado: na última volta sobra uma gravação.
        if n < 3 {
            assert_eq!(e.unwrap_err().code(), "no_space", "gravação {n}");
            assert_eq!(snapshots(&f.folder()).unwrap().len(), 1);
        }
        f.w().uploads.clear();
        assert_eq!(env.verify(&f.folder(), &good).unwrap().damaged_messages, 0);
    }
    f.w().down = true;
    assert_eq!(env.run(&f.folder()).unwrap_err().code(), "offline");
    // Sem rede, conferir e restaurar param com o motivo certo, sem acusar dano.
    assert_eq!(
        env.verify(&f.folder(), &good).unwrap_err().code(),
        "offline"
    );
    f.w().down = false;
    f.w().uploads.clear();
    let r = env.run(&f.folder()).unwrap();
    assert_eq!((r.messages, r.problems), (2, 0));
    assert_eq!(
        env.restore(&f.folder(), &r.snapshot, "fim")
            .unwrap()
            .messages,
        2
    );
}

/// A rede cai no meio de um pacote: nunca vira "mensagem danificada".
#[test]
fn network_loss_while_reading_is_not_damage() {
    let (f, env) = (Fake::new(), Env::new());
    env.mail(&format!("Subject: g\r\n\r\n{}", noise(200_000)));
    env.create(&f);
    let s = env.run(&f.folder()).unwrap().snapshot;
    let d = f.folder();
    f.w().cut_reads = 1_000;
    assert_eq!(env.verify(&d, &s).unwrap_err().code(), "offline");
    assert_eq!(env.restore(&d, &s, "nao").unwrap_err().code(), "offline");
    assert!(!env.base.join("nao").exists());
    f.w().cut_reads = 0;
    assert_eq!(env.verify(&d, &s).unwrap().damaged_messages, 0);
}

#[test]
fn deleted_backup_is_not_recreated_in_silence() {
    let (f, env) = (Fake::new(), Env::new());
    env.mail("Subject: a\r\n\r\na\r\n");
    env.create(&f);
    env.run(&f.folder()).unwrap();
    f.w().items.clear();
    assert_eq!(env.run(&f.folder()).unwrap_err().code(), "destination");
    assert!(f.w().items.is_empty());
    let cancel = Arc::default();
    let none = mailflow_drive::find_backups(&|| f.session(&cancel)).unwrap_err();
    assert_eq!(none.code(), "not_found");
}

#[test]
fn a_lost_pack_is_sent_again() {
    let (f, env) = (Fake::new(), Env::new());
    env.mail("Subject: a\r\n\r\na\r\n");
    env.create(&f);
    env.run(&f.folder()).unwrap();
    f.w().items.retain(|i| i.props["mailflow_dir"] != "packs");
    let r = env.run(&f.folder()).unwrap();
    assert_eq!((r.rebuilt, r.added, r.messages), (1, 1, 1));
    assert_eq!(
        env.verify(&f.folder(), &r.snapshot)
            .unwrap()
            .damaged_messages,
        0
    );
}

#[test]
fn cancel_stops_even_while_waiting() {
    let f = Fake::new();
    let p = temp(b"x");
    f.w().down = true;
    let cancel = Arc::new(AtomicBool::new(false));
    let s = f.session(&cancel).with_wait(Duration::from_secs(20));
    let d = DriveFolder::new(s, ID).unwrap();
    let c = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        c.store(true, Ordering::SeqCst);
    });
    let t = std::time::Instant::now();
    let e = d.put("packs/x.age", &p).unwrap_err();
    assert_eq!(Fault::of(&e), Some(Fault::Cancelled));
    assert!(t.elapsed() < Duration::from_secs(5));
    fs::remove_file(p).unwrap();
}

fn get(url: &str) -> io::Result<String> {
    let rest = url.strip_prefix("http://").unwrap();
    let (host, path) = rest.split_once('/').unwrap();
    let mut s = TcpStream::connect(host)?;
    write!(s, "GET /{path} HTTP/1.1\r\nHost: {host}\r\n\r\n")?;
    let mut out = String::new();
    s.read_to_string(&mut out)?;
    Ok(out)
}

#[test]
fn login_hears_only_the_answer_it_asked_for() {
    const DRIVE: &str = "https://www.googleapis.com/auth/drive.file";
    let f = Fake::new();
    let no = AtomicBool::new(false);
    for (scope, code, want) in [
        (format!("openid {DRIVE}"), "4%2Fcodigo", None),
        ("openid".into(), "4%2Fcodigo", Some(LoginError::Denied)),
        (DRIVE.into(), "outro", Some(LoginError::Rejected)),
    ] {
        let (login, url) = Login::begin(f.urls(), client()).unwrap();
        let q = pairs(url.split_once('?').unwrap().1);
        assert_eq!(q["scope"], DRIVE);
        assert_eq!(q["code_challenge_method"], "S256");
        let back = q["redirect_uri"].clone();
        assert!(back.starts_with("http://127.0.0.1:"));
        f.w().challenge = Some(q["code_challenge"].clone());
        f.w().scope = Some(scope);
        let (state, b, c) = (q["state"].clone(), back.clone(), code.to_string());
        let browser = std::thread::spawn(move || {
            // Outra página tentando se passar pela volta do Google.
            assert!(get(&format!("{b}/?state=x&code=mau"))?.contains(" 404 "));
            assert!(get(&format!("{b}/favicon.ico"))?.contains(" 404 "));
            get(&format!("{b}/?state={state}&code={c}"))
        });
        let r = login.finish(&no, Duration::from_secs(20));
        assert!(browser.join().unwrap().unwrap().contains(" 200 "));
        match want {
            None => assert_eq!(r.ok().unwrap().refresh, "guardar"),
            Some(e) => assert_eq!(r.err().unwrap(), e),
        }
        // A escuta fecha junto com o login.
        assert!(get(&format!("{back}/")).is_err());
    }
    let (login, _) = Login::begin(f.urls(), client()).unwrap();
    assert_eq!(
        login.finish(&no, Duration::ZERO).err(),
        Some(LoginError::Timeout)
    );
    let (login, _) = Login::begin(f.urls(), client()).unwrap();
    assert_eq!(
        login
            .finish(&AtomicBool::new(true), Duration::from_secs(5))
            .err(),
        Some(LoginError::Cancelled)
    );
}

/// Fala com o Google de verdade, com uma credencial inventada: prova o TLS,
/// os endereços e a leitura da recusa. Não envia nenhum dado do usuário.
#[test]
#[ignore = "usa a internet"]
fn google_refuses_an_unknown_credential() {
    let s = Session::new(
        Urls::default(),
        client(),
        "inventado".into(),
        Arc::default(),
    );
    let e = s.about().unwrap_err();
    assert_eq!(Fault::of(&e), Some(Fault::SignIn));
}

/// Dois dispositivos trocando pastas e uma mensagem pela mesma conta. A
/// sincronização e o backup convivem no Drive sem se confundir.
#[test]
fn devices_sync_through_drive() {
    struct NoSecrets;
    impl mailflow_engine::Secrets for NoSecrets {
        fn password(&self, _: &str) -> Result<String, mailflow_engine::EngineError> {
            Err(mailflow_engine::EngineError::MissingSecret)
        }
    }
    const SYNC: &str = "0a1b2c3d-4444-4444-8444-444444444444";
    let f = Fake::new();
    let owner = Env::new();
    owner.create(&f);
    let place =
        || DriveFolder::named(f.session(&Arc::default()), SYNC, mailflow_sync::FOLDER).unwrap();
    let key = BackupKey::generate();
    mailflow_sync::create(&place(), &owner.base.join("tmp"), &key, SYNC, 1).unwrap();
    mailflow_sync::check_key(&place(), &key, SYNC).unwrap();

    let ids = find_ids(&f.session(&Arc::default())).unwrap();
    assert_eq!(ids.len(), 2);
    assert_eq!(
        mailflow_drive::find_backups(&|| f.session(&Arc::default()))
            .unwrap()
            .len(),
        1,
        "sincronização não é backup"
    );

    let device = |first: bool| {
        let base = owner.base.join(if first { "a" } else { "b" });
        fs::create_dir_all(base.join("database")).unwrap();
        let mut s = Store::open(&base.join("database/mailflow.sqlite3")).unwrap();
        s.sync_setup(&mailflow_storage::sync::NewSync {
            sync_id: SYNC,
            kind: mailflow_storage::sync::SyncKind::GoogleDrive,
            path: "teste@example.org",
            content: true,
            name: "x",
            platform: "teste",
            first,
        })
        .unwrap();
        let store = Arc::new(Mutex::new(s));
        let engine =
            mailflow_engine::Engine::new(Arc::clone(&store), base.clone(), Arc::new(NoSecrets));
        (base, store, engine)
    };
    let round = |d: &(PathBuf, Arc<Mutex<Store>>, mailflow_engine::Engine)| {
        mailflow_sync::run(
            &mailflow_sync::Job {
                engine: &d.2,
                store: &d.1,
                root: &d.0,
                work: &d.0.join("tmp"),
                now: 1,
            },
            &place(),
            &key,
            &AtomicBool::new(false),
        )
        .unwrap()
    };
    let (a, b) = (device(true), device(false));
    a.1.lock().unwrap().folder_create("Clientes", None).unwrap();
    let raw = "Message-ID: <i1@x>\r\nFrom: ana@example.org\r\nSubject: Oi\r\n\r\ncorpo\r\n";
    {
        let mut db = a.1.lock().unwrap();
        let acc = db.local_account_ensure("").unwrap();
        let id = db
            .eml_persist(&a.0, &acc, &mut raw.as_bytes(), &no_faults)
            .unwrap()
            .id;
        let row = mailflow_storage::mail::SummaryRow {
            message_id: Some("i1@x".into()),
            ..Default::default()
        };
        db.import_record(&id, &acc, &row, "Arquivos", false, None)
            .unwrap();
    }
    assert_eq!(round(&a).messages_out, 1);
    let got = round(&b);
    assert_eq!((got.messages_in, got.unread), (1, 0));
    let folders = b.1.lock().unwrap().folders_list().unwrap();
    assert!(folders.iter().any(|f| f.name == "Clientes"));
    assert_eq!(
        round(&a).sent + round(&b).sent,
        0,
        "sem mudança, nada é enviado"
    );
}
