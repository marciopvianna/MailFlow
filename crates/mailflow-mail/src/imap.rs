//! Cliente IMAP (async-imap sobre rustls).
//!
//! Regras desta camada:
//! - a sincronização abre as pastas com EXAMINE (somente leitura): nunca
//!   altera flags nem pode provocar EXPUNGE;
//! - corpo baixado com `BODY.PEEK[]`, que não marca `\Seen`;
//! - escrita só por ação do usuário (ADR 0019) e em UIDs exatos: `\Seen` com
//!   UID STORE e mudança de pasta com UID MOVE. Não existem EXPUNGE, CLOSE,
//!   DELETE nem `\Deleted` aqui.

use std::collections::HashMap;
use std::pin::pin;
use std::time::Duration;

use async_imap::types::{Flag, NameAttribute};
use async_imap::{Client, Session};
use futures_util::TryStreamExt;
use mailflow_core::account::{Security, ServerConfig};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

use crate::{MAX_MESSAGE_BYTES, MailError, tls};

/// Tempo máximo de um comando comum (FETCH de lote incluso).
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);

/// Quanto esperar pela resposta do LOGOUT antes de só fechar a conexão.
const LOGOUT_WAIT: Duration = Duration::from_secs(1);

type Stream = TlsStream<TcpStream>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailboxRole {
    Inbox,
    Sent,
    Drafts,
    Archive,
    Junk,
    Trash,
    All,
    Flagged,
}

