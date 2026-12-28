//! Engine contra servidores reais locais: GreenMail (tests/greenmail/compose.yaml)
//! e um SMTP falso com TLS para as falhas ambíguas. Ignorados por padrão.
//!
//! cargo test -p mailflow-engine --test greenmail -- --ignored --test-threads=1

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mailflow_core::account::*;
use mailflow_engine::{Engine, EngineError, OutgoingDraft, Secrets, SyncReport};
use mailflow_mail::imap::{Flags, ImapSession};
use mailflow_mail::smtp::{Envelope, SendOutcome};
use mailflow_mail::{smtp, tls};
use mailflow_storage::Store;
use mailflow_storage::mail::{OutgoingState, SentCopyState};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// IP direto: no Windows, `localhost` tenta IPv6 antes e gasta 2 s por conexão.
const HOST: &str = "127.0.0.1";
const SENDER: &str = "teste@example.org";
const SENDER_PASS: &str = "senha-teste";

// ---------- apoio ----------

struct MapSecrets(Mutex<HashMap<String, String>>);

impl Secrets for MapSecrets {
    fn password(&self, id: &str) -> Result<String, EngineError> {
        self.0
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or(EngineError::MissingSecret)
    }
}

struct Ctx {
    engine: Engine,
    secrets: Arc<MapSecrets>,
    root: PathBuf,
}

impl Drop for Ctx {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn find(text: &str, limit: u32) -> mailflow_core::SearchQuery {
    mailflow_core::SearchQuery {
        text: text.into(),
        limit,
        ..Default::default()
    }
}

fn nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos()
}

fn now() -> i64 {
    (nanos() / 1_000_000_000) as i64
}

