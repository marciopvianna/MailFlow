//! Integração real contra o GreenMail local (tests/greenmail/compose.yaml).
//! Ignorados por padrão: exigem o contêiner no ar.
//!
//! cargo test -p mailflow-mail --test greenmail -- --ignored --test-threads=1

use std::time::{SystemTime, UNIX_EPOCH};

use mailflow_core::account::{Security, ServerConfig, TlsTrust};
use mailflow_mail::imap::{Flags, ImapSession};
use mailflow_mail::mime::{self, Addr, Draft};
use mailflow_mail::pop3::Pop3Session;
use mailflow_mail::smtp::{self, Envelope, SendOutcome};
use mailflow_mail::{MailError, tls};

/// IP direto: no Windows, `localhost` tenta IPv6 antes e gasta 2 s por conexão.
const HOST: &str = "127.0.0.1";
const USER: &str = "teste@example.org";
const PASS: &str = "senha-teste";

async fn pinned(port: u16) -> TlsTrust {
    TlsTrust::Pinned {
        sha256: tls::probe_fingerprint(HOST, port)
            .await
            .expect("GreenMail no ar? docker compose -f tests/greenmail/compose.yaml up -d"),
    }
}

async fn cfg(port: u16, security: Security) -> ServerConfig {
    let trust = match security {
        Security::Tls => pinned(port).await,
        // O certificado é o mesmo em todas as portas do GreenMail.
        Security::StartTls => pinned(3993).await,
    };
    ServerConfig {
        host: HOST.into(),
        port,
        security,
        username: USER.into(),
        trust,
    }
}

/// O GreenMail guarda a mensagem sem o CRLF que antecede o ponto final, e o
/// POP3 (por linhas) sempre entrega um. Comparar ignorando só esse CRLF.
fn trim_final_crlf(b: &[u8]) -> &[u8] {
    b.strip_suffix(b"\r\n").unwrap_or(b)
}

fn unique(tag: &str) -> String {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("{tag}-{n}")
}

async fn send_to_self(subject: &str) -> Vec<u8> {
    let smtp_cfg = cfg(3465, Security::Tls).await;
    let draft = Draft {
        calendar_reply: None,
        from: Addr {
            name: Some("Teste".into()),
            email: USER.into(),
        },
        to: vec![USER.into()],
        subject: subject.into(),
        text: "corpo de teste\n.\nfim".into(),
        html: None,
        cc: vec![],
        in_reply_to: None,
        references: vec![],
        attachments: vec![],
    };
    let built = mime::build(&draft, &unique("id"), 1_700_000_000).unwrap();
    let env = Envelope {
        from: USER.into(),
        to: vec![USER.into()],
    };
    assert_eq!(
        smtp::send(&smtp_cfg, PASS, &env, &built.raw).await,
        SendOutcome::Accepted
    );
    built.raw
}