impl MailboxRole {
    pub fn as_str(self) -> &'static str {
        match self {
            MailboxRole::Inbox => "inbox",
            MailboxRole::Sent => "sent",
            MailboxRole::Drafts => "drafts",
            MailboxRole::Archive => "archive",
            MailboxRole::Junk => "junk",
            MailboxRole::Trash => "trash",
            MailboxRole::All => "all",
            MailboxRole::Flagged => "flagged",
        }
    }

    pub fn parse(s: &str) -> Option<MailboxRole> {
        Some(match s {
            "inbox" => MailboxRole::Inbox,
            "sent" => MailboxRole::Sent,
            "drafts" => MailboxRole::Drafts,
            "archive" => MailboxRole::Archive,
            "junk" => MailboxRole::Junk,
            "trash" => MailboxRole::Trash,
            "all" => MailboxRole::All,
            "flagged" => MailboxRole::Flagged,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteMailbox {
    /// Nome bruto do servidor (UTF-7 modificado), usado nos comandos.
    pub name: String,
    pub delimiter: Option<String>,
    pub role: Option<MailboxRole>,
    pub selectable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MailboxState {
    pub uid_validity: u32,
    pub uid_next: Option<u32>,
    pub exists: u32,
    /// HIGHESTMODSEQ (RFC 7162): muda quando qualquer marca da pasta muda.
    pub modseq: Option<u64>,
}

/// Extensões do servidor que mudam a sincronização.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Features {
    /// X-GM-EXT-1: X-GM-MSGID e "Todos os e-mails".
    pub gmail: bool,
    /// RFC 5819: estado de todas as pastas num comando.
    pub list_status: bool,
    /// RFC 6154: papéis das pastas (Enviados, Spam…) no LIST estendido.
    pub special_use: bool,
    /// RFC 6851: MOVE, sem o qual nada é movido.
    pub mv: bool,
    /// RFC 7162: o servidor diz quais marcas mudaram.
    pub condstore: bool,
    /// RFC 4315: UID EXPUNGE, que apaga só os UIDs pedidos.
    pub uidplus: bool,
    /// RFC 2177: o servidor avisa o que chega.
    pub idle: bool,
}

fn status_items(condstore: bool) -> &'static str {
    if condstore {
        "MESSAGES UIDNEXT UIDVALIDITY HIGHESTMODSEQ"
    } else {
        "MESSAGES UIDNEXT UIDVALIDITY"
    }
}

/// Flags de sistema como máscara de bits (palavras-chave ficam para depois).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flags(pub u8);

impl Flags {
    pub const SEEN: u8 = 1;
    pub const ANSWERED: u8 = 2;
    pub const FLAGGED: u8 = 4;
    pub const DELETED: u8 = 8;
    pub const DRAFT: u8 = 16;

    pub fn has(self, bit: u8) -> bool {
        self.0 & bit != 0
    }

    fn from_iter<'a>(it: impl Iterator<Item = Flag<'a>>) -> Flags {
        let mut v = 0;
        for f in it {
            v |= match f {
                Flag::Seen => Flags::SEEN,
                Flag::Answered => Flags::ANSWERED,
                Flag::Flagged => Flags::FLAGGED,
                Flag::Deleted => Flags::DELETED,
                Flag::Draft => Flags::DRAFT,
                _ => 0,
            };
        }
        Flags(v)
    }

    /// Lista para APPEND, ex.: `(\Seen)`.
    pub fn imap_list(self) -> String {
        let mut parts = Vec::new();
        for (bit, name) in [
            (Flags::SEEN, "\\Seen"),
            (Flags::ANSWERED, "\\Answered"),
            (Flags::FLAGGED, "\\Flagged"),
            (Flags::DRAFT, "\\Draft"),
        ] {
            if self.has(bit) {
                parts.push(name);
            }
        }
        format!("({})", parts.join(" "))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteMeta {
    pub uid: u32,
    /// RFC822.SIZE como o servidor informa. Só estimativa: há servidores que
    /// contam errado (o GreenMail conta só o corpo). Nunca usar para validar bytes.
    pub size: Option<u32>,
    pub flags: Flags,
    /// X-GM-MSGID (só Gmail, quando pedido): mesmo valor em todos os marcadores.
    pub gm_msgid: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct RemoteMessage {
    pub uid: u32,
    pub flags: Flags,
    /// Segundos Unix (INTERNALDATE), se o servidor informou.
    pub internal_date: Option<i64>,
    /// X-GM-MSGID (só Gmail, quando pedido).
    pub gm_msgid: Option<u64>,
    pub raw: Vec<u8>,
}

fn map_err(e: async_imap::error::Error) -> MailError {
    use async_imap::error::Error as E;
    match e {
        E::Io(io) => MailError::io(io),
        E::ConnectionLost => MailError::ConnectionLost,
        E::No(_) | E::Bad(_) => MailError::Protocol("imap: comando recusado"),
        E::Validate(_) => MailError::InvalidConfig("nome de pasta"),
        _ => MailError::Protocol("imap"),
    }
}

async fn timed<T, F>(f: F) -> Result<T, MailError>
where
    F: Future<Output = Result<T, async_imap::error::Error>>,
{
    tokio::time::timeout(COMMAND_TIMEOUT, f)
        .await
        .map_err(|_| MailError::Timeout)?
        .map_err(map_err)
}

/// Lê a saudação inicial e confere que não é BYE.
async fn greeting<T>(client: &mut Client<T>) -> Result<(), MailError>
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + std::fmt::Debug + Send,
{
    let g = tokio::time::timeout(tls::CONNECT_TIMEOUT, client.read_response())
        .await
        .map_err(|_| MailError::Timeout)?
        .map_err(MailError::io)?
        .ok_or(MailError::ConnectionLost)?;
    match g.parsed() {
        async_imap::imap_proto::Response::Data {
            status: async_imap::imap_proto::Status::Ok | async_imap::imap_proto::Status::PreAuth,
            ..
        } => Ok(()),
        _ => Err(MailError::Protocol("imap: saudação")),
    }
}

/// Compacta UIDs em um conjunto IMAP (`1:5,7,9:12`). A entrada não precisa estar ordenada.
pub fn uid_set(uids: &[u32]) -> String {
    let mut v = uids.to_vec();
    v.sort_unstable();
    v.dedup();
    let mut out = String::new();
    let mut i = 0;
    while i < v.len() {
        let start = v[i];
        let mut end = start;
        while i + 1 < v.len() && v[i + 1] == end + 1 {
            i += 1;
            end = v[i];
        }
        if !out.is_empty() {
            out.push(',');
        }
        if start == end {
            out.push_str(&start.to_string());
        } else {
            out.push_str(&format!("{start}:{end}"));
        }
        i += 1;
    }
    out
}

fn remote_mailbox(
    name: &str,
    delimiter: Option<&str>,
    attributes: &[NameAttribute<'_>],
) -> RemoteMailbox {
    let mut role = None;
    let mut selectable = true;
    for a in attributes {
        match a {
            NameAttribute::NoSelect => selectable = false,
            NameAttribute::Sent => role = Some(MailboxRole::Sent),
            NameAttribute::Drafts => role = Some(MailboxRole::Drafts),
            NameAttribute::Archive => role = Some(MailboxRole::Archive),
            NameAttribute::Junk => role = Some(MailboxRole::Junk),
            NameAttribute::Trash => role = Some(MailboxRole::Trash),
            NameAttribute::All => role = Some(MailboxRole::All),
            NameAttribute::Flagged => role = Some(MailboxRole::Flagged),
            NameAttribute::Extension(x) if x.eq_ignore_ascii_case("\\NonExistent") => {
                selectable = false
            }
            _ => {}
        }
    }
    if name.eq_ignore_ascii_case("INBOX") {
        role = Some(MailboxRole::Inbox);
    }
    RemoteMailbox {
        name: name.to_string(),
        delimiter: delimiter.map(str::to_string),
        role,
        selectable,
    }
}

/// Pastas e o estado de cada uma, por nome.
pub type ListedState = (Vec<RemoteMailbox>, HashMap<String, MailboxState>);

pub struct ImapSession {
    inner: Session<Stream>,
}

impl ImapSession {
    /// Conecta, protege com TLS (implícito ou STARTTLS obrigatório) e autentica.
    pub async fn connect(cfg: &ServerConfig, password: &str) -> Result<ImapSession, MailError> {
        let client = match cfg.security {
            Security::Tls => {
                let stream = tls::connect(&cfg.host, cfg.port, &cfg.trust).await?;
                let mut c = Client::new(stream);
                greeting(&mut c).await?;
                c
            }
            Security::StartTls => {
                let tcp = tls::tcp(&cfg.host, cfg.port).await?;
                let mut plain = Client::new(tcp);
                greeting(&mut plain).await?;
                // Sem STARTTLS o servidor responde NO/BAD: nunca seguir sem TLS.
                timed(plain.run_command_and_check_ok("STARTTLS", None))
                    .await
                    .map_err(|e| match e {
                        MailError::Protocol(_) => MailError::StartTlsUnavailable,
                        other => other,
                    })?;
                let stream = tls::upgrade(plain.into_inner(), &cfg.host, &cfg.trust).await?;
                Client::new(stream)
            }
        };
        let login = tokio::time::timeout(COMMAND_TIMEOUT, client.login(&cfg.username, password))
            .await
            .map_err(|_| MailError::Timeout)?;
        match login {
            Ok(inner) => Ok(ImapSession { inner }),
            Err((async_imap::error::Error::No(_), _)) => Err(MailError::Auth),
            Err((e, _)) => Err(map_err(e)),
        }
    }

    pub async fn list_mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, MailError> {
        let names: Vec<_> = timed(async {
            let s = self.inner.list(Some(""), Some("*")).await?;
            pin!(s).try_collect::<Vec<_>>().await
        })
        .await?;
        let mut out: Vec<RemoteMailbox> = names
            .iter()
            .map(|n| remote_mailbox(n.name(), n.delimiter(), n.attributes()))
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    /// Abre a pasta só para leitura.
    pub async fn examine(&mut self, mailbox: &str) -> Result<MailboxState, MailError> {
        let mb = timed(self.inner.examine(mailbox))
            .await
            .map_err(|e| match e {
                MailError::Protocol(_) => MailError::MailboxNotFound,
                other => other,
            })?;
        let uid_validity = mb
            .uid_validity
            .ok_or(MailError::Protocol("imap: sem UIDVALIDITY"))?;
        Ok(MailboxState {
            uid_validity,
            uid_next: mb.uid_next,
            exists: mb.exists,
            modseq: mb.highest_modseq.filter(|m| *m > 0),
        })
    }

    /// Abre a pasta para escrita. Só para as ações do usuário.
    pub async fn select(&mut self, mailbox: &str) -> Result<MailboxState, MailError> {
        let mb = timed(self.inner.select(mailbox))
            .await
            .map_err(|e| match e {
                MailError::Protocol(_) => MailError::MailboxNotFound,
                other => other,
            })?;
        Ok(MailboxState {
            uid_validity: mb
                .uid_validity
                .ok_or(MailError::Protocol("imap: sem UIDVALIDITY"))?,
            uid_next: mb.uid_next,
            exists: mb.exists,
            modseq: mb.highest_modseq.filter(|m| *m > 0),
        })
    }

    /// Quais destes UIDs ainda estão na pasta aberta.
    pub async fn existing(&mut self, uids: &[u32]) -> Result<Vec<u32>, MailError> {
        let set = timed(self.inner.uid_search(format!("UID {}", uid_set(uids)))).await?;
        Ok(uids.iter().copied().filter(|u| set.contains(u)).collect())
    }

    /// Marca como lida ou não lida na pasta aberta com [`Self::select`].
    pub async fn set_seen(&mut self, uids: &[u32], seen: bool) -> Result<(), MailError> {
        self.set_flag(uids, "\\Seen", seen).await
    }

    /// Põe ou tira a estrela na pasta aberta com [`Self::select`].
    pub async fn set_star(&mut self, uids: &[u32], on: bool) -> Result<(), MailError> {
        self.set_flag(uids, "\\Flagged", on).await
    }

    async fn set_flag(
        &mut self,
        uids: &[u32],
        flag: &'static str,
        on: bool,
    ) -> Result<(), MailError> {
        let query = format!("{}FLAGS.SILENT ({flag})", if on { '+' } else { '-' });
        timed(async {
            let s = self.inner.uid_store(uid_set(uids), query).await?;
            pin!(s).try_collect::<Vec<_>>().await
        })
        .await
        .map(|_| ())
    }

    /// Move da pasta aberta para `mailbox` num comando atômico por mensagem.
    pub async fn move_to(&mut self, uids: &[u32], mailbox: &str) -> Result<(), MailError> {
        timed(self.inner.uid_mv(uid_set(uids), mailbox)).await
    }

    /// Apaga estes UIDs da pasta aberta, só pela política de retenção
    /// (ADR 0022). Usa apenas `UID EXPUNGE` com a lista: EXPUNGE comum levaria
    /// também o que outros programas marcaram. O chamador confere o resultado
    /// com [`Self::existing`]. Erro não passageiro desfaz a marca.
    pub async fn remove_exact(&mut self, uids: &[u32]) -> Result<(), MailError> {
        if uids.is_empty() {
            return Ok(());
        }
        if !self.features().await?.uidplus {
            return Err(MailError::ExactRemovalUnsupported);
        }
        let set = uid_set(uids);
        let result = timed(async {
            {
                let s = self
                    .inner
                    .uid_store(&set, "+FLAGS.SILENT (\\Deleted)")
                    .await?;
                pin!(s).try_collect::<Vec<_>>().await?;
            }
            let s = self.inner.uid_expunge(&set).await?;
            pin!(s).try_collect::<Vec<_>>().await
        })
        .await;
        match result {
            Ok(_) => Ok(()),
            Err(e) => {
                if !e.is_transient() {
                    let _ = self.keep(uids).await;
                }
                Err(e)
            }
        }
    }

    /// Tira a marca de apagada de uma remoção que não se completou.
    pub async fn keep(&mut self, uids: &[u32]) -> Result<(), MailError> {
        if uids.is_empty() {
            return Ok(());
        }
        timed(async {
            let s = self
                .inner
                .uid_store(uid_set(uids), "-FLAGS.SILENT (\\Deleted)")
                .await?;
            pin!(s).try_collect::<Vec<_>>().await
        })
        .await
        .map(|_| ())
    }

    /// No Gmail, copiar de "Todos os e-mails" só acrescenta o marcador.
    pub async fn add_label(&mut self, uids: &[u32], mailbox: &str) -> Result<(), MailError> {
        timed(self.inner.uid_copy(uid_set(uids), mailbox)).await
    }

    /// Todos os UIDs com valor >= `from` na pasta aberta, em ordem crescente.
    pub async fn uids_from(&mut self, from: u32) -> Result<Vec<u32>, MailError> {
        let from = from.max(1);
        let set = timed(self.inner.uid_search(format!("UID {from}:*"))).await?;
        // `n:*` devolve o maior UID mesmo quando ele é menor que n.
        let mut v: Vec<u32> = set.into_iter().filter(|u| *u >= from).collect();
        v.sort_unstable();
        Ok(v)
    }

    /// O servidor anuncia as extensões do Gmail (X-GM-EXT-1)?
    pub async fn is_gmail(&mut self) -> Result<bool, MailError> {
        Ok(self.features().await?.gmail)
    }

    pub async fn features(&mut self) -> Result<Features, MailError> {
        let caps = timed(self.inner.capabilities()).await?;
        Ok(Features {
            gmail: caps.has_str("X-GM-EXT-1"),
            list_status: caps.has_str("LIST-STATUS"),
            special_use: caps.has_str("SPECIAL-USE"),
            mv: caps.has_str("MOVE"),
            condstore: caps.has_str("CONDSTORE"),
            uidplus: caps.has_str("UIDPLUS"),
            idle: caps.has_str("IDLE"),
        })
    }

    /// Estado das pastas sem abrir nenhuma. Com LIST-STATUS (RFC 5819), um
    /// comando só para todas; sem ele, um STATUS por pasta. Pasta que o
    /// servidor não informou por completo fica fora do mapa. Chamar antes de
    /// abrir uma pasta: STATUS na pasta aberta não é confiável (RFC 3501 §6.3.10).
    pub async fn statuses(
        &mut self,
        names: &[&str],
        features: Features,
    ) -> Result<HashMap<String, MailboxState>, MailError> {
        if features.list_status
            && let Some((_, all)) = timed(self.list_status("", features.condstore)).await?
        {
            return Ok(all);
        }
        let mut out = HashMap::new();
        for name in names {
            match timed(
                self.inner
                    .status(name, format!("({})", status_items(features.condstore))),
            )
            .await
            {
                Ok(m) => {
                    if let (Some(uid_validity), Some(uid_next)) = (m.uid_validity, m.uid_next) {
                        out.insert(
                            name.to_string(),
                            MailboxState {
                                uid_validity,
                                uid_next: Some(uid_next),
                                exists: m.exists,
                                modseq: m.highest_modseq.filter(|m| *m > 0),
                            },
                        );
                    }
                }
                // Recusado para esta pasta: ela será aberta normalmente.
                Err(MailError::Protocol(_) | MailError::InvalidConfig(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    /// Lista e estado das pastas num comando só (RFC 5258, 5819 e 6154).
    /// `None` se o servidor não tiver as extensões, recusar, ou não marcar
    /// nenhuma pasta especial: aí vale o LIST comum, para nunca perder papéis.
    pub async fn list_with_states(
        &mut self,
        features: Features,
    ) -> Result<Option<ListedState>, MailError> {
        if !(features.list_status && features.special_use) {
            return Ok(None);
        }
        let Some((mut boxes, states)) =
            timed(self.list_status("SPECIAL-USE ", features.condstore)).await?
        else {
            return Ok(None);
        };
        if !boxes
            .iter()
            .any(|b| b.role.is_some_and(|r| r != MailboxRole::Inbox))
        {
            return Ok(None);
        }
        boxes.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Some((boxes, states)))
    }

    /// `None` se o servidor recusar o comando.
    async fn list_status(
        &mut self,
        also: &str,
        condstore: bool,
    ) -> Result<Option<ListedState>, async_imap::error::Error> {
        use async_imap::imap_proto::{MailboxDatum, Response, Status, StatusAttribute};
        let id = self
            .inner
            .run_command(format!(
                "LIST \"\" \"*\" RETURN ({also}STATUS ({}))",
                status_items(condstore)
            ))
            .await?;
        let mut boxes = Vec::new();
        let mut states = HashMap::new();
        loop {
            let Some(r) = self.inner.read_response().await? else {
                return Err(async_imap::error::Error::ConnectionLost);
            };
            match r.parsed() {
                Response::Done { tag, status, .. } if *tag == id => {
                    return Ok((*status == Status::Ok).then_some((boxes, states)));
                }
                Response::MailboxData(MailboxDatum::List(m)) => {
                    boxes.push(remote_mailbox(
                        &m.name,
                        m.delimiter.as_deref(),
                        &m.name_attributes,
                    ));
                }
                Response::MailboxData(MailboxDatum::Status { mailbox, status }) => {
                    let (mut validity, mut next, mut exists, mut modseq) = (None, None, None, None);
                    for a in status {
                        match a {
                            StatusAttribute::UidValidity(v) => validity = Some(*v),
                            StatusAttribute::UidNext(v) => next = Some(*v),
                            StatusAttribute::Messages(v) => exists = Some(*v),
                            StatusAttribute::HighestModSeq(v) => modseq = Some(*v),
                            _ => {}
                        }
                    }
                    if let (Some(uid_validity), Some(_), Some(exists)) = (validity, next, exists) {
                        states.insert(
                            mailbox.to_string(),
                            MailboxState {
                                uid_validity,
                                uid_next: next,
                                exists,
                                modseq: modseq.filter(|m| *m > 0),
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    }

    /// Tamanho e flags dos UIDs pedidos (sem corpo). Com `gmail`, também o X-GM-MSGID.
    pub async fn fetch_meta(
        &mut self,
        uids: &[u32],
        gmail: bool,
    ) -> Result<Vec<RemoteMeta>, MailError> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let set = uid_set(uids);
        let query = if gmail {
            "(UID FLAGS RFC822.SIZE X-GM-MSGID)"
        } else {
            "(UID FLAGS RFC822.SIZE)"
        };
        let fetches: Vec<_> = timed(async {
            let s = self.inner.uid_fetch(&set, query).await?;
            pin!(s).try_collect::<Vec<_>>().await
        })
        .await?;
        let mut out: Vec<RemoteMeta> = fetches
            .iter()
            .filter_map(|f| {
                Some(RemoteMeta {
                    uid: f.uid?,
                    size: f.size,
                    flags: Flags::from_iter(f.flags()),
                    gm_msgid: f.gmail_msg_id().copied(),
                })
            })
            .collect();
        out.sort_by_key(|m| m.uid);
        Ok(out)
    }

    /// Só (UID, marcas). Sem `uids`, a pasta inteira a partir de `since`
    /// (CHANGEDSINCE, só com CONDSTORE).
    pub async fn fetch_flags(
        &mut self,
        uids: Option<&[u32]>,
        since: Option<u64>,
    ) -> Result<Vec<(u32, u8)>, MailError> {
        let set = uids.map_or_else(|| "1:*".to_string(), uid_set);
        if set.is_empty() {
            return Ok(Vec::new());
        }
        let query = match since {
            Some(m) => format!("(UID FLAGS) (CHANGEDSINCE {m})"),
            None => "(UID FLAGS)".to_string(),
        };
        let fetches: Vec<_> = timed(async {
            let s = self.inner.uid_fetch(&set, &query).await?;
            pin!(s).try_collect::<Vec<_>>().await
        })
        .await?;
        Ok(fetches
            .iter()
            .filter_map(|f| Some((f.uid?, Flags::from_iter(f.flags()).0)))
            .collect())
    }

    /// Baixa as mensagens completas sem marcar como lidas. UIDs que sumiram
    /// do servidor entre a listagem e o FETCH simplesmente não voltam.
    pub async fn fetch_messages(
        &mut self,
        uids: &[u32],
        gmail: bool,
    ) -> Result<Vec<RemoteMessage>, MailError> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let set = uid_set(uids);
        let query = if gmail {
            "(UID FLAGS INTERNALDATE X-GM-MSGID BODY.PEEK[])"
        } else {
            "(UID FLAGS INTERNALDATE BODY.PEEK[])"
        };
        let fetches: Vec<_> = timed(async {
            let s = self.inner.uid_fetch(&set, query).await?;
            pin!(s).try_collect::<Vec<_>>().await
        })
        .await?;
        let mut out = Vec::with_capacity(fetches.len());
        for f in &fetches {
            let (Some(uid), Some(body)) = (f.uid, f.body()) else {
                continue;
            };
            if body.len() > MAX_MESSAGE_BYTES {
                return Err(MailError::TooLarge);
            }
            out.push(RemoteMessage {
                uid,
                flags: Flags::from_iter(f.flags()),
                internal_date: f.internal_date().map(|d| d.timestamp()),
                gm_msgid: f.gmail_msg_id().copied(),
                raw: body.to_vec(),
            });
        }
        out.sort_by_key(|m| m.uid);
        Ok(out)
    }

    /// Só (UID, X-GM-MSGID) dos UIDs pedidos: metadado leve, sem corpo.
    pub async fn fetch_gm_ids(&mut self, uids: &[u32]) -> Result<Vec<(u32, u64)>, MailError> {
        let mut out = Vec::with_capacity(uids.len());
        for chunk in uids.chunks(1000) {
            let set = uid_set(chunk);
            let fetches: Vec<_> = timed(async {
                let s = self.inner.uid_fetch(&set, "(UID X-GM-MSGID)").await?;
                pin!(s).try_collect::<Vec<_>>().await
            })
            .await?;
            out.extend(
                fetches
                    .iter()
                    .filter_map(|f| Some((f.uid?, *f.gmail_msg_id()?))),
            );
        }
        Ok(out)
    }

    /// Guarda uma mensagem na pasta (cópia de enviados). Não abre a pasta.
    pub async fn append(
        &mut self,
        mailbox: &str,
        flags: Flags,
        raw: &[u8],
    ) -> Result<(), MailError> {
        let list = flags.imap_list();
        timed(self.inner.append(mailbox, Some(&list), None, raw))
            .await
            .map_err(|e| match e {
                MailError::Protocol(_) => MailError::MailboxNotFound,
                other => other,
            })
    }

    /// Espera o servidor avisar mudança na pasta aberta (IDLE, RFC 2177).
    /// `false` = `limit` se passou sem aviso.
    pub async fn wait_change(self, limit: Duration) -> Result<(ImapSession, bool), MailError> {
        use async_imap::extensions::idle::IdleResponse;
        let mut idle = self.inner.idle();
        timed(idle.init()).await?;
        let changed = {
            let (wait, _stop) = idle.wait_with_timeout(limit);
            match wait.await.map_err(map_err)? {
                IdleResponse::NewData(_) => true,
                IdleResponse::Timeout => false,
                // Sem ninguém para interromper, isto é a conexão que caiu.
                IdleResponse::ManualInterrupt => {
                    return Err(MailError::Connect("conexão encerrada".into()));
                }
            }
        };
        let inner = timed(idle.done()).await?;
        Ok((ImapSession { inner }, changed))
    }

    /// Despedida por educação: nada depende da resposta, então não se espera.
    pub async fn logout(mut self) {
        let _ = tokio::time::timeout(LOGOUT_WAIT, self.inner.logout()).await;
    }
}

/// Decodifica um nome de pasta IMAP em UTF-7 modificado (RFC 3501 §5.1.3):
/// `&` + base64 (`,` no lugar de `/`) de UTF-16BE + `-`; `&-` é `&`.
/// Trecho inválido fica como veio (o nome bruto continua sendo a identidade).
pub fn decode_mailbox_name(raw: &str) -> String {
    use base64::Engine;
    let engine = base64::engine::general_purpose::STANDARD_NO_PAD;
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('-') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let chunk = &after[..end];
        if chunk.is_empty() {
            out.push('&');
        } else {
            let b64 = chunk.replace(',', "/");
            let decoded = engine.decode(b64.as_bytes()).ok().and_then(|bytes| {
                if bytes.len() % 2 != 0 {
                    return None;
                }
                let units: Vec<u16> = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_be_bytes(*c))
                    .collect();
                String::from_utf16(&units).ok()
            });
            match decoded {
                Some(text) => out.push_str(&text),
                None => out.push_str(&rest[start..start + 1 + end + 1]),
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Nome para exibir de uma pasta do servidor: pastas de sistema em português,
/// marcadores decodificados, sem o contêiner `[Gmail]` e com níveis unidos
/// por " › ".
pub fn mailbox_label(raw: &str, delimiter: Option<&str>, role: Option<&str>) -> String {
    let fixed = match role {
        Some("inbox") => Some("Caixa de entrada"),
        Some("flagged") => Some("Com estrela"),
        Some("sent") => Some("Enviados"),
        Some("drafts") => Some("Rascunhos"),
        Some("archive") => Some("Arquivados"),
        Some("junk") => Some("Spam"),
        Some("trash") => Some("Lixeira"),
        Some("all") => Some("Todos os e-mails"),
        _ => None,
    };
    if let Some(label) = fixed {
        return label.to_string();
    }
    let name = decode_mailbox_name(raw);
    let mut parts: Vec<&str> = match delimiter.filter(|d| !d.is_empty()) {
        Some(d) => name.split(d).filter(|p| !p.is_empty()).collect(),
        None => vec![name.as_str()],
    };
    if parts.len() > 1 && matches!(parts[0], "[Gmail]" | "[Google Mail]") {
        parts.remove(0);
    }
    if parts.is_empty() {
        return name;
    }
    parts.join(" › ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_modified_utf7_names() {
        assert_eq!(decode_mailbox_name("INBOX"), "INBOX");
        assert_eq!(decode_mailbox_name("[Gmail]/Lixeira"), "[Gmail]/Lixeira");
        assert_eq!(decode_mailbox_name("Not&AO0-cias"), "Notícias");
        assert_eq!(
            decode_mailbox_name("[Gmail]/E-mails enviados"),
            "[Gmail]/E-mails enviados"
        );
        assert_eq!(decode_mailbox_name("A &- B"), "A & B");
        // RFC 3501: "~peter/mail/&U,BTFw-/&ZeVnLIqe-" (台北/日本語).
        assert_eq!(
            decode_mailbox_name("~peter/mail/&U,BTFw-/&ZeVnLIqe-"),
            "~peter/mail/台北/日本語"
        );
        // Inválido ou sem fechamento: fica como veio.
        assert_eq!(decode_mailbox_name("x&@@@-y"), "x&@@@-y");
        assert_eq!(decode_mailbox_name("aberto&AO0"), "aberto&AO0");
    }

    #[test]
    fn labels_mailboxes_for_display() {
        assert_eq!(
            mailbox_label("INBOX", Some("/"), Some("inbox")),
            "Caixa de entrada"
        );
        assert_eq!(
            mailbox_label("[Gmail]/Spam", Some("/"), Some("junk")),
            "Spam"
        );
        assert_eq!(
            mailbox_label("[Gmail]/Importante", Some("/"), None),
            "Importante"
        );
        assert_eq!(
            mailbox_label("Projetos/Aurora", Some("/"), None),
            "Projetos › Aurora"
        );
        assert_eq!(mailbox_label("Not&AO0-cias", None, None), "Notícias");
        assert_eq!(mailbox_label("[Gmail]", Some("/"), None), "[Gmail]");
    }

    #[test]
    fn compacts_uid_sets() {
        assert_eq!(uid_set(&[]), "");
        assert_eq!(uid_set(&[7]), "7");
        assert_eq!(uid_set(&[3, 1, 2, 5, 9, 10, 11, 5]), "1:3,5,9:11");
    }

    #[test]
    fn flags_roundtrip() {
        let f = Flags::from_iter(
            [
                Flag::Seen,
                Flag::Flagged,
                Flag::Recent,
                Flag::Custom("x".into()),
            ]
            .into_iter(),
        );
        assert!(f.has(Flags::SEEN) && f.has(Flags::FLAGGED) && !f.has(Flags::DELETED));
        assert_eq!(f.imap_list(), "(\\Seen \\Flagged)");
        assert_eq!(Flags::default().imap_list(), "()");
    }

    #[test]
    fn roles_roundtrip() {
        for r in [
            MailboxRole::Inbox,
            MailboxRole::Sent,
            MailboxRole::Drafts,
            MailboxRole::Archive,
            MailboxRole::Junk,
            MailboxRole::Trash,
            MailboxRole::All,
            MailboxRole::Flagged,
        ] {
            assert_eq!(MailboxRole::parse(r.as_str()), Some(r));
        }
    }
}