fn ctx() -> Ctx {
    // UUID, não o relógio: testes em paralelo começam no mesmo instante.
    let root = std::env::temp_dir().join(format!("mf-engine-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(root.join("database")).unwrap();
    let store = Store::open(&db_path(&root)).unwrap();
    let secrets = Arc::new(MapSecrets(Mutex::new(HashMap::new())));
    Ctx {
        engine: Engine::new(Arc::new(Mutex::new(store)), root.clone(), secrets.clone()),
        secrets,
        root,
    }
}

fn db_path(root: &Path) -> PathBuf {
    root.join("database").join("mailflow.sqlite3")
}

async fn pin(port: u16) -> TlsTrust {
    TlsTrust::Pinned {
        sha256: tls::probe_fingerprint(HOST, port)
            .await
            .expect("GreenMail no ar?"),
    }
}

/// `MAILFLOW_TESTE_DESLOCA=1000` usa um GreenMail nas portas 4xxx.
fn port(base: u16) -> u16 {
    let shift = std::env::var("MAILFLOW_TESTE_DESLOCA");
    base + shift.map_or(0, |s| s.parse::<u16>().unwrap())
}

async fn settings(user: &str, proto: IncomingProtocol, sent_copy: SentCopy) -> AccountSettings {
    let incoming = match proto {
        IncomingProtocol::Imap => port(3993),
        IncomingProtocol::Pop3 => port(3995),
    };
    AccountSettings {
        display_name: "Teste".into(),
        email: user.into(),
        incoming_protocol: proto,
        incoming: ServerConfig {
            host: HOST.into(),
            port: incoming,
            security: Security::Tls,
            username: user.into(),
            trust: pin(incoming).await,
        },
        smtp: ServerConfig {
            host: HOST.into(),
            port: port(3465),
            security: Security::Tls,
            username: user.into(),
            trust: pin(port(3465)).await,
        },
        sent_copy,
        signature: String::new(),
        signature_html: String::new(),
    }
}

impl Ctx {
    async fn account(
        &self,
        user: &str,
        pass: &str,
        proto: IncomingProtocol,
        copy: SentCopy,
    ) -> String {
        let a = self
            .engine
            .create_account(&settings(user, proto, copy).await, now())
            .unwrap();
        self.secrets
            .0
            .lock()
            .unwrap()
            .insert(a.id.clone(), pass.into());
        a.id
    }

    async fn sync(&self, id: &str) -> SyncReport {
        self.engine.sync_account(id, &|_| {}).await.unwrap()
    }

    fn eml_count(&self) -> u64 {
        let c = rusqlite::Connection::open(db_path(&self.root)).unwrap();
        c.query_row(
            "SELECT count(*) FROM eml_objects WHERE availability = 'complete'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap() as u64
    }

    fn sql(&self, q: &str) {
        rusqlite::Connection::open(db_path(&self.root))
            .unwrap()
            .execute_batch(q)
            .unwrap();
    }
}

/// Destinatário novo: o GreenMail cria a caixa ao receber (senha = endereço).
fn fresh_user(tag: &str) -> String {
    format!("{tag}-{}@example.org", uuid::Uuid::new_v4().simple())
}

async fn send_raw(to: &str, subject: &str) {
    let cfg = settings(SENDER, IncomingProtocol::Imap, SentCopy::None)
        .await
        .smtp;
    let raw = format!(
        "From: {SENDER}\r\nTo: {to}\r\nSubject: {subject}\r\nMessage-ID: <{subject}@example.org>\r\n\r\ncorpo\r\n"
    );
    let env = Envelope {
        from: SENDER.into(),
        to: vec![to.into()],
    };
    assert_eq!(
        smtp::send(&cfg, SENDER_PASS, &env, raw.as_bytes()).await,
        SendOutcome::Accepted
    );
}

/// Sessão IMAP crua para preparar cenários (CREATE/DELETE não existem no cliente do app).
async fn raw_imap(
    user: &str,
    pass: &str,
) -> async_imap::Session<tokio_rustls::client::TlsStream<tokio::net::TcpStream>> {
    let stream = tls::connect(HOST, port(3993), &pin(port(3993)).await)
        .await
        .unwrap();
    let mut c = async_imap::Client::new(stream);
    c.read_response().await.unwrap();
    c.login(user, pass).await.map_err(|(e, _)| e).unwrap()
}

/// Sincroniza até chegarem `n` mensagens novas (a entrega no GreenMail é assíncrona).
async fn sync_until(c: &Ctx, id: &str, n: u32) -> SyncReport {
    let mut total = SyncReport::default();
    for _ in 0..50 {
        let r = c.sync(id).await;
        total.downloaded += r.downloaded;
        total.deduplicated += r.deduplicated;
        total.new_locations += r.new_locations;
        total.uidvalidity_resets += r.uidvalidity_resets;
        total.mailboxes_synced = r.mailboxes_synced;
        if total.new_locations >= n {
            return total;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("só chegaram {} de {n}", total.new_locations);
}

// ---------- IMAP ----------

#[tokio::test]
#[ignore]
async fn imap_sync_twice_never_duplicates() {
    let c = ctx();
    let user = fresh_user("imap");
    for i in 0..3 {
        send_raw(&user, &format!("m{i}-{}", nanos())).await;
    }
    let id = c
        .account(&user, &user, IncomingProtocol::Imap, SentCopy::None)
        .await;
    let first = sync_until(&c, &id, 3).await;
    assert_eq!((first.downloaded, first.new_locations), (3, 3));
    assert_eq!(c.eml_count(), 3);

    let again = c.sync(&id).await;
    assert_eq!(
        (
            again.downloaded,
            again.deduplicated,
            again.new_locations,
            again.gone
        ),
        (0, 0, 0, 0)
    );
    assert_eq!(c.eml_count(), 3);

    // Mensagens continuam não lidas no servidor.
    let mut s = ImapSession::connect(
        &settings(&user, IncomingProtocol::Imap, SentCopy::None)
            .await
            .incoming,
        &user,
    )
    .await
    .unwrap();
    s.examine("INBOX").await.unwrap();
    let uids = s.uids_from(1).await.unwrap();
    assert!(
        s.fetch_meta(&uids, false)
            .await
            .unwrap()
            .iter()
            .all(|m| !m.flags.has(Flags::SEEN))
    );
    s.logout().await;
}

/// Só as pastas que mudaram são abertas, e nada se perde: mensagem nova,
/// removida, trocada e localização que faltou registrar são percebidas.
#[tokio::test]
#[ignore]
async fn new_mail_is_announced_without_asking() {
    let c = ctx();
    let user = fresh_user("aviso");
    send_raw(&user, "antes").await;
    let id = c
        .account(&user, &user, IncomingProtocol::Imap, SentCopy::None)
        .await;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let (engine, wid) = (c.engine.clone(), id.clone());
    let task = tokio::spawn(async move {
        engine
            .watch_inbox(&wid, &move || {
                let _ = tx.send(());
            })
            .await
    });
    let wait = Duration::from_secs(10);
    // Um aviso ao conectar, para o que chegou enquanto ninguém ouvia.
    tokio::time::timeout(wait, rx.recv()).await.unwrap();
    for n in 0..2 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        while rx.try_recv().is_ok() {}
        send_raw(&user, &format!("nova {n}")).await;
        tokio::time::timeout(wait, rx.recv()).await.expect("aviso");
    }
    task.abort();
    // Conta sem IDLE (POP3) responde que não há o que ouvir.
    let pop = c
        .account(&user, &user, IncomingProtocol::Pop3, SentCopy::None)
        .await;
    assert!(!c.engine.watch_inbox(&pop, &|| ()).await.unwrap());
}

#[tokio::test]
#[ignore]
async fn sync_opens_only_changed_mailboxes() {
    let c = ctx();
    let user = fresh_user("delta");
    send_raw(&user, &format!("a-{}", nanos())).await;
    let id = c
        .account(&user, &user, IncomingProtocol::Imap, SentCopy::None)
        .await;
    sync_until(&c, &id, 1).await;
    let mut raw = raw_imap(&user, &user).await;
    let msg = |n: u32| {
        format!(
            "From: {SENDER}\r\nSubject: p{n}-{}\r\n\r\nx{n}\r\n",
            nanos()
        )
    };
    for name in ["Um", "Dois"] {
        raw.create(name).await.unwrap();
        for n in 0..3 {
            raw.append(name, None, None, msg(n).as_bytes())
                .await
                .unwrap();
        }
    }
    let first = c.sync(&id).await;
    assert_eq!(first.new_locations, 6, "{first:?}");

    let idle = c.sync(&id).await;
    assert_eq!((idle.mailboxes_synced, idle.new_locations), (0, 0));
    assert!(idle.mailboxes_unchanged >= 3, "{idle:?}");

    // Nova em "Um": só ela é aberta.
    raw.append("Um", None, None, msg(9).as_bytes())
        .await
        .unwrap();
    let r = c.sync(&id).await;
    assert_eq!(
        (r.mailboxes_synced, r.downloaded, r.gone),
        (1, 1, 0),
        "{r:?}"
    );

    // Sai uma e entra outra: a contagem não muda, mas as duas são percebidas.
    raw.select("Dois").await.unwrap();
    raw.run_command_and_check_ok("STORE 1 +FLAGS (\\Deleted)")
        .await
        .unwrap();
    raw.run_command_and_check_ok("EXPUNGE").await.unwrap();
    raw.append("Dois", None, None, msg(8).as_bytes())
        .await
        .unwrap();
    let r = c.sync(&id).await;
    assert_eq!(
        (r.mailboxes_synced, r.downloaded, r.gone),
        (1, 1, 1),
        "{r:?}"
    );
    // Só remoção.
    raw.run_command_and_check_ok("STORE 1 +FLAGS (\\Deleted)")
        .await
        .unwrap();
    raw.run_command_and_check_ok("EXPUNGE").await.unwrap();
    let r = c.sync(&id).await;
    assert_eq!(
        (r.mailboxes_synced, r.downloaded, r.gone),
        (1, 0, 1),
        "{r:?}"
    );

    // Queda antes de registrar uma localização: a contagem não fecha e ela volta.
    c.sql("DELETE FROM message_locations WHERE mailbox_id = (SELECT id FROM mailboxes WHERE name = 'Um') AND uid = (SELECT min(uid) FROM message_locations WHERE mailbox_id = (SELECT id FROM mailboxes WHERE name = 'Um'));");
    let r = c.sync(&id).await;
    assert_eq!((r.mailboxes_synced, r.new_locations), (1, 1), "{r:?}");
    assert_eq!(c.sync(&id).await.mailboxes_synced, 0);
    let _ = raw.logout().await;
}

#[tokio::test]
#[ignore]
async fn crash_between_eml_and_location_recovers_without_duplicate() {
    let c = ctx();
    let user = fresh_user("crash");
    send_raw(&user, &format!("c-{}", nanos())).await;
    let id = c
        .account(&user, &user, IncomingProtocol::Imap, SentCopy::None)
        .await;
    sync_until(&c, &id, 1).await;
    // Simula queda depois de gravar o .eml e antes de registrar a localização.
    c.sql("DELETE FROM message_locations;");
    let r = c.sync(&id).await;
    assert_eq!((r.downloaded, r.deduplicated, r.new_locations), (0, 1, 1));
    assert_eq!(c.eml_count(), 1);
}

#[tokio::test]
#[ignore]
async fn uidvalidity_change_redownloads_and_dedupes() {
    let c = ctx();
    let user = fresh_user("uidv");
    send_raw(&user, &format!("cria-{}", nanos())).await; // cria a caixa no GreenMail
    let id = c
        .account(&user, &user, IncomingProtocol::Imap, SentCopy::None)
        .await;
    sync_until(&c, &id, 1).await;

    let msg = format!("From: {SENDER}\r\nSubject: pasta-{}\r\n\r\nx\r\n", nanos());
    let mut raw = raw_imap(&user, &user).await;
    raw.create("Pasta").await.unwrap();
    raw.append("Pasta", None, None, msg.as_bytes())
        .await
        .unwrap();
    raw.logout().await.unwrap();
    let r1 = c.sync(&id).await;
    assert_eq!((r1.downloaded, r1.new_locations), (1, 1));

    // O servidor passa a informar outra UIDVALIDITY. O GreenMail reaproveita
    // o valor ao recriar a pasta no mesmo segundo, então o cenário é montado
    // deslocando a UIDVALIDITY guardada localmente (efeito idêntico para o engine).
    c.sql(
        "UPDATE message_locations SET uid_validity = uid_validity - 1
           WHERE mailbox_id = (SELECT id FROM mailboxes WHERE name = 'Pasta');
         UPDATE mailboxes SET uid_validity = uid_validity - 1 WHERE name = 'Pasta';",
    );

    let r2 = c.sync(&id).await;
    assert_eq!(r2.uidvalidity_resets, 1, "{r2:?}");
    assert_eq!(
        (r2.downloaded, r2.deduplicated, r2.new_locations),
        (0, 1, 1)
    );
    assert_eq!(r2.gone, 1, "localização antiga marcada como gone");
    assert_eq!(c.eml_count(), 2);
}

// ---------- POP3 ----------

#[tokio::test]
#[ignore]
async fn pop3_sync_twice_never_duplicates_or_deletes() {
    let c = ctx();
    let user = fresh_user("pop");
    send_raw(&user, &format!("p1-{}", nanos())).await;
    send_raw(&user, &format!("p2-{}", nanos())).await;
    let id = c
        .account(&user, &user, IncomingProtocol::Pop3, SentCopy::None)
        .await;
    let first = sync_until(&c, &id, 2).await;
    assert_eq!(first.downloaded, 2);
    let again = c.sync(&id).await;
    assert_eq!(
        (again.downloaded, again.new_locations, again.gone),
        (0, 0, 0)
    );
    assert_eq!(c.eml_count(), 2);
    // Aparecem nas conversas; lida é guardada só aqui e resiste a reindexar.
    use mailflow_core::ConversationAction as A;
    c.engine.index_account(&id, &|_| {}).unwrap();
    let (p1, hidden, unread) = conv(&c, "p1");
    assert_eq!((hidden, unread), (false, 1));
    let q = c.engine.queue_action(p1, A::Read, None, now()).unwrap();
    assert_eq!(q.batch, None);
    c.sync(&id).await;
    c.engine.index_account(&id, &|_| {}).unwrap();
    assert_eq!((conv(&c, "p1").2, conv(&c, "p2").2), (0, 1));
    c.engine.queue_action(p1, A::Unread, None, now()).unwrap();
    assert_eq!(conv(&c, "p1").2, 1);
    // Continuam no servidor.
    let cfg = settings(&user, IncomingProtocol::Pop3, SentCopy::None)
        .await
        .incoming;
    let mut p = mailflow_mail::pop3::Pop3Session::connect(&cfg, &user)
        .await
        .unwrap();
    assert_eq!(p.stat().await.unwrap().0, 2);
    p.quit().await;
}

// ---------- envio ----------

#[tokio::test]
#[ignore]
async fn queue_sends_once_and_appends_sent_copy() {
    let c = ctx();
    let to = fresh_user("dest");
    // O remetente precisa de uma pasta "Sent" (o GreenMail não tem SPECIAL-USE).
    let mut raw = raw_imap(SENDER, SENDER_PASS).await;
    let _ = raw.create("Sent").await;
    raw.logout().await.unwrap();

    let id = c
        .account(
            SENDER,
            SENDER_PASS,
            IncomingProtocol::Imap,
            SentCopy::Append,
        )
        .await;
    // Assinatura da conta: tem de ir no que é transmitido.
    let mut with_sig = settings(SENDER, IncomingProtocol::Imap, SentCopy::Append).await;
    with_sig.signature = "Remetente Teste\nCargo".into();
    with_sig.signature_html =
        r#"<p onclick="x()">Remetente <b>Teste</b></p><script>alert(1)</script>"#.into();
    c.engine.update_account(&id, &with_sig).unwrap();
    let subject = format!("envio-{}", nanos());
    let qid = c
        .engine
        .enqueue(
            &id,
            &OutgoingDraft {
                to: vec![to.clone()],
                subject: subject.clone(),
                text: "olá\n.\nfim".into(),
                cc: vec![],
                reply: None,
                attachments: vec![],
                calendar_reply: None,
                bcc: vec![],
            },
            now(),
        )
        .unwrap();
    let r = c.engine.process_queue(&id, now()).await.unwrap();
    assert_eq!(
        (r.accepted, r.failed, r.uncertain, r.sent_copy_failed),
        (1, 0, 0, 0)
    );
    let row = c.engine.outgoing(&id, 10).unwrap().remove(0);
    assert_eq!(row.id, qid);
    assert_eq!(row.state, OutgoingState::Accepted);
    assert_eq!(row.sent_copy, Some(SentCopyState::Done));
    // Nada mais a enviar: processar de novo não reenvia.
    assert_eq!(
        c.engine.process_queue(&id, now()).await.unwrap().accepted,
        0
    );

    // Chegou exatamente uma vez ao destinatário.
    let dest = c
        .account(&to, &to, IncomingProtocol::Imap, SentCopy::None)
        .await;
    let got = sync_until(&c, &dest, 1).await;
    assert_eq!(got.new_locations, 1);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(c.sync(&dest).await.new_locations, 0);
    // O que chegou ao destinatário traz a assinatura depois de "-- ".
    let rel: String = rusqlite::Connection::open(db_path(&c.root))
        .unwrap()
        .query_row(
            "SELECT e.rel_path FROM message_locations l JOIN mailboxes m ON m.id = l.mailbox_id
             JOIN eml_objects e ON e.id = l.eml_id WHERE m.account_id = ?1",
            [&dest],
            |r| r.get(0),
        )
        .unwrap();
    let raw = std::fs::read(c.root.join(rel)).unwrap();
    let text = mailflow_mail::mime::body_text(&raw, 64 * 1024);
    assert!(
        text.contains("fim\n\n-- \nRemetente Teste\nCargo"),
        "assinatura ausente"
    );
    // E a versão HTML traz a assinatura formatada, sem o conteúdo ativo.
    let raw_s = String::from_utf8_lossy(&raw);
    assert!(raw_s.contains("multipart/alternative"));
    let doc = mailflow_mail::html::original(&raw).document;
    assert!(doc.contains("<b>Teste</b>"), "assinatura HTML ausente");
    assert!(!raw_s.contains("alert(1)") && !raw_s.contains("onclick"));
}

// ---------- SMTP falso para falhas ambíguas ----------

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    DropAfterDot,
    DropBeforeData,
}

/// TLS de servidor com certificado próprio. Devolve também o sha256 dele.
fn fake_tls() -> (tokio_rustls::TlsAcceptor, String) {
    let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let cert = ck.cert.der().clone();
    let sha = tls::sha256_hex(&cert);
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(ck.signing_key.serialize_der().into());
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .unwrap();
    (tokio_rustls::TlsAcceptor::from(Arc::new(config)), sha)
}

/// Servidor SMTPS mínimo. Devolve (porta, sha256 do certificado, contador de conexões).
async fn fake_smtp(fault: Fault) -> (u16, String, Arc<AtomicU32>) {
    let (acceptor, sha) = fake_tls();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let conns = Arc::new(AtomicU32::new(0));
    let counter = conns.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            counter.fetch_add(1, Ordering::SeqCst);
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(tls) = acceptor.accept(tcp).await else {
                    return;
                };
                let mut s = BufReader::new(tls);
                let _ = s.get_mut().write_all(b"220 falso\r\n").await;
                let mut line = String::new();
                loop {
                    line.clear();
                    if s.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let cmd = line.trim_end().to_ascii_uppercase();
                    let reply: &[u8] = if cmd.starts_with("EHLO") {
                        b"250-falso\r\n250 AUTH PLAIN\r\n"
                    } else if cmd == "AUTH PLAIN" {
                        b"334 \r\n"
                    } else if cmd.starts_with("AUTH") || (!cmd.contains(' ') && cmd.len() > 8) {
                        b"235 ok\r\n"
                    } else if cmd.starts_with("MAIL") || cmd.starts_with("RCPT") {
                        b"250 ok\r\n"
                    } else if cmd == "DATA" {
                        if fault == Fault::DropBeforeData {
                            return;
                        }
                        let _ = s.get_mut().write_all(b"354 go\r\n").await;
                        loop {
                            line.clear();
                            if s.read_line(&mut line).await.unwrap_or(0) == 0 || line == ".\r\n" {
                                break;
                            }
                        }
                        // Fault::DropAfterDot: corpo recebido inteiro, conexão cai sem resposta.
                        return;
                    } else {
                        b"221 tchau\r\n"
                    };
                    let _ = s.get_mut().write_all(reply).await;
                }
            });
        }
    });
    (port, sha, conns)
}

/// IMAP mínimo no formato do Gmail: LIST-STATUS e X-GM-MSGID, com a mesma
/// mensagem em três pastas. Guarda os comandos recebidos (sem o LOGIN).
async fn fake_gmail() -> (u16, String, Arc<Mutex<Vec<String>>>) {
    fake_gmail_flags(Arc::default()).await
}

/// `marks` = (HIGHESTMODSEQ, mensagem lida); zero = sem CONDSTORE.
async fn fake_gmail_flags(
    marks: Arc<Mutex<(u64, bool)>>,
) -> (u16, String, Arc<Mutex<Vec<String>>>) {
    fake_imap(marks, "X-GM-EXT-1 LIST-EXTENDED LIST-STATUS SPECIAL-USE").await
}

