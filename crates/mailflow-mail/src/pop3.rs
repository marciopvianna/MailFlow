//! Cliente POP3 próprio (RFC 1939, 2449, 2595).
//!
//! QUIT sem DELE não apaga nada. DELE só é usado pela política de retenção
//! (ADR 0022), com UIDL confiável, e só vale depois de [`Pop3::commit`].

use std::collections::HashSet;
use std::time::Duration;

use mailflow_core::account::{Security, ServerConfig};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

use crate::{MAX_MESSAGE_BYTES, MailError, tls};

pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);
/// Linha de status ou de lista (RFC 2449 permite até 512 octetos; folga para servidores reais).
const MAX_STATUS_LINE: usize = 4096;
/// Linha de mensagem: limite defensivo contra servidor que nunca manda CRLF.
const MAX_BODY_LINE: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UidlEntry {
    pub msgno: u32,
    pub uidl: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UidlList {
    pub entries: Vec<UidlEntry>,
    /// Falso se algum UIDL repete ou foge do formato da RFC 1939. Sem UIDL
    /// confiável a conta nunca poderá ter remoção remota.
    pub reliable: bool,
}

pub struct Pop3<S> {
    io: BufReader<S>,
}

pub type Pop3Session = Pop3<TlsStream<TcpStream>>;

fn valid_uidl(u: &str) -> bool {
    (1..=70).contains(&u.len()) && u.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

async fn timed<T>(f: impl Future<Output = Result<T, MailError>>) -> Result<T, MailError> {
    tokio::time::timeout(COMMAND_TIMEOUT, f)
        .await
        .map_err(|_| MailError::Timeout)?
}

impl<S: AsyncRead + AsyncWrite + Unpin> Pop3<S> {
    fn new(stream: S) -> Pop3<S> {
        Pop3 {
            io: BufReader::new(stream),
        }
    }

    /// Lê uma linha até LF, sem o CRLF final. Erro se passar de `max`.
    async fn line(&mut self, max: usize) -> Result<Vec<u8>, MailError> {
        let mut out = Vec::new();
        loop {
            let buf = self.io.fill_buf().await.map_err(MailError::io)?;
            if buf.is_empty() {
                return Err(MailError::ConnectionLost);
            }
            let (take, done) = match buf.iter().position(|b| *b == b'\n') {
                Some(i) => (i + 1, true),
                None => (buf.len(), false),
            };
            if out.len() + take > max + 2 {
                return Err(MailError::Protocol("pop3: linha longa demais"));
            }
            out.extend_from_slice(&buf[..take]);
            self.io.consume(take);
            if done {
                break;
            }
        }
        if out.ends_with(b"\n") {
            out.pop();
        }
        if out.ends_with(b"\r") {
            out.pop();
        }
        Ok(out)
    }

    /// Lê `+OK ...` e devolve o resto da linha; `-ERR` vira erro.
    async fn status(&mut self) -> Result<String, MailError> {
        let l = self.line(MAX_STATUS_LINE).await?;
        if l.starts_with(b"+OK") {
            Ok(String::from_utf8_lossy(&l[3..]).trim().to_string())
        } else if l.starts_with(b"-ERR") {
            Err(MailError::Protocol("pop3: comando recusado"))
        } else {
            Err(MailError::Protocol("pop3: resposta inválida"))
        }
    }

    async fn send(&mut self, cmd: &str) -> Result<(), MailError> {
        let w = self.io.get_mut();
        w.write_all(cmd.as_bytes()).await.map_err(MailError::io)?;
        w.write_all(b"\r\n").await.map_err(MailError::io)?;
        w.flush().await.map_err(MailError::io)
    }

    async fn command(&mut self, cmd: &str) -> Result<String, MailError> {
        self.send(cmd).await?;
        self.status().await
    }

    /// Lê o corpo multilinha até `.` sozinho, desfazendo o dot-stuffing.
    /// As linhas voltam terminadas em CRLF.
    async fn multiline(&mut self, max_line: usize, max_total: usize) -> Result<Vec<u8>, MailError> {
        let mut out = Vec::new();
        loop {
            let l = self.line(max_line).await?;
            if l == b"." {
                return Ok(out);
            }
            let data = if l.starts_with(b".") { &l[1..] } else { &l[..] };
            if out.len() + data.len() + 2 > max_total {
                return Err(MailError::TooLarge);
            }
            out.extend_from_slice(data);
            out.extend_from_slice(b"\r\n");
        }
    }

    async fn capa(&mut self) -> Result<Option<Vec<String>>, MailError> {
        self.send("CAPA").await?;
        match self.status().await {
            Ok(_) => {
                let body = self.multiline(MAX_STATUS_LINE, 64 * 1024).await?;
                Ok(Some(
                    String::from_utf8_lossy(&body)
                        .lines()
                        .map(|l| l.trim().to_ascii_uppercase())
                        .collect(),
                ))
            }
            // Servidor antigo sem CAPA.
            Err(MailError::Protocol(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    async fn login(&mut self, user: &str, password: &str) -> Result<(), MailError> {
        if user.contains(['\r', '\n']) || password.contains(['\r', '\n']) {
            return Err(MailError::InvalidConfig("credenciais"));
        }
        self.command(&format!("USER {user}"))
            .await
            .map_err(|e| match e {
                MailError::Protocol(_) => MailError::Auth,
                o => o,
            })?;
        self.command(&format!("PASS {password}"))
            .await
            .map_err(|e| match e {
                MailError::Protocol(_) => MailError::Auth,
                o => o,
            })?;
        Ok(())
    }

    /// (quantidade, octetos)
    pub async fn stat(&mut self) -> Result<(u32, u64), MailError> {
        timed(async {
            let s = self.command("STAT").await?;
            let mut it = s.split_ascii_whitespace();
            let n = it.next().and_then(|v| v.parse().ok());
            let sz = it.next().and_then(|v| v.parse().ok());
            match (n, sz) {
                (Some(n), Some(sz)) => Ok((n, sz)),
                _ => Err(MailError::Protocol("pop3: STAT inválido")),
            }
        })
        .await
    }

    pub async fn uidl(&mut self) -> Result<UidlList, MailError> {
        timed(async {
            self.command("UIDL")
                .await
                .map_err(|_| MailError::Protocol("pop3: servidor sem UIDL"))?;
            let body = self.multiline(MAX_STATUS_LINE, 64 * 1024 * 1024).await?;
            let text = String::from_utf8_lossy(&body);
            let mut entries = Vec::new();
            let mut seen = HashSet::new();
            let mut reliable = true;
            for l in text.lines() {
                let mut it = l.split_ascii_whitespace();
                let (Some(n), Some(u), None) = (it.next(), it.next(), it.next()) else {
                    return Err(MailError::Protocol("pop3: UIDL inválido"));
                };
                let msgno: u32 = n
                    .parse()
                    .map_err(|_| MailError::Protocol("pop3: UIDL inválido"))?;
                if !valid_uidl(u) || !seen.insert(u.to_string()) {
                    reliable = false;
                }
                entries.push(UidlEntry {
                    msgno,
                    uidl: u.to_string(),
                });
            }
            Ok(UidlList { entries, reliable })
        })
        .await
    }

    /// Tamanhos por número de mensagem.
    pub async fn list(&mut self) -> Result<Vec<(u32, u64)>, MailError> {
        timed(async {
            self.command("LIST").await?;
            let body = self.multiline(MAX_STATUS_LINE, 64 * 1024 * 1024).await?;
            String::from_utf8_lossy(&body)
                .lines()
                .map(|l| {
                    let mut it = l.split_ascii_whitespace();
                    match (
                        it.next().and_then(|v| v.parse().ok()),
                        it.next().and_then(|v| v.parse().ok()),
                    ) {
                        (Some(n), Some(s)) => Ok((n, s)),
                        _ => Err(MailError::Protocol("pop3: LIST inválido")),
                    }
                })
                .collect()
        })
        .await
    }

    /// Baixa a mensagem completa (bytes originais, CRLF, sem dot-stuffing).
    pub async fn retr(&mut self, msgno: u32) -> Result<Vec<u8>, MailError> {
        timed(async {
            self.command(&format!("RETR {msgno}")).await?;
            self.multiline(MAX_BODY_LINE, MAX_MESSAGE_BYTES).await
        })
        .await
    }

    /// Marca para remoção. Só vale com [`Self::commit`]: fechar a conexão
    /// sem QUIT mantém a mensagem (RFC 1939 §6).
    pub async fn dele(&mut self, msgno: u32) -> Result<(), MailError> {
        timed(self.command(&format!("DELE {msgno}")))
            .await
            .map(|_| ())
    }

    /// QUIT com resposta: `Ok` = o servidor aplicou os DELE. Qualquer erro
    /// deixa o resultado incerto, e o UIDL da próxima sessão decide.
    pub async fn commit(mut self) -> Result<(), MailError> {
        timed(self.command("QUIT")).await.map(|_| ())
    }

    /// Encerra. Sem DELE na sessão, o servidor não remove nada.
    pub async fn quit(mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(5), self.command("QUIT")).await;
    }
}

impl Pop3Session {
    pub async fn connect(cfg: &ServerConfig, password: &str) -> Result<Pop3Session, MailError> {
        let mut session = match cfg.security {
            Security::Tls => {
                let stream = tls::connect(&cfg.host, cfg.port, &cfg.trust).await?;
                let mut p = Pop3::new(stream);
                timed(p.status()).await?;
                p
            }
            Security::StartTls => {
                let tcp = tls::tcp(&cfg.host, cfg.port).await?;
                let mut plain = Pop3::new(tcp);
                timed(plain.status()).await?;
                if let Some(caps) = timed(plain.capa()).await?
                    && !caps.iter().any(|c| c == "STLS")
                {
                    return Err(MailError::StartTlsUnavailable);
                }
                timed(plain.command("STLS")).await.map_err(|e| match e {
                    MailError::Protocol(_) => MailError::StartTlsUnavailable,
                    o => o,
                })?;
                // Bytes recebidos em texto depois do +OK seriam injeção: recusar.
                if !plain.io.buffer().is_empty() {
                    return Err(MailError::Protocol("pop3: dados após STLS"));
                }
                let stream = tls::upgrade(plain.io.into_inner(), &cfg.host, &cfg.trust).await?;
                Pop3::new(stream)
            }
        };
        timed(session.login(&cfg.username, password)).await?;
        Ok(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, duplex};

    async fn scripted(
        server_out: &'static [u8],
    ) -> (Pop3<tokio::io::DuplexStream>, tokio::io::DuplexStream) {
        let (a, mut b) = duplex(1 << 20);
        b.write_all(server_out).await.unwrap();
        (Pop3::new(a), b)
    }

    #[tokio::test]
    async fn retr_unstuffs_dots_and_keeps_crlf() {
        let (mut p, mut srv) =
            scripted(b"+OK 30 octets\r\nSubject: x\r\n\r\n..linha\r\n..\r\nfim\r\n.\r\n").await;
        let msg = p.retr(1).await.unwrap();
        assert_eq!(msg, b"Subject: x\r\n\r\n.linha\r\n.\r\nfim\r\n");
        let mut sent = vec![0; 8];
        srv.read_exact(&mut sent).await.unwrap();
        assert_eq!(&sent, b"RETR 1\r\n");
    }

    #[tokio::test]
    async fn uidl_detects_duplicates_and_bad_ids() {
        let (mut p, _srv) = scripted(b"+OK\r\n1 abc\r\n2 def\r\n.\r\n").await;
        let l = p.uidl().await.unwrap();
        assert!(l.reliable);
        assert_eq!(
            l.entries[1],
            UidlEntry {
                msgno: 2,
                uidl: "def".into()
            }
        );

        let (mut p, _srv) = scripted(b"+OK\r\n1 abc\r\n2 abc\r\n.\r\n").await;
        assert!(!p.uidl().await.unwrap().reliable);

        let (mut p, _srv) = scripted(b"-ERR nope\r\n").await;
        assert_eq!(
            p.uidl().await.unwrap_err(),
            MailError::Protocol("pop3: servidor sem UIDL")
        );
    }

    #[tokio::test]
    async fn bad_password_is_auth_error_and_crlf_rejected() {
        let (mut p, _srv) = scripted(b"+OK\r\n-ERR senha\r\n").await;
        assert_eq!(p.login("u", "p").await.unwrap_err(), MailError::Auth);
        let (mut p, _srv) = scripted(b"").await;
        assert_eq!(
            p.login("u", "p\r\nDELE 1").await.unwrap_err(),
            MailError::InvalidConfig("credenciais")
        );
    }

    #[tokio::test]
    async fn eof_and_overlong_lines_fail() {
        let (mut p, srv) = scripted(b"+OK\r\nSubject").await;
        drop(srv);
        assert_eq!(p.retr(1).await.unwrap_err(), MailError::ConnectionLost);

        let long: &'static [u8] = Box::leak(vec![b'a'; MAX_STATUS_LINE + 10].into_boxed_slice());
        let (mut p, _srv) = scripted(long).await;
        assert!(matches!(p.stat().await, Err(MailError::Protocol(_))));
    }

    #[tokio::test]
    async fn stat_and_list_parse() {
        let (mut p, _srv) = scripted(b"+OK 2 300\r\n+OK\r\n1 100\r\n2 200\r\n.\r\n").await;
        assert_eq!(p.stat().await.unwrap(), (2, 300));
        assert_eq!(p.list().await.unwrap(), vec![(1, 100), (2, 200)]);
    }
}