/// Espera a entrega local (assíncrona no GreenMail) e devolve o UID.
async fn find_uid(s: &mut ImapSession, subject: &str) -> u32 {
    for _ in 0..50 {
        s.examine("INBOX").await.unwrap();
        let uids = s.uids_from(1).await.unwrap();
        for m in s.fetch_messages(&uids, false).await.unwrap() {
            if mime::summarize(&m.raw).subject.as_deref() == Some(subject) {
                return m.uid;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("mensagem não chegou");
}

#[tokio::test]
#[ignore]
async fn smtp_send_then_imap_fetch_without_marking_seen() {
    let subject = unique("imap");
    let sent = send_to_self(&subject).await;

    let mut s = ImapSession::connect(&cfg(3993, Security::Tls).await, PASS)
        .await
        .unwrap();
    let boxes = s.list_mailboxes().await.unwrap();
    assert!(boxes.iter().any(|b| b.name.eq_ignore_ascii_case("INBOX")));

    let uid = find_uid(&mut s, &subject).await;
    let state = s.examine("INBOX").await.unwrap();
    assert!(state.uid_validity > 0);
    assert!(state.uid_next.is_none_or(|n| n > uid));

    let got = s.fetch_messages(&[uid], false).await.unwrap();
    assert_eq!(got.len(), 1);
    // O servidor acrescenta cabeçalhos (Received, Return-Path); o corpo enviado
    // deve estar contido sem alteração, inclusive a linha com ponto.
    let body_sent = &sent[sent.windows(4).position(|w| w == b"\r\n\r\n").unwrap()..];
    assert!(
        trim_final_crlf(&got[0].raw).ends_with(trim_final_crlf(body_sent)),
        "corpo alterado no caminho"
    );

    // BODY.PEEK[] e EXAMINE: continua não lida.
    let meta = s.fetch_meta(&[uid], false).await.unwrap();
    assert!(!meta[0].flags.has(Flags::SEEN));
    // O GreenMail 2.1.8 informa em RFC822.SIZE só o tamanho do corpo. O valor
    // é tratado como estimativa (montar lotes), nunca como prova de integridade.
    assert!(meta[0].size.is_some());

    // UID inexistente simplesmente não volta.
    assert!(
        s.fetch_messages(&[uid + 100_000], false)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(s.uids_from(uid + 100_000).await.unwrap().is_empty());
    s.logout().await;
}

#[tokio::test]
#[ignore]
async fn imap_append_keeps_bytes_and_flags() {
    let mut s = ImapSession::connect(&cfg(3993, Security::Tls).await, PASS)
        .await
        .unwrap();
    let subject = unique("append");
    let raw = format!(
        "From: {USER}\r\nTo: {USER}\r\nSubject: {subject}\r\nMessage-ID: <{subject}@example.org>\r\n\r\nolá\r\n"
    );
    s.append("INBOX", Flags(Flags::SEEN), raw.as_bytes())
        .await
        .unwrap();
    let uid = find_uid(&mut s, &subject).await;
    let got = s.fetch_messages(&[uid], false).await.unwrap();
    assert_eq!(got[0].raw, raw.as_bytes());
    assert!(got[0].flags.has(Flags::SEEN));
    assert_eq!(
        s.append("Pasta-Que-Nao-Existe", Flags::default(), raw.as_bytes())
            .await
            .unwrap_err(),
        MailError::MailboxNotFound
    );
    assert_eq!(
        s.examine("Pasta-Que-Nao-Existe").await.unwrap_err(),
        MailError::MailboxNotFound
    );
    s.logout().await;
}

#[tokio::test]
#[ignore]
async fn pop3_uidl_and_retr_match_imap() {
    let subject = unique("pop3");
    send_to_self(&subject).await;
    let mut imap = ImapSession::connect(&cfg(3993, Security::Tls).await, PASS)
        .await
        .unwrap();
    let uid = find_uid(&mut imap, &subject).await;
    let imap_raw = imap
        .fetch_messages(&[uid], false)
        .await
        .unwrap()
        .remove(0)
        .raw;
    imap.logout().await;

    let mut p = Pop3Session::connect(&cfg(3995, Security::Tls).await, PASS)
        .await
        .unwrap();
    let (count, _) = p.stat().await.unwrap();
    let uidl = p.uidl().await.unwrap();
    assert!(uidl.reliable);
    assert_eq!(uidl.entries.len() as u32, count);
    let sizes = p.list().await.unwrap();
    assert_eq!(sizes.len() as u32, count);
    let mut found = false;
    for e in &uidl.entries {
        let raw = p.retr(e.msgno).await.unwrap();
        if mime::summarize(&raw).subject.as_deref() == Some(subject.as_str()) {
            assert_eq!(
                trim_final_crlf(&raw),
                trim_final_crlf(&imap_raw),
                "POP3 e IMAP devolvem os mesmos bytes"
            );
            found = true;
        }
    }
    assert!(found);
    p.quit().await;

    // QUIT sem DELE não remove nada.
    let mut p = Pop3Session::connect(&cfg(3995, Security::Tls).await, PASS)
        .await
        .unwrap();
    assert_eq!(p.stat().await.unwrap().0, count);
    p.quit().await;
}

#[tokio::test]
#[ignore]
async fn wrong_password_and_wrong_pin_are_refused() {
    let imap_cfg = cfg(3993, Security::Tls).await;
    assert_eq!(
        ImapSession::connect(&imap_cfg, "errada").await.err(),
        Some(MailError::Auth)
    );
    let pop_cfg = cfg(3995, Security::Tls).await;
    assert_eq!(
        Pop3Session::connect(&pop_cfg, "errada").await.err(),
        Some(MailError::Auth)
    );
    let smtp_cfg = cfg(3465, Security::Tls).await;
    assert_eq!(smtp::check(&smtp_cfg, "errada").await, Err(MailError::Auth));

    let mut bad = imap_cfg.clone();
    bad.trust = TlsTrust::Pinned {
        sha256: "00".repeat(32),
    };
    assert_eq!(
        ImapSession::connect(&bad, PASS).await.err(),
        Some(MailError::Certificate)
    );
    // Certificado autoassinado não passa pelo repositório do SO.
    bad.trust = TlsTrust::Platform;
    assert_eq!(
        ImapSession::connect(&bad, PASS).await.err(),
        Some(MailError::Certificate)
    );
}

#[tokio::test]
#[ignore]
async fn starttls_missing_is_refused_before_login() {
    // O GreenMail 2.1.8 não anuncia STARTTLS em nenhum protocolo: o cliente
    // tem de recusar sem nunca mandar a senha em texto. O caminho de sucesso
    // do STARTTLS é validado no gate com o SMTP 587 do provedor real.
    for (proto, port) in [("imap", 3143u16), ("pop3", 3110), ("smtp", 3025)] {
        let c = cfg(port, Security::StartTls).await;
        let r = match proto {
            "imap" => ImapSession::connect(&c, PASS).await.map(|_| ()),
            "pop3" => Pop3Session::connect(&c, PASS).await.map(|_| ()),
            _ => smtp::check(&c, PASS).await,
        };
        assert_eq!(r, Err(MailError::StartTlsUnavailable), "{proto}");
    }
}