async fn fake_imap(
    marks: Arc<Mutex<(u64, bool)>>,
    caps: &'static str,
) -> (u16, String, Arc<Mutex<Vec<String>>>) {
    const BODY: &str = "From: ana@x.org\r\nSubject: oi\r\n\r\ncorpo\r\n";
    let (acceptor, sha) = fake_tls();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let log = Arc::new(Mutex::new(Vec::new()));
    let seen = log.clone();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let Ok(tls) = acceptor.accept(tcp).await else {
                continue;
            };
            let mut s = BufReader::new(tls);
            let _ = s.get_mut().write_all(b"* OK Gimap ready\r\n").await;
            let mut line = String::new();
            loop {
                line.clear();
                if s.read_line(&mut line).await.unwrap_or(0) == 0 {
                    break;
                }
                let (tag, cmd) = line.trim_end().split_once(' ').unwrap();
                if !cmd.starts_with("LOGIN") {
                    seen.lock().unwrap().push(cmd.to_string());
                }
                let boxes = [
                    ("INBOX", ""),
                    ("Not&AO0-cias", ""),
                    ("[Gmail]/Todos os e-mails", " \\All"),
                ];
                let mut out = String::new();
                let (modseq, read) = *marks.lock().unwrap();
                let flags = if read { "\\Seen" } else { "" };
                let (cond, high) = if modseq > 0 {
                    (" CONDSTORE", format!(" HIGHESTMODSEQ {modseq}"))
                } else {
                    ("", String::new())
                };
                if cmd.starts_with("CAPABILITY") {
                    out = format!("* CAPABILITY IMAP4rev1 {caps}{cond}\r\n");
                } else if cmd.starts_with("LIST") {
                    for (name, attr) in boxes {
                        out += &format!("* LIST (\\HasNoChildren{attr}) \"/\" \"{name}\"\r\n");
                        // Como no Gmail: o resumo de "Todos os e-mails" não
                        // bate com a pasta aberta.
                        let total = if attr.is_empty() { 1 } else { 2 };
                        if cmd.contains("STATUS (") {
                            out += &format!(
                                "* STATUS \"{name}\" (MESSAGES {total} UIDNEXT 6 UIDVALIDITY 9{high})\r\n"
                            );
                        }
                    }
                } else if cmd.starts_with("EXAMINE") || cmd.starts_with("SELECT") {
                    out = "* FLAGS (\\Seen)\r\n* OK [UIDVALIDITY 9] ok\r\n* 1 EXISTS\r\n\
                           * 0 RECENT\r\n* OK [UIDNEXT 6] ok\r\n"
                        .into();
                } else if cmd.starts_with("UID SEARCH") {
                    out = "* SEARCH 5\r\n".into();
                } else if cmd.contains("BODY.PEEK") {
                    out = format!(
                        "* 1 FETCH (UID 5 FLAGS ({flags}) INTERNALDATE \"18-Dec-2026 10:00:00 +0000\" \
                         X-GM-MSGID 77 BODY[] {{{}}}\r\n{BODY})\r\n",
                        BODY.len()
                    );
                } else if cmd.starts_with("UID FETCH") {
                    out = format!(
                        "* 1 FETCH (UID 5 FLAGS ({flags}) RFC822.SIZE {} X-GM-MSGID 77)\r\n",
                        BODY.len()
                    );
                }
                out += &format!("{tag} OK feito\r\n");
                let _ = s.get_mut().write_all(out.as_bytes()).await;
            }
        }
    });
    (port, sha, log)
}

/// Gmail: sem novidade, a sincronização é 1 comando (mais a despedida) e
/// nenhuma pasta aberta. Ao reabrir o app, confere uma vez a pasta cujo
/// resumo não bate.
#[tokio::test]
#[ignore]
async fn gmail_idle_sync_asks_once_and_opens_nothing() {
    let c = ctx();
    let (port, sha, log) = fake_gmail().await;
    let mut s = settings(SENDER, IncomingProtocol::Imap, SentCopy::None).await;
    s.incoming.port = port;
    s.incoming.trust = TlsTrust::Pinned { sha256: sha };
    let a = c.engine.create_account(&s, now()).unwrap();
    c.secrets
        .0
        .lock()
        .unwrap()
        .insert(a.id.clone(), "qualquer".into());

    let first = c.sync(&a.id).await;
    assert_eq!(
        (first.mailboxes_synced, first.downloaded, first.linked),
        (3, 1, 2),
        "{first:?}"
    );
    log.lock().unwrap().clear();

    let idle = c.sync(&a.id).await;
    assert_eq!(
        (idle.mailboxes_synced, idle.mailboxes_unchanged, idle.gone),
        (0, 3, 0)
    );
    let cmds = log.lock().unwrap().clone();
    assert_eq!(cmds.len(), 2, "{cmds:?}");
    assert!(
        cmds[0].contains("RETURN (SPECIAL-USE STATUS") && cmds[1] == "LOGOUT",
        "{cmds:?}"
    );

    let store = Store::open(&db_path(&c.root)).unwrap();
    let reopened = Engine::new(
        Arc::new(Mutex::new(store)),
        c.root.clone(),
        c.secrets.clone(),
    );
    let r = reopened.sync_account(&a.id, &|_| {}).await.unwrap();
    assert_eq!((r.mailboxes_synced, r.mailboxes_unchanged), (1, 2), "{r:?}");
    assert_eq!(r.needless_open, vec![Some((1, 0))]);
    let r = reopened.sync_account(&a.id, &|_| {}).await.unwrap();
    assert_eq!((r.mailboxes_synced, r.mailboxes_unchanged), (0, 3), "{r:?}");
}

async fn queue_against_fake(fault: Fault) -> (Ctx, String, String, Arc<AtomicU32>) {
    let c = ctx();
    let (port, sha, conns) = fake_smtp(fault).await;
    let mut s = settings(SENDER, IncomingProtocol::Imap, SentCopy::None).await;
    s.smtp.port = port;
    s.smtp.host = "localhost".into();
    s.smtp.trust = TlsTrust::Pinned { sha256: sha };
    let a = c.engine.create_account(&s, now()).unwrap();
    c.secrets
        .0
        .lock()
        .unwrap()
        .insert(a.id.clone(), "qualquer".into());
    let qid = c
        .engine
        .enqueue(
            &a.id,
            &OutgoingDraft {
                to: vec!["x@example.org".into()],
                subject: "falha".into(),
                text: "x".into(),
                cc: vec![],
                reply: None,
                attachments: vec![],
                calendar_reply: None,
                bcc: vec![],
            },
            now(),
        )
        .unwrap();
    (c, a.id, qid, conns)
}

#[tokio::test]
#[ignore]
async fn drop_after_data_is_uncertain_and_never_resent() {
    let (c, id, qid, conns) = queue_against_fake(Fault::DropAfterDot).await;
    let r = c.engine.process_queue(&id, now()).await.unwrap();
    assert_eq!((r.accepted, r.uncertain, r.retry_later), (0, 1, 0));
    assert_eq!(conns.load(Ordering::SeqCst), 1);
    // Nem agora nem muito depois: incerto não volta sozinho.
    let later = now() + 30 * 86_400;
    let r = c.engine.process_queue(&id, later).await.unwrap();
    assert_eq!(r, Default::default());
    assert_eq!(conns.load(Ordering::SeqCst), 1);
    let row = c.engine.outgoing(&id, 10).unwrap().remove(0);
    assert_eq!(
        (row.id, row.state, row.attempts),
        (qid.clone(), OutgoingState::Uncertain, 1)
    );
    // Só a decisão explícita do usuário reenvia.
    c.engine.decide_outgoing(&qid, true).unwrap();
    c.engine.process_queue(&id, now()).await.unwrap();
    assert_eq!(conns.load(Ordering::SeqCst), 2);
}

#[tokio::test]
#[ignore]
async fn drop_before_data_retries_later_with_backoff() {
    let (c, id, _qid, conns) = queue_against_fake(Fault::DropBeforeData).await;
    let t0 = now();
    let r = c.engine.process_queue(&id, t0).await.unwrap();
    assert_eq!((r.retry_later, r.uncertain), (1, 0));
    // Antes da espera, nada acontece.
    c.engine.process_queue(&id, t0 + 1).await.unwrap();
    assert_eq!(conns.load(Ordering::SeqCst), 1);
    // Depois da espera, tenta de novo.
    let r = c.engine.process_queue(&id, t0 + 3600).await.unwrap();
    assert_eq!(r.retry_later, 1);
    assert_eq!(conns.load(Ordering::SeqCst), 2);
}

#[tokio::test]
#[ignore]
async fn wrong_password_is_recorded_as_auth_error() {
    let c = ctx();
    let id = c
        .account(
            SENDER,
            "senha-errada",
            IncomingProtocol::Imap,
            SentCopy::None,
        )
        .await;
    let err = c.engine.sync_account(&id, &|_| {}).await.unwrap_err();
    assert_eq!(err.code(), "auth");
    let c2 = rusqlite::Connection::open(db_path(&c.root)).unwrap();
    let last: Option<String> = c2
        .query_row(
            "SELECT last_error FROM mail_accounts WHERE id = ?1",
            [&id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(last.as_deref(), Some("auth"));
}

// ---------- conversas (Fase 3) ----------

#[tokio::test]
#[ignore]
async fn conversations_from_synced_mail_are_grouped_and_stable() {
    let c = ctx();
    let user = fresh_user("conv");
    let t = nanos();
    send_raw(&user, &format!("solo-{t}")).await;
    let id = c
        .account(&user, &user, IncomingProtocol::Imap, SentCopy::None)
        .await;
    sync_until(&c, &id, 1).await;

    let root = format!(
        "Message-ID: <root-{t}@x.org>\r\nFrom: Ana <ana@x.org>\r\nTo: {user}\r\nSubject: Projeto\r\n\
         Date: Mon, 1 Dec 2025 10:00:00 +0000\r\n\r\nprimeira mensagem palavrazeta\r\n"
    );
    let reply = format!(
        "Message-ID: <reply-{t}@x.org>\r\nIn-Reply-To: <root-{t}@x.org>\r\nReferences: <root-{t}@x.org>\r\n\
         From: {user}\r\nTo: ana@x.org\r\nSubject: Re: Projeto\r\nDate: Mon, 1 Dec 2025 11:00:00 +0000\r\n\r\n\
         resposta\r\n> primeira mensagem\r\n"
    );
    let mut raw = raw_imap(&user, &user).await;
    raw.append("INBOX", None, None, root.as_bytes())
        .await
        .unwrap();
    raw.append("INBOX", None, None, reply.as_bytes())
        .await
        .unwrap();
    let _ = raw.logout().await;
    sync_until(&c, &id, 2).await;

    let r = c.engine.index_account(&id, &|_| {}).unwrap();
    assert!(!r.synthetic_purged);
    assert_eq!((r.extracted, r.unreadable), (3, 0));
    assert_eq!((r.apply.conversations, r.apply.messages), (2, 3));
    assert_eq!(r.indexed, 3);

    let db = rusqlite::Connection::open(db_path(&c.root)).unwrap();
    let (title, participants, count, unread, preview): (String, String, i64, i64, String) = db
        .query_row(
            "SELECT title, participants, msg_count, unread, last_preview FROM conversations WHERE msg_count = 2",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .unwrap();
    assert_eq!(
        (title.as_str(), participants.as_str(), count),
        ("Projeto", "Ana", 2)
    );
    assert_eq!(unread, 1, "a resposta é minha; só a original está não lida");
    assert_eq!(preview, "resposta", "linhas citadas ficam fora da prévia");
    let hits: i64 = db
        .query_row(
            "SELECT count(*) FROM messages_fts WHERE messages_fts MATCH 'palavrazeta'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(hits, 1);

    // Rodar de novo não muda nada.
    let again = c.engine.index_account(&id, &|_| {}).unwrap();
    assert_eq!(
        (
            again.extracted,
            again.indexed,
            again.apply.conversations_created,
            again.apply.messages_added,
            again.apply.messages_removed,
            again.apply.conversations_removed
        ),
        (0, 0, 0, 0, 0, 0)
    );
    assert_eq!(c.eml_count(), 3);
}

/// Pastas do servidor como filtros: conversa só de Spam fica oculta da lista
/// padrão e aparece ao filtrar pela pasta. O GreenMail não anuncia SPECIAL-USE,
/// então o papel `junk` é marcado direto no banco depois da sincronização.
#[tokio::test]
#[ignore]
async fn spam_only_conversation_is_hidden_until_filtered() {
    let c = ctx();
    let user = fresh_user("boxes");
    let t = nanos();
    send_raw(&user, &format!("solo-{t}")).await;
    let id = c
        .account(&user, &user, IncomingProtocol::Imap, SentCopy::None)
        .await;
    sync_until(&c, &id, 1).await;
    let msg = |tag: &str, subject: &str| {
        format!(
            "Message-ID: <{tag}-{t}@x.org>\r\nFrom: Ana <ana@x.org>\r\nTo: {user}\r\nSubject: {subject}\r\n\
             Date: Mon, 1 Dec 2025 10:00:00 +0000\r\n\r\ncorpo palavrafiltro\r\n"
        )
    };
    let mut raw = raw_imap(&user, &user).await;
    raw.create("Lixo").await.unwrap();
    raw.create("Not&AO0-cias").await.unwrap();
    raw.append("INBOX", None, None, msg("a", "Normal").as_bytes())
        .await
        .unwrap();
    raw.append("Lixo", None, None, msg("b", "Promo").as_bytes())
        .await
        .unwrap();
    raw.append("Not&AO0-cias", None, None, msg("c", "Boletim").as_bytes())
        .await
        .unwrap();
    let _ = raw.logout().await;
    sync_until(&c, &id, 3).await;

    let db = rusqlite::Connection::open(db_path(&c.root)).unwrap();
    db.execute("UPDATE mailboxes SET role = 'junk' WHERE name = 'Lixo'", [])
        .unwrap();
    let r = c.engine.index_account(&id, &|_| {}).unwrap();
    assert_eq!(
        r.apply.conversations, 4,
        "a mensagem do Spam também vira conversa"
    );
    let hidden: String = db
        .query_row(
            "SELECT title FROM conversations WHERE hidden = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(hidden, "Promo");

    let store = Store::open(&db_path(&c.root)).unwrap();
    let titles = |mailbox_id: Option<i64>| -> Vec<String> {
        let mut v: Vec<String> = store
            .conversations_list(&mailflow_core::ConversationQuery {
                mailbox_id,
                limit: 50,
                ..Default::default()
            })
            .unwrap()
            .items
            .into_iter()
            .map(|c| c.title)
            .collect();
        v.sort();
        v
    };
    let visible = titles(None);
    assert_eq!(visible.len(), 3);
    assert!(!visible.iter().any(|t| t == "Promo"));
    let folders = store.server_folder_rows().unwrap();
    let junk = folders
        .iter()
        .find(|f| f.mailbox.role.as_deref() == Some("junk"))
        .expect("Spam com conversa aparece nos filtros");
    assert_eq!((junk.conversations, junk.unread), (1, 1));
    assert_eq!(titles(Some(junk.mailbox.id)), ["Promo"]);
    let label = folders
        .iter()
        .find(|f| f.mailbox.name == "Not&AO0-cias")
        .unwrap();
    assert_eq!(
        mailflow_mail::imap::mailbox_label(
            &label.mailbox.name,
            label.mailbox.delimiter.as_deref(),
            label.mailbox.role.as_deref()
        ),
        "Notícias"
    );
    assert_eq!(titles(Some(label.mailbox.id)), ["Boletim"]);
    let hits = store.search(&find("palavrafiltro", 10)).unwrap();
    assert_eq!(hits.items.len(), 2, "conversa oculta fica fora da busca");
    // Endereço (com pontuação) do remetente e do destinatário.
    for q in [
        "de:ana@x.org palavrafiltro".to_string(),
        format!("para:{user} palavrafiltro"),
    ] {
        assert_eq!(store.search(&find(&q, 10)).unwrap().items.len(), 2, "{q}");
    }
    let none = store
        .search(&find("para:ana@x.org palavrafiltro", 10))
        .unwrap();
    assert!(none.items.is_empty() && none.pending == 0);
}

/// Responder pelo compositor: a resposta leva In-Reply-To/References, a
/// citação e o anexo, chega ao remetente e fica na mesma conversa.
#[tokio::test]
#[ignore]
async fn reply_threads_quotes_and_attaches() {
    let c = ctx();
    let user = fresh_user("reply");
    let t = nanos();
    let subject = format!("pergunta-{t}");
    send_raw(&user, &subject).await;
    let id = c
        .account(&user, &user, IncomingProtocol::Imap, SentCopy::None)
        .await;
    sync_until(&c, &id, 1).await;

    let rel: String = rusqlite::Connection::open(db_path(&c.root))
        .unwrap()
        .query_row(
            "SELECT e.rel_path FROM message_locations l JOIN mailboxes m ON m.id = l.mailbox_id
             JOIN eml_objects e ON e.id = l.eml_id WHERE m.account_id = ?1",
            [&id],
            |r| r.get(0),
        )
        .unwrap();
    let original = std::fs::read(c.root.join(rel)).unwrap();
    let p = mailflow_mail::compose::prepare(&original, mailflow_mail::compose::Mode::Reply, &user)
        .unwrap();
    assert_eq!(p.to[0].email, SENDER);
    // Datas têm resolução de 1 s: a resposta precisa ser mais nova que a pergunta.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    c.engine
        .enqueue(
            &id,
            &OutgoingDraft {
                to: p.to.iter().map(|a| a.email.clone()).collect(),
                cc: vec![],
                subject: p.subject.clone(),
                text: "Minha resposta".into(),
                reply: Some(mailflow_engine::ReplyContext {
                    in_reply_to: p.in_reply_to.clone(),
                    references: p.references.clone(),
                    quote_text: p.quote_text.clone(),
                    quote_html: p.quote_html.clone(),
                }),
                attachments: vec![mailflow_mail::compose::OriginalAttachment {
                    name: "nota.txt".into(),
                    content_type: "text/plain".into(),
                    data: b"conteudo do anexo".to_vec(),
                }],
                calendar_reply: None,
                bcc: vec![],
            },
            now(),
        )
        .unwrap();
    let r = c.engine.process_queue(&id, now()).await.unwrap();
    assert_eq!(r.accepted, 1);

    // Na conta de quem respondeu: original + resposta na mesma conversa.
    let ix = c.engine.index_account(&id, &|_| {}).unwrap();
    let store = Store::open(&db_path(&c.root)).unwrap();
    for q in ["anexo:nota", "nota.txt", "tem:anexo"] {
        let page = store.search(&find(q, 10)).unwrap();
        assert!(!page.items.is_empty(), "{q}");
    }
    drop(store);
    assert_eq!((ix.apply.conversations, ix.apply.messages), (1, 2));
    let db = rusqlite::Connection::open(db_path(&c.root)).unwrap();
    let preview: String = db
        .query_row("SELECT last_preview FROM conversations", [], |r| r.get(0))
        .unwrap();
    assert_eq!(preview, "Minha resposta", "a citação fica fora da prévia");

    // O remetente recebe a resposta encadeada, com citação e anexo.
    let sender = c
        .account(SENDER, SENDER_PASS, IncomingProtocol::Imap, SentCopy::None)
        .await;
    let mut found = None;
    for _ in 0..20 {
        c.sync(&sender).await;
        found = db
            .query_row(
                "SELECT e.rel_path FROM mail_messages mm JOIN eml_objects e ON e.id = mm.eml_id
                 WHERE mm.subject = ?1 AND mm.account_id = ?2",
                rusqlite::params![format!("Re: {subject}"), sender],
                |r| r.get::<_, String>(0),
            )
            .ok();
        if found.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let got = std::fs::read(c.root.join(found.expect("resposta não chegou"))).unwrap();
    let s = mailflow_mail::mime::summarize(&got);
    assert_eq!(
        s.in_reply_to.as_deref(),
        Some(format!("{subject}@example.org").as_str())
    );
    assert!(s.has_attachments);
    let text = mailflow_mail::mime::body_text(&got, 64 * 1024);
    assert!(text.starts_with("Minha resposta"));
    assert!(text.contains("escreveu:\n> corpo"));
}

/// Convite real de ponta a ponta: chega, aparece, a resposta sai em iTIP REPLY
/// e o organizador a recebe ligada ao mesmo evento.
#[tokio::test]
#[ignore]
async fn invite_is_answered_by_email() {
    use mailflow_core::InviteResponse;
    let c = ctx();
    let user = fresh_user("convite");
    let t = nanos();
    let day = |d: i64| {
        let secs = now() + d * 86_400;
        chrono::DateTime::from_timestamp(secs, 0)
            .unwrap()
            .format("%Y%m%dT%H%M%SZ")
            .to_string()
    };
    let raw = format!(
        "From: Ana <{SENDER}>\r\nTo: {user}\r\nSubject: Convite {t}\r\nMessage-ID: <inv-{t}@example.org>\r\n\
         MIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=b\r\n\r\n\
         --b\r\nContent-Type: text/plain\r\n\r\nvamos conversar\r\n\
         --b\r\nContent-Type: text/calendar; method=REQUEST; charset=utf-8\r\n\r\n\
         BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:ev-{t}\r\nSEQUENCE:2\r\n\
         DTSTAMP:{stamp}\r\nDTSTART:{start}\r\nDTEND:{end}\r\nSUMMARY:Reuniao {t}\r\n\
         ORGANIZER;CN=Ana:mailto:{SENDER}\r\nATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:{user}\r\n\
         END:VEVENT\r\nEND:VCALENDAR\r\n--b--\r\n",
        stamp = day(0),
        start = day(2),
        end = day(3),
    );
    let smtp_cfg = settings(SENDER, IncomingProtocol::Imap, SentCopy::None)
        .await
        .smtp;
    let env = Envelope {
        from: SENDER.into(),
        to: vec![user.clone()],
    };
    assert_eq!(
        smtp::send(&smtp_cfg, SENDER_PASS, &env, raw.as_bytes()).await,
        SendOutcome::Accepted
    );

    let id = c
        .account(&user, &user, IncomingProtocol::Imap, SentCopy::None)
        .await;
    sync_until(&c, &id, 1).await;
    c.engine.index_account(&id, &|_| {}).unwrap();
    let agenda = || {
        Store::open(&db_path(&c.root))
            .unwrap()
            .invites_range(now(), now() + 10 * 86_400)
            .unwrap()
    };
    let inv = agenda().remove(0);
    assert_eq!(inv.title, format!("Reuniao {t}"));
    assert_eq!((inv.my_response, inv.synthetic), (None, false));
    assert_eq!(inv.reply_to.as_deref(), Some(SENDER));

    // A data da mensagem tem resolução de 1 s: a resposta vem depois do convite.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let (account, queue) = c
        .engine
        .invite_reply(inv.id, InviteResponse::Accepted, now())
        .unwrap();
    assert_eq!(account, id);
    assert_eq!(
        agenda()[0].my_response,
        None,
        "só enfileirar não marca como respondido"
    );
    assert_eq!(
        c.engine.process_queue(&id, now()).await.unwrap().accepted,
        1
    );
    let row = c.engine.outgoing(&id, 5).unwrap().remove(0);
    assert_eq!((row.id, row.state), (queue, OutgoingState::Accepted));
    let shown = c
        .engine
        .invite_record(inv.id, InviteResponse::Accepted)
        .unwrap();
    assert_eq!(shown.my_response, Some(InviteResponse::Accepted));

    // Reorganizar lê a resposta do `.eml` enviado: mesma conversa, mesmo estado.
    c.engine.index_account(&id, &|_| {}).unwrap();
    let after = agenda();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].my_response, Some(InviteResponse::Accepted));
    let msgs = Store::open(&db_path(&c.root))
        .unwrap()
        .messages_page(inv.conversation_id, None, 10)
        .unwrap()
        .items;
    assert_eq!(msgs.len(), 2, "convite e resposta na mesma conversa");
    assert_eq!(
        msgs[0].invite_reply.as_ref().and_then(|r| r.response),
        Some(InviteResponse::Accepted)
    );

    // Do lado do organizador.
    let sender = c
        .account(SENDER, SENDER_PASS, IncomingProtocol::Imap, SentCopy::None)
        .await;
    let db = rusqlite::Connection::open(db_path(&c.root)).unwrap();
    let mut found = None;
    for _ in 0..50 {
        c.sync(&sender).await;
        found = db
            .query_row(
                "SELECT e.rel_path FROM mail_messages mm JOIN eml_objects e ON e.id = mm.eml_id
                 WHERE mm.in_reply_to = ?1 AND mm.account_id = ?2",
                rusqlite::params![format!("inv-{t}@example.org"), sender],
                |r| r.get::<_, String>(0),
            )
            .ok();
        if found.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let got = std::fs::read(c.root.join(found.expect("resposta não chegou"))).unwrap();
    let e = mailflow_mail::mime::extract(&got, 1024)
        .calendar
        .expect("sem text/calendar");
    assert_eq!(e.method, mailflow_mail::ical::Method::Reply);
    assert_eq!((e.uid, e.sequence), (format!("ev-{t}"), 2));
    assert_eq!(e.attendees.len(), 1);
    assert_eq!(e.attendees[0].email, user);
    assert_eq!(
        e.attendees[0].partstat,
        Some(mailflow_mail::ical::Partstat::Accepted)
    );
}

/// Cco chega a quem foi escolhido e não aparece em nenhuma cópia.
#[tokio::test]
#[ignore]
async fn bcc_is_delivered_and_never_shown() {
    let c = ctx();
    let (seen, hidden) = (fresh_user("visivel"), fresh_user("oculto"));
    let id = c
        .account(SENDER, SENDER_PASS, IncomingProtocol::Imap, SentCopy::None)
        .await;
    c.engine
        .enqueue(
            &id,
            &OutgoingDraft {
                to: vec![seen.clone()],
                // Repetido em Cco: um envio só por endereço.
                bcc: vec![hidden.clone(), seen.to_uppercase()],
                subject: format!("cco-{}", nanos()),
                text: "oi".into(),
                ..Default::default()
            },
            now(),
        )
        .unwrap();
    let r = c.engine.process_queue(&id, now()).await.unwrap();
    assert_eq!((r.accepted, r.failed, r.uncertain), (1, 0, 0));
    for who in [&seen, &hidden] {
        let a = c
            .account(who, who, IncomingProtocol::Imap, SentCopy::None)
            .await;
        assert_eq!(sync_until(&c, &a, 1).await.new_locations, 1, "{who}");
        let rel: String = rusqlite::Connection::open(db_path(&c.root))
            .unwrap()
            .query_row(
                "SELECT e.rel_path FROM message_locations l JOIN mailboxes m ON m.id = l.mailbox_id
                 JOIN eml_objects e ON e.id = l.eml_id WHERE m.account_id = ?1",
                [&a],
                |r| r.get(0),
            )
            .unwrap();
        let raw = std::fs::read_to_string(c.root.join(rel)).unwrap();
        let body = raw.split_once("From:").map_or(raw.as_str(), |x| x.1);
        assert!(!body.to_lowercase().contains("bcc:"));
        assert!(
            !body.contains(hidden.as_str()) || who == &hidden,
            "Cco exposto a {who}"
        );
        assert!(
            !body.contains(hidden.as_str()),
            "Cco nos cabeçalhos da mensagem"
        );
    }
}

// ---------- ações no servidor (ADR 0019) ----------

/// Conta com duas conversas na Caixa de entrada e uma pasta "Lixeira".
async fn action_setup(tag: &str) -> (Ctx, String, String) {
    let c = ctx();
    let user = fresh_user(tag);
    let t = nanos();
    send_raw(&user, &format!("alvo-{t}")).await;
    send_raw(&user, &format!("vizinha-{t}")).await;
    let id = c
        .account(&user, &user, IncomingProtocol::Imap, SentCopy::None)
        .await;
    sync_until(&c, &id, 2).await;
    let mut raw = raw_imap(&user, &user).await;
    raw.create("Lixeira").await.unwrap();
    let _ = raw.logout().await;
    c.sync(&id).await;
    choose(&c, &id, "trash", Some("Lixeira")).unwrap();
    c.engine.index_account(&id, &|_| {}).unwrap();
    (c, id, user)
}

/// Indica a pasta de um papel, como em Configurações: o GreenMail não informa.
fn choose(
    c: &Ctx,
    id: &str,
    role: &str,
    name: Option<&str>,
) -> Result<(), mailflow_core::CoreError> {
    let mut store = Store::open(&db_path(&c.root)).unwrap();
    let mailbox = name.map(|n| {
        let all = store.mailboxes(id).unwrap();
        all.into_iter().find(|m| m.name == n).unwrap().id
    });
    store.mailbox_set_role(id, role, mailbox)
}

/// Sincroniza e indexa. Cada LIST repõe os papéis; a indicação continua.
async fn resync(c: &Ctx, id: &str) {
    c.sync(id).await;
    c.engine.index_account(id, &|_| {}).unwrap();
}

fn conv(c: &Ctx, like: &str) -> (i64, bool, u32) {
    rusqlite::Connection::open(db_path(&c.root))
        .unwrap()
        .query_row(
            "SELECT id, hidden, unread FROM conversations WHERE title LIKE ?1",
            [format!("{like}%")],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
}

/// (assunto, lida) das mensagens de uma pasta, direto do servidor.
async fn on_server(user: &str, mailbox: &str) -> Vec<(String, bool)> {
    use futures_util::TryStreamExt;
    let mut raw = raw_imap(user, user).await;
    let n = raw.examine(mailbox).await.unwrap().exists;
    let mut out = Vec::new();
    if n > 0 {
        let all: Vec<_> = raw
            .fetch("1:*", "(FLAGS BODY.PEEK[HEADER])")
            .await
            .unwrap()
            .try_collect()
            .await
            .unwrap();
        for f in &all {
            let h = String::from_utf8_lossy(f.header().unwrap()).to_string();
            let subject = h
                .lines()
                .find_map(|l| l.strip_prefix("Subject: "))
                .unwrap()
                .split('-')
                .next()
                .unwrap()
                .to_string();
            let seen = f
                .flags()
                .any(|x| matches!(x, async_imap::types::Flag::Seen));
            out.push((subject, seen));
        }
    }
    let _ = raw.logout().await;
    out.sort();
    out
}

fn boxed(items: &[(&str, bool)]) -> Vec<(String, bool)> {
    items.iter().map(|(s, b)| (s.to_string(), *b)).collect()
}

#[tokio::test]
#[ignore]
async fn actions_touch_only_the_chosen_message_and_can_be_undone() {
    use mailflow_core::ConversationAction as A;
    let (c, id, user) = action_setup("acts").await;
    let files = c.eml_count();
    let (target, _, unread) = conv(&c, "alvo");
    assert_eq!(unread, 1);

    // Lida e de volta a não lida.
    c.engine.queue_action(target, A::Read, None, now()).unwrap();
    assert_eq!(conv(&c, "alvo").2, 0, "a lista muda na hora");
    let r = c.engine.run_actions(&id, now()).await.unwrap();
    assert_eq!((r.done, r.moved, r.failed), (1, 0, 0));
    assert_eq!(
        on_server(&user, "INBOX").await,
        boxed(&[("alvo", true), ("vizinha", false)])
    );
    c.engine
        .queue_action(target, A::Unread, None, now())
        .unwrap();
    c.engine.run_actions(&id, now()).await.unwrap();
    assert_eq!(
        on_server(&user, "INBOX").await,
        boxed(&[("alvo", false), ("vizinha", false)])
    );
    resync(&c, &id).await;
    assert_eq!(conv(&c, "alvo").2, 1);

    // Desfeita dentro do prazo: o servidor nem fica sabendo.
    let q = c
        .engine
        .queue_action(target, A::Trash, None, now())
        .unwrap();
    assert!(conv(&c, "alvo").1, "some da lista na hora");
    c.engine.index_account(&id, &|_| {}).unwrap();
    assert!(conv(&c, "alvo").1, "reindexar não a traz de volta");
    let early = c.engine.run_actions(&id, now()).await.unwrap();
    assert_eq!(early.done, 0, "espera o prazo de desfazer");
    assert!(c.engine.undo_action(q.batch, None).unwrap().0);
    c.engine.index_account(&id, &|_| {}).unwrap();
    assert!(!conv(&c, "alvo").1);
    let later = now() + mailflow_engine::UNDO_SECS + 1;
    assert_eq!(c.engine.run_actions(&id, later).await.unwrap().done, 0);

    // Lixeira: só o alvo sai, e a cópia local fica.
    let q = c
        .engine
        .queue_action(target, A::Trash, None, now())
        .unwrap();
    let r = c.engine.run_actions(&id, later + 1).await.unwrap();
    assert_eq!((r.moved, r.failed, r.error), (1, 0, None));
    assert!(
        !c.engine.undo_action(q.batch, None).unwrap().0,
        "tarde demais"
    );
    c.engine.index_account(&id, &|_| {}).unwrap();
    assert!(conv(&c, "alvo").1, "oculta mesmo antes de sincronizar");
    assert_eq!(
        on_server(&user, "INBOX").await,
        boxed(&[("vizinha", false)])
    );
    assert_eq!(on_server(&user, "Lixeira").await, boxed(&[("alvo", false)]));
    resync(&c, &id).await;
    assert!(conv(&c, "alvo").1 && !conv(&c, "vizinha").1);
    assert_eq!(c.eml_count(), files, "nenhum .eml apagado nem duplicado");

    // Restaurar.
    let (target, ..) = conv(&c, "alvo");
    c.engine
        .queue_action(target, A::Restore, None, now())
        .unwrap();
    c.engine.run_actions(&id, later + 1).await.unwrap();
    resync(&c, &id).await;
    assert!(!conv(&c, "alvo").1);
    assert_eq!(on_server(&user, "INBOX").await.len(), 2);
    assert!(on_server(&user, "Lixeira").await.is_empty());
    assert_eq!(c.eml_count(), files);
}

/// Estrela vai e volta, e mover para uma pasta do servidor leva só o alvo.
#[tokio::test]
#[ignore]
async fn star_and_move_to_a_server_folder() {
    use mailflow_core::ConversationAction as A;
    let (c, id, user) = action_setup("star").await;
    let (target, ..) = conv(&c, "alvo");
    let starred = |c: &Ctx, like: &str| {
        let (id, ..) = conv(c, like);
        let s = Store::open(&db_path(&c.root)).unwrap();
        s.conversation_get(id).unwrap().starred
    };
    let flagged = |user: String| async move {
        let mut raw = raw_imap(&user, &user).await;
        raw.examine("INBOX").await.unwrap();
        let n = raw.uid_search("FLAGGED").await.unwrap().len();
        let _ = raw.logout().await;
        n
    };
    c.engine.queue_action(target, A::Star, None, now()).unwrap();
    assert!(starred(&c, "alvo"), "a lista muda na hora");
    assert_eq!(c.engine.run_actions(&id, now()).await.unwrap().done, 1);
    assert_eq!(flagged(user.clone()).await, 1);
    resync(&c, &id).await;
    assert!(starred(&c, "alvo") && !starred(&c, "vizinha"));
    c.engine
        .queue_action(target, A::Unstar, None, now())
        .unwrap();
    c.engine.run_actions(&id, now()).await.unwrap();
    assert_eq!(flagged(user.clone()).await, 0);
    assert!(!starred(&c, "alvo"));

    let mut raw = raw_imap(&user, &user).await;
    raw.create("Clientes").await.unwrap();
    let _ = raw.logout().await;
    resync(&c, &id).await;
    let files = c.eml_count();
    let boxes = Store::open(&db_path(&c.root))
        .unwrap()
        .mailboxes(&id)
        .unwrap();
    let of = |n: &str| boxes.iter().find(|m| m.name == n).unwrap().id;
    let e = c
        .engine
        .queue_action(target, A::Move, Some(of("Lixeira")), now())
        .unwrap_err();
    assert_eq!(e.code(), "no_server_folder", "a Lixeira tem ação própria");
    c.engine
        .queue_action(target, A::Move, Some(of("Clientes")), now())
        .unwrap();
    let later = now() + mailflow_engine::UNDO_SECS + 1;
    assert_eq!(c.engine.run_actions(&id, later).await.unwrap().moved, 1);
    assert_eq!(
        on_server(&user, "INBOX").await,
        boxed(&[("vizinha", false)])
    );
    assert_eq!(
        on_server(&user, "Clientes").await,
        boxed(&[("alvo", false)])
    );
    resync(&c, &id).await;
    assert!(!conv(&c, "alvo").1, "continua na lista");
    assert_eq!(c.eml_count(), files);
}

#[tokio::test]
#[ignore]
async fn actions_never_guess_the_target() {
    use mailflow_core::ConversationAction as A;
    let (c, id, user) = action_setup("guard").await;
    let (target, ..) = conv(&c, "alvo");
    let both = boxed(&[("alvo", false), ("vizinha", false)]);

    // UIDVALIDITY diferente: o UID pode ser de outra mensagem.
    c.sql(
        "UPDATE mailboxes SET uid_validity = uid_validity - 1 WHERE name = 'INBOX';
         UPDATE message_locations SET uid_validity = uid_validity - 1;",
    );
    c.engine.queue_action(target, A::Read, None, now()).unwrap();
    let r = c.engine.run_actions(&id, now()).await.unwrap();
    assert_eq!((r.done, r.failed, r.error), (0, 1, Some("stale_target")));
    assert_eq!(on_server(&user, "INBOX").await, both);
    c.engine.index_account(&id, &|_| {}).unwrap();
    assert_eq!(conv(&c, "alvo").2, 1, "a tela volta atrás");
    c.sql(
        "UPDATE mailboxes SET uid_validity = uid_validity + 1 WHERE name = 'INBOX';
         UPDATE message_locations SET uid_validity = uid_validity + 1;",
    );

    // Resposta do MOVE perdida: repetir não falha nem atinge a vizinha.
    c.engine
        .queue_action(target, A::Trash, None, now())
        .unwrap();
    let later = now() + 7200;
    assert_eq!(c.engine.run_actions(&id, later).await.unwrap().moved, 1);
    c.sql("UPDATE server_actions SET state = 'pending' WHERE op = 'move'");
    let r = c.engine.run_actions(&id, later).await.unwrap();
    assert_eq!((r.done, r.failed), (1, 0));
    assert_eq!(
        on_server(&user, "INBOX").await,
        boxed(&[("vizinha", false)])
    );
    assert_eq!(on_server(&user, "Lixeira").await.len(), 1);

    // Sem cópia local íntegra, nada vai para a Lixeira.
    let (other, ..) = conv(&c, "vizinha");
    let path: String = rusqlite::Connection::open(db_path(&c.root))
        .unwrap()
        .query_row(
            "SELECT e.rel_path FROM eml_objects e JOIN messages m ON m.eml_id = e.id
              WHERE m.conversation_id = ?1",
            [other],
            |r| r.get(0),
        )
        .unwrap();
    std::fs::write(c.root.join(path), b"estragado").unwrap();
    let e = c
        .engine
        .queue_action(other, A::Trash, None, now())
        .unwrap_err();
    assert_eq!(e.code(), "local_copy");
    assert_eq!(c.engine.run_actions(&id, later).await.unwrap().done, 0);
    assert_eq!(on_server(&user, "INBOX").await.len(), 1);

    // Senha errada: a ação espera na fila.
    c.secrets
        .0
        .lock()
        .unwrap()
        .insert(id.clone(), "errada".into());
    c.engine.queue_action(other, A::Read, None, now()).unwrap();
    assert!(c.engine.run_actions(&id, now()).await.is_err());
    c.secrets.0.lock().unwrap().insert(id.clone(), user.clone());
    assert!(!c.engine.has_due_actions(&id, now()).unwrap());
    assert_eq!(c.engine.run_actions(&id, later).await.unwrap().done, 1);
    assert_eq!(on_server(&user, "INBOX").await, boxed(&[("vizinha", true)]));
}

/// Ação em lote: uma falha não impede as outras, e desfazer vale para todas.
#[tokio::test]
#[ignore]
async fn bulk_actions_reach_every_selected_conversation_and_can_be_undone() {
    use mailflow_core::ConversationAction as A;
    let (c, id, user) = action_setup("bulk").await;
    let ids = [conv(&c, "alvo").0, conv(&c, "vizinha").0, 999_999];

    let q = c.engine.queue_actions(&ids, A::Read, now).unwrap();
    assert_eq!((q.done, q.skipped, q.wait), (2, 1, 0));
    assert_eq!(q.error, Some(EngineError::NotOnServer.to_string()));
    assert_eq!(q.accounts, std::slice::from_ref(&id));
    assert_eq!(c.engine.run_actions(&id, now()).await.unwrap().done, 2);
    assert_eq!(
        on_server(&user, "INBOX").await,
        boxed(&[("alvo", true), ("vizinha", true)])
    );

    // O prazo de desfazer conta do fim do lote.
    let q = c.engine.queue_actions(&ids, A::Trash, now).unwrap();
    assert_eq!((q.done, q.batches.len()), (2, 2));
    assert!(conv(&c, "alvo").1 && conv(&c, "vizinha").1);
    assert_eq!(c.engine.run_actions(&id, now()).await.unwrap().done, 0);
    let (late, accounts) = c.engine.undo_actions(&q.batches, &q.archived).unwrap();
    assert_eq!((late, accounts), (0, vec![id.clone()]));
    c.engine.index_account(&id, &|_| {}).unwrap();
    assert!(!conv(&c, "alvo").1 && !conv(&c, "vizinha").1);

    let q = c.engine.queue_actions(&ids, A::Trash, now).unwrap();
    let later = now() + mailflow_engine::UNDO_SECS + 1;
    let r = c.engine.run_actions(&id, later).await.unwrap();
    assert_eq!((r.moved, r.failed), (2, 0));
    assert_eq!(on_server(&user, "INBOX").await.len(), 0);
    assert_eq!(on_server(&user, "Lixeira").await.len(), 2);
    assert_eq!(c.engine.undo_actions(&q.batches, &[]).unwrap().0, 2);
}

/// Lida em outro aparelho: chega aqui abrindo só "Todos os e-mails", e só
/// quando o servidor diz que alguma marca mudou.
#[tokio::test]
#[ignore]
async fn gmail_flags_changed_elsewhere_arrive_through_condstore() {
    let c = ctx();
    let marks = Arc::new(Mutex::new((100u64, false)));
    let (port, sha, log) = fake_gmail_flags(marks.clone()).await;
    let mut s = settings(SENDER, IncomingProtocol::Imap, SentCopy::None).await;
    s.incoming.port = port;
    s.incoming.trust = TlsTrust::Pinned { sha256: sha };
    let a = c.engine.create_account(&s, now()).unwrap();
    c.secrets
        .0
        .lock()
        .unwrap()
        .insert(a.id.clone(), "qualquer".into());
    c.sync(&a.id).await;
    c.engine.index_account(&a.id, &|_| {}).unwrap();
    assert_eq!(conv(&c, "oi").2, 1);

    log.lock().unwrap().clear();
    assert_eq!(c.sync(&a.id).await.flags_changed, 0);
    assert_eq!(log.lock().unwrap().len(), 2, "sem novidade, nada é aberto");

    *marks.lock().unwrap() = (101, true);
    log.lock().unwrap().clear();
    assert_eq!(c.sync(&a.id).await.flags_changed, 1);
    let cmds = log.lock().unwrap().clone();
    assert_eq!(cmds.len(), 4, "{cmds:?}");
    assert!(cmds[1].contains("Todos os e-mails"), "{cmds:?}");
    assert_eq!(cmds[2], "UID FETCH 1:* (UID FLAGS) (CHANGEDSINCE 100)");
    c.engine.index_account(&a.id, &|_| {}).unwrap();
    assert_eq!(conv(&c, "oi").2, 0);
    assert_eq!(c.sync(&a.id).await.flags_changed, 0);

    // Perfil de antes desta versão: confere tudo uma vez.
    *marks.lock().unwrap() = (102, false);
    c.sql("UPDATE mailboxes SET modseq = NULL");
    log.lock().unwrap().clear();
    assert_eq!(c.sync(&a.id).await.flags_changed, 1);
    assert_eq!(log.lock().unwrap()[2], "UID FETCH 5 (UID FLAGS)");

    // Mudança feita aqui e ainda não enviada vence a do servidor.
    let (id, ..) = conv(&c, "oi");
    c.engine
        .queue_action(id, mailflow_core::ConversationAction::Read, None, now())
        .unwrap();
    *marks.lock().unwrap() = (103, false);
    assert_eq!(c.sync(&a.id).await.flags_changed, 0);
    c.engine.index_account(&a.id, &|_| {}).unwrap();
    assert_eq!(conv(&c, "oi").2, 0);
}

/// Servidor sem CONDSTORE: confere a Caixa de entrada.
#[tokio::test]
#[ignore]
async fn flags_changed_elsewhere_arrive_without_condstore() {
    let (c, id, user) = action_setup("marks").await;
    let mut raw = raw_imap(&user, &user).await;
    raw.select("INBOX").await.unwrap();
    {
        use futures_util::TryStreamExt;
        let s = raw.store("1", "+FLAGS (\\Seen)").await.unwrap();
        s.try_collect::<Vec<_>>().await.unwrap();
    }
    let _ = raw.logout().await;
    assert_eq!(c.sync(&id).await.flags_changed, 1);
    c.engine.index_account(&id, &|_| {}).unwrap();
    assert_eq!((conv(&c, "alvo").2, conv(&c, "vizinha").2), (0, 1));
    assert_eq!(c.sync(&id).await.flags_changed, 0);
}

/// Excluir uma mensagem deixa o resto da conversa onde está.
#[tokio::test]
#[ignore]
async fn deleting_one_message_keeps_the_rest_of_the_conversation() {
    let (c, id, user) = action_setup("one").await;
    let t = nanos();
    let mut raw = raw_imap(&user, &user).await;
    for (tag, extra) in [
        ("um", String::new()),
        ("dois", format!("In-Reply-To: <um-{t}@x.org>\r\n")),
    ] {
        let m = format!(
            "Message-ID: <{tag}-{t}@x.org>\r\n{extra}From: Ana <ana@x.org>\r\nTo: {user}\r\n\
             Subject: papo-{tag}\r\nDate: Mon, 1 Dec 2025 10:00:00 +0000\r\n\r\ncorpo\r\n"
        );
        raw.append("INBOX", None, None, m.as_bytes()).await.unwrap();
    }
    let _ = raw.logout().await;
    resync(&c, &id).await;
    let (papo, ..) = conv(&c, "papo");
    let db = rusqlite::Connection::open(db_path(&c.root)).unwrap();
    let messages = || -> Vec<i64> {
        db.prepare("SELECT id FROM messages WHERE conversation_id = ?1 ORDER BY id")
            .unwrap()
            .query_map([papo], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let before = messages();
    assert_eq!(before.len(), 2);
    let first: i64 = db
        .query_row(
            "SELECT m.id FROM messages m JOIN mail_messages x ON x.eml_id = m.eml_id
              WHERE x.subject = 'papo-um'",
            [],
            |r| r.get(0),
        )
        .unwrap();

    let q = c.engine.queue_message_trash(first, now()).unwrap();
    assert_eq!(q.messages, 1);
    c.engine.index_account(&id, &|_| {}).unwrap();
    assert_eq!(messages().len(), 1, "some da conversa na hora");
    assert!(!conv(&c, "papo").1, "a conversa continua na lista");
    c.engine.undo_action(q.batch, None).unwrap();
    c.engine.index_account(&id, &|_| {}).unwrap();
    assert_eq!(messages().len(), 2);

    let first: i64 = messages()
        .into_iter()
        .find(|i| {
            db.query_row(
                "SELECT x.subject = 'papo-um' FROM messages m JOIN mail_messages x ON x.eml_id = m.eml_id WHERE m.id = ?1",
                [i],
                |r| r.get(0),
            )
            .unwrap()
        })
        .unwrap();
    c.engine.queue_message_trash(first, now()).unwrap();
    let r = c.engine.run_actions(&id, now() + 60).await.unwrap();
    assert_eq!((r.moved, r.failed), (1, 0));
    resync(&c, &id).await;
    assert_eq!(messages().len(), 1);
    assert_eq!(on_server(&user, "Lixeira").await, boxed(&[("papo", false)]));
    assert_eq!(on_server(&user, "INBOX").await.len(), 3);
}

/// Arquivar tira da lista mesmo sem pasta de arquivo; mensagem nova devolve.
#[tokio::test]
#[ignore]
async fn archived_conversation_leaves_the_list_until_something_new_arrives() {
    use mailflow_core::{ConversationAction as A, ConversationFilter as F, ConversationQuery};
    let (c, id, user) = action_setup("arch").await;
    let (target, ..) = conv(&c, "alvo");
    let listed = |filter| {
        let store = Store::open(&db_path(&c.root)).unwrap();
        let q = ConversationQuery {
            filter,
            limit: 50,
            ..Default::default()
        };
        let page = store.conversations_list(&q).unwrap();
        (
            page.items.iter().any(|x| x.id == target),
            store.filter_counts(&q).unwrap().archived,
            store.unread_conversations().unwrap(),
        )
    };
    assert_eq!(listed(F::All), (true, 0, 2));
    let q = c
        .engine
        .queue_action(target, A::Archive, None, now())
        .unwrap();
    assert_eq!(q.batch, None, "servidor sem pasta de arquivo");
    assert_eq!(listed(F::All), (false, 1, 1));
    assert!(listed(F::Archived).0 && !listed(F::Unread).0);
    c.engine.undo_action(q.batch, Some(target)).unwrap();
    assert!(listed(F::All).0);

    // Com pasta de arquivo, sai também da Caixa de entrada.
    let mut raw = raw_imap(&user, &user).await;
    raw.create("Arquivo").await.unwrap();
    let _ = raw.logout().await;
    resync(&c, &id).await;
    choose(&c, &id, "archive", Some("INBOX")).unwrap_err();
    choose(&c, &id, "archive", Some("Lixeira")).unwrap_err();
    choose(&c, &id, "archive", Some("Arquivo")).unwrap();
    c.engine
        .queue_action(target, A::Archive, None, now())
        .unwrap();
    let r = c.engine.run_actions(&id, now() + 60).await.unwrap();
    assert_eq!((r.moved, r.failed), (1, 0));
    resync(&c, &id).await;
    assert!(!listed(F::All).0, "a sincronização não a devolve");
    assert_eq!(on_server(&user, "Arquivo").await.len(), 1);
    assert_eq!(on_server(&user, "INBOX").await.len(), 1);

    // Desarquivar devolve à lista e à Caixa de entrada.
    c.engine
        .queue_action(target, A::Restore, None, now())
        .unwrap();
    c.engine.run_actions(&id, now()).await.unwrap();
    assert!(listed(F::All).0);
    assert_eq!(on_server(&user, "INBOX").await.len(), 2);

    // Resposta nova traz de volta sozinha.
    c.engine
        .queue_action(target, A::Archive, None, now())
        .unwrap();
    assert!(!listed(F::All).0);
    c.sql("UPDATE conversations SET last_at = last_at + 1");
    assert!(listed(F::All).0);
}

/// Desconectar e conectar de novo a mesma caixa volta à mesma conta: nada
/// repetido, nada baixado de novo, e a fila antiga não age sozinha.
#[tokio::test]
#[ignore]
async fn reconnecting_the_same_mailbox_reuses_the_account() {
    use mailflow_core::ConversationAction as A;
    let (c, id, user) = action_setup("volta").await;
    let (target, ..) = conv(&c, "alvo");
    let count = |what: &str| -> i64 {
        rusqlite::Connection::open(db_path(&c.root))
            .unwrap()
            .query_row(&format!("SELECT count(*) FROM {what}"), [], |r| r.get(0))
            .unwrap()
    };
    let before = (
        count("conversations"),
        count("messages"),
        count("eml_objects"),
    );
    c.sql(&format!(
        "UPDATE conversations SET pinned = 1 WHERE id = {target}"
    ));
    let same = settings(&user, IncomingProtocol::Imap, SentCopy::None).await;
    assert!(
        matches!(
            c.engine.create_account(&same, now()),
            Err(EngineError::AlreadyConnected)
        ),
        "conectada não entra em dobro"
    );
    c.engine
        .queue_action(target, A::Trash, None, now())
        .unwrap();

    let store = || Store::open(&db_path(&c.root)).unwrap();
    assert!(store().stored_accounts().unwrap().is_empty());
    assert!(
        store().stored_account_set(&id, false).is_err(),
        "conectada não sai da lista"
    );
    store().mail_account_remove(&id).unwrap();
    store().stored_account_set(&id, false).unwrap();
    let kept = store().stored_accounts().unwrap();
    assert_eq!(
        (kept.len(), kept[0].messages, kept[0].on_list),
        (1, 2, false)
    );
    assert!(store().accounts_list().unwrap().is_empty());
    assert_eq!(count("conversations WHERE hidden = 0"), 0);

    let mut again = same.clone();
    again.incoming.username = user.to_uppercase();
    let back = c.engine.create_account(&again, now()).unwrap();
    assert_eq!(back.id, id);
    c.engine.update_account(&id, &same).unwrap();
    assert!(!c.engine.has_due_actions(&id, now() + 3600).unwrap());
    let r = c.sync(&id).await;
    assert_eq!(r.downloaded, 0);
    c.engine.index_account(&id, &|_| {}).unwrap();
    assert_eq!(
        (
            count("conversations"),
            count("messages"),
            count("eml_objects")
        ),
        before
    );
    assert_eq!(count("conversations WHERE hidden = 0"), 2);
    assert_eq!(count("conversations WHERE pinned = 1"), 1);
    assert_eq!(
        on_server(&user, "INBOX").await.len(),
        2,
        "a exclusão antiga não saiu"
    );

    // Outra caixa é outra conta.
    let other = fresh_user("outra");
    let new = settings(&other, IncomingProtocol::Imap, SentCopy::None).await;
    assert_ne!(c.engine.create_account(&new, now()).unwrap().id, id);
}

// ---------- política de retenção (ADR 0022) ----------

mod keep {
    use std::collections::HashSet;
    use std::sync::atomic::AtomicBool;

    use mailflow_backup as bk;
    use mailflow_engine::RetentionPlan;
    use mailflow_storage::backup::TargetKind;

    use super::*;

    const TARGET: &str = "0a1b2c3d-3333-4333-8333-333333333333";

    /// Backup de verdade, numa pasta ao lado do perfil.
    pub struct Copy {
        key: bk::BackupKey,
        dir: PathBuf,
        clock: std::cell::Cell<i64>,
    }

    impl Copy {
        pub fn new(c: &Ctx) -> Copy {
            let dir = c.root.join("copia");
            std::fs::create_dir_all(&dir).unwrap();
            let mut s = Store::open(&db_path(&c.root)).unwrap();
            s.backup_target_set(TARGET, TargetKind::Local, "x").unwrap();
            let dest = bk::LocalFolder::new(dir.clone());
            bk::create(&dest, &c.root.join("tmp"), TARGET, 1).unwrap();
            s.backup_key_confirmed(TARGET).unwrap();
            Copy {
                key: bk::BackupKey::generate(),
                dir,
                clock: std::cell::Cell::new(1_800_000_000),
            }
        }

        fn dest(&self) -> bk::LocalFolder {
            bk::LocalFolder::new(self.dir.clone())
        }

        pub fn run(&self, c: &Ctx) {
            self.clock.set(self.clock.get() + 60);
            let store = Mutex::new(Store::open(&db_path(&c.root)).unwrap());
            bk::run(
                &bk::Job {
                    store: &store,
                    root: &c.root,
                    database: &db_path(&c.root),
                    work: &c.root.join("tmp"),
                    target_id: TARGET,
                    app_version: "teste",
                    now: self.clock.get(),
                },
                &self.dest(),
                &self.key,
                &AtomicBool::new(false),
                &mut |_| {},
            )
            .unwrap();
            let s = store.lock().unwrap();
            s.backup_finish(TARGET, None, 0).unwrap();
        }

        /// Lê de volta as cópias do plano, como o app faz.
        pub fn prove(&self, plan: &RetentionPlan) -> HashSet<String> {
            let last = bk::snapshots(&self.dest()).unwrap().remove(0).name;
            bk::extract(
                &self.dest(),
                &self.key,
                TARGET,
                &last,
                &plan.hashes(),
                &AtomicBool::new(false),
                &mut |_| {},
                &mut |_, _| Ok(()),
            )
            .unwrap()
            .good
        }

        pub fn damage(&self) {
            for f in std::fs::read_dir(self.dir.join("packs")).unwrap() {
                let p = f.unwrap().path();
                let mut raw = std::fs::read(&p).unwrap();
                let mid = raw.len() / 2;
                raw[mid] ^= 1;
                std::fs::write(&p, raw).unwrap();
            }
        }
    }

    /// Política de 30 dias, ligada há dois, e mensagens de 40 dias atrás.
    pub fn age(c: &Ctx, id: &str) {
        let s = Store::open(&db_path(&c.root)).unwrap();
        s.retention_set(id, Some(30)).unwrap();
        let day = 86_400;
        c.sql(&format!(
            "UPDATE mail_accounts SET retention_since = {};
             UPDATE message_locations SET first_seen_at = {old};
             UPDATE pop3_messages SET first_seen_at = {old};",
            now() - 2 * day,
            old = now() - 40 * day
        ));
    }

    pub fn note(c: &Ctx, id: &str) -> Option<String> {
        let s = Store::open(&db_path(&c.root)).unwrap();
        s.retention(id).unwrap().error
    }

    pub async fn mark(user: &str, subject: &str, flags: &str) {
        use futures_util::TryStreamExt;
        let mut raw = raw_imap(user, user).await;
        raw.select("INBOX").await.unwrap();
        let uids = raw
            .uid_search(format!("SUBJECT \"{subject}\""))
            .await
            .unwrap();
        for u in uids {
            let _: Vec<_> = raw
                .uid_store(u.to_string(), format!("+FLAGS ({flags})"))
                .await
                .unwrap()
                .try_collect()
                .await
                .unwrap();
        }
        let _ = raw.logout().await;
    }

    pub async fn deleted(user: &str) -> usize {
        let mut raw = raw_imap(user, user).await;
        raw.select("INBOX").await.unwrap();
        let n = raw.uid_search("DELETED").await.unwrap().len();
        let _ = raw.logout().await;
        n
    }
}

/// "alvo", "vizinha" (não lida) e mais uma por assunto pedido, lidas.
async fn retention_setup(tag: &str, more: &[&str]) -> (Ctx, String, String, keep::Copy) {
    let (c, id, user) = action_setup(tag).await;
    for s in more {
        send_raw(&user, &format!("{s}-{}", nanos())).await;
    }
    if !more.is_empty() {
        sync_until(&c, &id, more.len() as u32).await;
    }
    for s in more.iter().chain(&["alvo"]) {
        keep::mark(&user, s, "\\Seen").await;
    }
    resync(&c, &id).await;
    let copy = keep::Copy::new(&c);
    keep::age(&c, &id);
    (c, id, user, copy)
}

#[tokio::test]
#[ignore]
async fn retention_removes_only_the_proven_target() {
    let (c, id, user, copy) = retention_setup("ret", &["estrela", "marcada"]).await;
    // Outro programa deixou uma mensagem marcada para apagar: não é nossa.
    keep::mark(&user, "marcada", "\\Deleted").await;
    resync(&c, &id).await;

    // Sem backup concluído, nem há plano.
    assert!(c.engine.retention_plan(&id, now()).unwrap().is_empty());
    assert_eq!(keep::note(&c, &id).as_deref(), Some("backup_never"));
    copy.run(&c);
    let plan = c.engine.retention_plan(&id, now()).unwrap();
    assert_eq!(plan.hashes().len(), 2, "alvo e estrela");
    // Ganhou estrela no celular depois da última sincronização.
    keep::mark(&user, "estrela", "\\Flagged").await;

    let proven = copy.prove(&plan);
    let r = c
        .engine
        .retention_apply(&id, &plan, &proven, now())
        .await
        .unwrap();
    assert_eq!((r.removed, r.kept, r.error), (1, 1, None));
    assert_eq!(
        on_server(&user, "INBOX").await,
        boxed(&[("estrela", true), ("marcada", true), ("vizinha", false)])
    );
    assert_eq!(keep::deleted(&user).await, 1, "a marca do outro fica");

    // Aqui nada muda: a conversa continua na lista e na pasta.
    let emls = c.eml_count();
    resync(&c, &id).await;
    assert_eq!(c.eml_count(), emls);
    let (conversation, hidden, _) = conv(&c, "alvo");
    assert!(!hidden);
    let s = Store::open(&db_path(&c.root)).unwrap();
    let boxes = s.conversation_mailboxes(conversation).unwrap();
    assert!(boxes.iter().any(|b| b.name == "INBOX"));
    // Repetir não encontra mais nada.
    assert!(c.engine.retention_plan(&id, now()).unwrap().is_empty());
}

#[tokio::test]
#[ignore]
async fn retention_keeps_the_message_when_any_copy_fails() {
    let (c, id, user, copy) = retention_setup("retbad", &["outra"]).await;
    copy.run(&c);
    let all = on_server(&user, "INBOX").await;

    // Cópia do backup danificada.
    let plan = c.engine.retention_plan(&id, now()).unwrap();
    assert_eq!(plan.hashes().len(), 2);
    copy.damage();
    let proven = copy.prove(&plan);
    assert!(proven.is_empty());
    let r = c
        .engine
        .retention_apply(&id, &plan, &proven, now())
        .await
        .unwrap();
    assert_eq!((r.removed, r.kept), (0, 2));
    assert_eq!(on_server(&user, "INBOX").await, all);

    // Cópia daqui alterada; o backup diz que tem.
    c.sql("DELETE FROM retention_removals");
    let plan = c.engine.retention_plan(&id, now()).unwrap();
    let proven = plan.hashes();
    fn spoil(d: &Path) {
        for e in std::fs::read_dir(d).unwrap().map(Result::unwrap) {
            if e.path().is_dir() {
                spoil(&e.path());
            } else {
                std::fs::write(e.path(), b"Subject: x\r\n\r\n").unwrap();
            }
        }
    }
    spoil(&c.root.join("accounts"));
    let r = c
        .engine
        .retention_apply(&id, &plan, &proven, now())
        .await
        .unwrap();
    assert_eq!((r.removed, r.kept), (0, 2));
    assert_eq!(on_server(&user, "INBOX").await, all);

    // Desligada depois do plano: vale a decisão mais nova.
    c.sql("DELETE FROM retention_removals");
    let plan = c.engine.retention_plan(&id, now()).unwrap();
    assert!(!plan.is_empty());
    Store::open(&db_path(&c.root))
        .unwrap()
        .retention_set(&id, None)
        .unwrap();
    let r = c
        .engine
        .retention_apply(&id, &plan, &proven, now())
        .await
        .unwrap();
    assert_eq!((r.removed, r.kept), (0, 0));
    assert_eq!(on_server(&user, "INBOX").await, all);
}

#[tokio::test]
#[ignore]
async fn retention_never_acts_on_renumbered_folder_and_settles_doubts() {
    let (c, id, user, copy) = retention_setup("retuid", &["ficou", "saiu"]).await;
    copy.run(&c);
    let all = on_server(&user, "INBOX").await;
    // Os UIDs guardados são de outra numeração.
    c.sql(
        "PRAGMA foreign_keys = OFF;
           UPDATE message_locations SET uid_validity = uid_validity + 1;
           UPDATE mailboxes SET uid_validity = uid_validity + 1;",
    );
    let plan = c.engine.retention_plan(&id, now()).unwrap();
    assert_eq!(plan.hashes().len(), 3);
    let r = c
        .engine
        .retention_apply(&id, &plan, &plan.hashes(), now())
        .await
        .unwrap();
    assert_eq!((r.removed, r.kept), (0, 3));
    assert_eq!(on_server(&user, "INBOX").await, all);
    c.sql(
        "UPDATE message_locations SET uid_validity = uid_validity - 1;
           UPDATE mailboxes SET uid_validity = uid_validity - 1;",
    );

    // A conexão caiu no meio: uma saiu, a outra ficou só marcada.
    c.sql("INSERT INTO retention_removals(account_id, eml_id, mailbox_id, uid_validity, uid, backup_target_id, created_at, updated_at)
           SELECT b.account_id, l.eml_id, l.mailbox_id, l.uid_validity, l.uid, 't', 1, 1
             FROM message_locations l JOIN mailboxes b ON b.id = l.mailbox_id JOIN mail_messages m ON m.eml_id = l.eml_id
            WHERE m.subject LIKE 'ficou%' OR m.subject LIKE 'saiu%'");
    assert!(c.engine.has_uncertain_removals(&id).unwrap());
    keep::mark(&user, "saiu", "\\Deleted").await;
    let mut raw = raw_imap(&user, &user).await;
    raw.select("INBOX").await.unwrap();
    {
        use futures_util::TryStreamExt;
        let _: Vec<_> = raw.expunge().await.unwrap().try_collect().await.unwrap();
    }
    let _ = raw.logout().await;
    keep::mark(&user, "ficou", "\\Deleted").await;
    // Vale mesmo com a política já desligada.
    Store::open(&db_path(&c.root))
        .unwrap()
        .retention_set(&id, None)
        .unwrap();
    let r = c
        .engine
        .retention_apply(&id, &Default::default(), &Default::default(), now())
        .await
        .unwrap();
    assert_eq!((r.removed, r.kept, r.error), (1, 1, None));
    assert_eq!(keep::deleted(&user).await, 0, "marca desfeita");
    assert!(!c.engine.has_uncertain_removals(&id).unwrap());
}

/// Servidor sem UID EXPUNGE, ou Gmail: nenhum comando que apague é enviado.
#[tokio::test]
#[ignore]
async fn retention_is_blocked_without_an_exact_command() {
    for (caps, code) in [
        ("SPECIAL-USE", "exact_removal_unsupported"),
        ("X-GM-EXT-1 UIDPLUS", "retention_gmail"),
    ] {
        let c = ctx();
        let (port, sha, log) = fake_imap(Arc::new(Mutex::new((0, true))), caps).await;
        let mut s = settings(SENDER, IncomingProtocol::Imap, SentCopy::None).await;
        s.incoming.port = port;
        s.incoming.trust = TlsTrust::Pinned { sha256: sha };
        let id = c.engine.create_account(&s, now()).unwrap().id;
        c.secrets
            .0
            .lock()
            .unwrap()
            .insert(id.clone(), "senha".into());
        c.sync(&id).await;
        c.sql("UPDATE message_locations SET gm_msgid = NULL");
        let copy = keep::Copy::new(&c);
        copy.run(&c);
        keep::age(&c, &id);
        let plan = c.engine.retention_plan(&id, now()).unwrap();
        assert!(!plan.is_empty(), "{caps}");
        c.engine
            .retention_apply(&id, &plan, &plan.hashes(), now())
            .await
            .unwrap();
        assert_eq!(keep::note(&c, &id).as_deref(), Some(code));
        assert!(
            !log.lock()
                .unwrap()
                .iter()
                .any(|l| l.contains("STORE") || l.contains("EXPUNGE") || l.contains("MOVE")),
            "{caps}"
        );
    }
}

#[tokio::test]
#[ignore]
async fn retention_over_pop3_deletes_only_what_the_backup_has() {
    let c = ctx();
    let user = fresh_user("retpop");
    send_raw(&user, &format!("antiga-{}", nanos())).await;
    let id = c
        .account(&user, &user, IncomingProtocol::Pop3, SentCopy::None)
        .await;
    sync_until(&c, &id, 1).await;
    let copy = keep::Copy::new(&c);
    copy.run(&c);
    send_raw(&user, &format!("nova-{}", nanos())).await;
    sync_until(&c, &id, 1).await;
    keep::age(&c, &id);
    let plan = c.engine.retention_plan(&id, now()).unwrap();
    assert_eq!(plan.hashes().len(), 1, "a nova ainda não tem cópia");
    let r = c
        .engine
        .retention_apply(&id, &plan, &copy.prove(&plan), now())
        .await
        .unwrap();
    assert_eq!((r.removed, r.kept, r.error), (1, 0, None));
    assert_eq!(
        on_server(&user, "INBOX")
            .await
            .iter()
            .map(|m| m.0.as_str())
            .collect::<Vec<_>>(),
        ["nova"]
    );
    let again = c.sync(&id).await;
    assert_eq!((again.downloaded, c.eml_count()), (0, 2));

    // Caiu depois do DELE: o UIDL decide.
    c.sql("INSERT INTO retention_removals(account_id, eml_id, uidl, backup_target_id, created_at, updated_at)
           SELECT account_id, eml_id, uidl, 't', 1, 1 FROM pop3_messages WHERE remote_state = 'present'");
    let r = c
        .engine
        .retention_apply(&id, &Default::default(), &Default::default(), now())
        .await
        .unwrap();
    assert_eq!((r.removed, r.kept), (0, 1));
    assert_eq!(on_server(&user, "INBOX").await.len(), 1);
}
