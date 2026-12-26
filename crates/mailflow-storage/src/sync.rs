//! Sincronização entre dispositivos: a parte que vive no banco (ADR 0026).
//!
//! Cada coisa sincronizada é um registro (tipo, item) com um valor e a versão
//! que venceu. Mudança local é achada comparando o que está na tela com o
//! registro vigente, na mesma transação em que o evento entra na fila: fechar
//! o app no meio não perde nem inventa mudança.
//!
//! Regras de conflito, iguais em todos os dispositivos:
//! - vale a maior versão (relógio lógico, dispositivo), nunca o horário;
//! - pasta e rascunho apagados não voltam por evento atrasado;
//! - rascunho editado em dois lugares vira dois rascunhos.

use std::collections::{BTreeMap, HashMap, HashSet};

use mailflow_core::CoreError;
use mailflow_core::account::{AccountSettings, IncomingProtocol};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::mail::now;
use crate::{Store, db_err};

/// Versão do contrato dos eventos.
pub const EVENT_SCHEMA: u32 = 1;

pub const T_FOLDER: &str = "folder.changed";
pub const T_PINNED: &str = "conversation.pinned";
pub const T_FOLLOW: &str = "conversation.follow_up";
pub const T_CONV_FOLDER: &str = "conversation.folder";
pub const T_ARCHIVED: &str = "conversation.archived";
pub const T_READ: &str = "message.read";
pub const T_DRAFT: &str = "draft.changed";
pub const T_IMAGES: &str = "image_sender.changed";
pub const T_RECEIVER: &str = "pop3.receiver";
pub const T_DEVICE: &str = "device.changed";
pub const T_MESSAGE: &str = "message.stored";

const CONVERSATION: [&str; 4] = [T_PINNED, T_FOLLOW, T_CONV_FOLDER, T_ARCHIVED];
/// Conta dos importados, a mesma em todos os dispositivos.
const LOCAL_KEY: &str = "local";
const MAX_PAYLOAD: usize = 4 * 1024 * 1024;

/// Evento imutável de um dispositivo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub schema_version: u32,
    pub event_id: String,
    pub device_id: String,
    pub device_sequence: i64,
    pub event_type: String,
    pub entity_id: String,
    pub logical_clock: i64,
    /// Só informativo: não entra em nenhuma decisão.
    pub occurred_at: i64,
    pub payload: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncKind {
    Local,
    GoogleDrive,
}

impl SyncKind {
    fn as_str(self) -> &'static str {
        match self {
            SyncKind::Local => "local",
            SyncKind::GoogleDrive => "google_drive",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncState {
    pub sync_id: String,
    pub kind: SyncKind,
    pub path: String,
    pub device_id: String,
    pub seq: i64,
    pub content: bool,
    pub joined: bool,
    #[serde(skip)]
    pub renew: bool,
    pub conflicts: u32,
    pub created_at: i64,
    pub last_ok_at: Option<i64>,
    pub last_attempt_at: Option<i64>,
    pub last_error: Option<String>,
}

/// Dados para ligar este computador a uma sincronização.
#[derive(Debug, Clone, Copy)]
pub struct NewSync<'a> {
    pub sync_id: &'a str,
    pub kind: SyncKind,
    pub path: &'a str,
    pub content: bool,
    pub name: &'a str,
    pub platform: &'a str,
    /// Verdadeiro para quem cria; quem entra lê os outros antes de publicar.
    pub first: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncDevice {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub this: bool,
    pub revoked: bool,
    /// Última novidade recebida dele.
    pub last_seen: Option<i64>,
}

/// Conta POP3 e quem recebe os e-mails dela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Receiver {
    pub account_id: String,
    pub email: String,
    pub device_id: Option<String>,
}

/// Mensagem guardada só aqui, a publicar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unpublished {
    pub eml_id: String,
    pub entity: String,
    pub sha256: String,
    pub size: u64,
    pub meta: MessageMeta,
}

/// Como a mensagem entrou no dispositivo de origem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageMeta {
    /// Presente quando veio por POP3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uidl: Option<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub in_sent: bool,
    #[serde(default)]
    pub size: u64,
    /// Pacote que guarda o conteúdo e o tamanho dele aberto.
    #[serde(default)]
    pub pack: String,
    #[serde(default)]
    pub raw: u64,
}

/// Mensagem publicada por outro dispositivo que falta aqui.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub entity: String,
    pub account_id: String,
    pub sha256: String,
    pub meta: MessageMeta,
}

struct Register {
    clock: i64,
    device: String,
    event_id: String,
    payload: Value,
    applied: bool,
}

fn json_err(_: serde_json::Error) -> CoreError {
    CoreError::Storage("evento de sincronização ilegível".into())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Identidade da caixa postal sem expor o endereço nem depender do id local.
fn account_key(s: &AccountSettings) -> String {
    let proto = match s.incoming_protocol {
        IncomingProtocol::Imap => "imap",
        IncomingProtocol::Pop3 => "pop3",
    };
    let text = format!(
        "{proto}|{}|{}",
        s.incoming.host.to_lowercase(),
        s.incoming.username.to_lowercase()
    );
    hex(&Sha256::digest(text.as_bytes())[..8])
}

struct Accounts {
    /// Conta local → chave comum.
    keys: HashMap<String, String>,
    /// Chave comum → conta local (a conectada primeiro).
    ids: HashMap<String, String>,
    pop3: Vec<String>,
}

fn accounts(tx: &Transaction<'_>) -> Result<Accounts, CoreError> {
    let mut st = tx
        .prepare(
            "SELECT id, settings_json, local, removed_at IS NULL FROM mail_accounts
              ORDER BY removed_at IS NOT NULL, removed_at DESC, id",
        )
        .map_err(db_err)?;
    let rows: Vec<(String, String, bool, bool)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)?;
    let mut out = Accounts {
        keys: HashMap::new(),
        ids: HashMap::new(),
        pop3: Vec::new(),
    };
    for (id, raw, local, connected) in rows {
        let key = if local {
            LOCAL_KEY.to_string()
        } else {
            let s: AccountSettings = serde_json::from_str(&raw).map_err(json_err)?;
            if s.incoming_protocol == IncomingProtocol::Pop3 && connected {
                out.pop3.push(id.clone());
            }
            account_key(&s)
        };
        out.ids.entry(key.clone()).or_insert_with(|| id.clone());
        out.keys.insert(id, key);
    }
    Ok(out)
}

/// Apagar é definitivo só para o que tem identidade própria.
fn is_tombstone(ty: &str, p: &Value) -> bool {
    matches!(ty, T_FOLDER | T_DRAFT) && p["deleted"].as_bool() == Some(true)
}

/// A versão nova vence a vigente? Mesma resposta em qualquer ordem de chegada.
fn wins(ty: &str, new: (&Value, i64, &str), old: (&Value, i64, &str)) -> bool {
    let rank =
        |(p, clock, device): (&Value, i64, &str)| (is_tombstone(ty, p), clock, device.to_string());
    rank(new) > rank(old)
}

type Versions = BTreeMap<String, i64>;

fn versions(p: &Value) -> Versions {
    serde_json::from_value(p["vv"].clone()).unwrap_or_default()
}

fn dominates(a: &Versions, b: &Versions) -> bool {
    b.iter().all(|(d, n)| a.get(d).copied().unwrap_or(0) >= *n)
}

/// O rascunho sem a parte que só serve para detectar conflito.
fn draft_content(p: &Value) -> Value {
    let mut c = p.clone();
    if let Some(o) = c.as_object_mut() {
        o.remove("vv");
        o.remove("updated_at");
    }
    c
}

fn state(tx: &Transaction<'_>) -> Result<Option<(SyncState, i64)>, CoreError> {
    tx.query_row(
        "SELECT sync_id, kind, path, device_id, seq, content, joined, renew, conflicts, created_at,
                last_ok_at, last_attempt_at, last_error, clock FROM sync_state WHERE id = 1",
        [],
        |r| {
            Ok((
                SyncState {
                    sync_id: r.get(0)?,
                    kind: if r.get::<_, String>(1)? == "local" {
                        SyncKind::Local
                    } else {
                        SyncKind::GoogleDrive
                    },
                    path: r.get(2)?,
                    device_id: r.get(3)?,
                    seq: r.get(4)?,
                    content: r.get(5)?,
                    joined: r.get(6)?,
                    renew: r.get(7)?,
                    conflicts: r.get(8)?,
                    created_at: r.get(9)?,
                    last_ok_at: r.get(10)?,
                    last_attempt_at: r.get(11)?,
                    last_error: r.get(12)?,
                },
                r.get(13)?,
            ))
        },
    )
    .optional()
    .map_err(db_err)
}

/// Uma rodada dentro de uma transação.
struct Round<'t, 'c> {
    tx: &'t Transaction<'c>,
    device: String,
    seq: i64,
    clock: i64,
    accounts: Accounts,
    conflicts: u32,
    changed: bool,
}

/// Para onde aponta uma pasta sincronizada.
enum Target {
    Row(i64),
    Gone,
    Unknown,
}

impl<'t, 'c> Round<'t, 'c> {
    fn open(tx: &'t Transaction<'c>) -> Result<Option<Self>, CoreError> {
        let Some((s, clock)) = state(tx)? else {
            return Ok(None);
        };
        Ok(Some(Round {
            tx,
            device: s.device_id,
            seq: s.seq,
            clock,
            accounts: accounts(tx)?,
            conflicts: 0,
            changed: false,
        }))
    }

    fn close(self) -> Result<bool, CoreError> {
        self.tx
            .execute(
                "UPDATE sync_state SET seq = ?1, clock = ?2, conflicts = conflicts + ?3 WHERE id = 1",
                params![self.seq, self.clock, self.conflicts],
            )
            .map_err(db_err)?;
        Ok(self.changed)
    }

    fn register(&self, ty: &str, entity: &str) -> Result<Option<Register>, CoreError> {
        self.tx
            .prepare_cached(
                "SELECT clock, device, event_id, payload, applied FROM sync_registers
                  WHERE type = ?1 AND entity = ?2",
            )
            .and_then(|mut q| {
                q.query_row([ty, entity], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get::<_, String>(3)?,
                        r.get(4)?,
                    ))
                })
                .optional()
            })
            .map_err(db_err)?
            .map(|(clock, device, event_id, raw, applied)| {
                Ok(Register {
                    clock,
                    device,
                    event_id,
                    payload: serde_json::from_str(&raw).map_err(json_err)?,
                    applied,
                })
            })
            .transpose()
    }

    fn registers(&self, ty: &str) -> Result<Vec<(String, Register)>, CoreError> {
        let mut q = self
            .tx
            .prepare_cached(
                "SELECT entity, clock, device, event_id, payload, applied FROM sync_registers
                  WHERE type = ?1 ORDER BY clock, device",
            )
            .map_err(db_err)?;
        let rows: Vec<(String, i64, String, String, String, bool)> = q
            .query_map([ty], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)?;
        rows.into_iter()
            .map(|(entity, clock, device, event_id, raw, applied)| {
                Ok((
                    entity,
                    Register {
                        clock,
                        device,
                        event_id,
                        payload: serde_json::from_str(&raw).map_err(json_err)?,
                        applied,
                    },
                ))
            })
            .collect()
    }

    fn put(&self, e: &Event, applied: bool) -> Result<(), CoreError> {
        self.tx
            .prepare_cached(
                "INSERT OR REPLACE INTO sync_registers(type, entity, clock, device, seq, event_id, at, payload, applied)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )
            .and_then(|mut q| {
                q.execute(params![
                    e.event_type,
                    e.entity_id,
                    e.logical_clock,
                    e.device_id,
                    e.device_sequence,
                    e.event_id,
                    e.occurred_at,
                    e.payload.to_string(),
                    applied
                ])
            })
            .map(|_| ())
            .map_err(db_err)
    }

    fn mark(&self, ty: &str, entity: &str) -> Result<(), CoreError> {
        self.tx
            .prepare_cached("UPDATE sync_registers SET applied = 1 WHERE type = ?1 AND entity = ?2")
            .and_then(|mut q| q.execute([ty, entity]))
            .map(|_| ())
            .map_err(db_err)
    }

    /// Mudança deste dispositivo: vira registro vigente e entra na fila.
    fn emit(&mut self, ty: &str, entity: &str, payload: Value) -> Result<(), CoreError> {
        self.clock += 1;
        self.seq += 1;
        let e = Event {
            schema_version: EVENT_SCHEMA,
            event_id: Uuid::now_v7().to_string(),
            device_id: self.device.clone(),
            device_sequence: self.seq,
            event_type: ty.to_string(),
            entity_id: entity.to_string(),
            logical_clock: self.clock,
            occurred_at: now(),
            payload,
        };
        self.put(&e, true)?;
        self.tx
            .prepare_cached("INSERT INTO sync_outbox(seq, event) VALUES (?1, ?2)")
            .and_then(|mut q| {
                q.execute(params![
                    self.seq,
                    serde_json::to_string(&e).unwrap_or_default()
                ])
            })
            .map_err(db_err)?;
        Ok(())
    }

    // ---------------------------------------------------------- receber

    fn merge(&mut self, e: &Event) -> Result<(), CoreError> {
        self.clock = self.clock.max(e.logical_clock);
        let Some(old) = self.register(&e.event_type, &e.entity_id)? else {
            return self.put(e, false);
        };
        if old.event_id == e.event_id {
            return Ok(());
        }
        let newer = wins(
            &e.event_type,
            (&e.payload, e.logical_clock, &e.device_id),
            (&old.payload, old.clock, &old.device),
        );
        if e.event_type != T_DRAFT {
            return if newer { self.put(e, false) } else { Ok(()) };
        }
        // Rascunho: a versão que perde só some se a outra a conhecia.
        let (vn, vo) = (versions(&e.payload), versions(&old.payload));
        let stone = is_tombstone(T_DRAFT, &e.payload) || is_tombstone(T_DRAFT, &old.payload);
        let newer = match (dominates(&vn, &vo), dominates(&vo, &vn)) {
            (true, false) if !stone => true,
            (false, true) if !stone => false,
            _ => newer,
        };
        if !dominates(&vn, &vo) && !dominates(&vo, &vn) {
            let (lost, lost_id) = if newer {
                (&old.payload, &old.event_id)
            } else {
                (&e.payload, &e.event_id)
            };
            let kept = if newer { &e.payload } else { &old.payload };
            if !is_tombstone(T_DRAFT, lost) && draft_content(lost) != draft_content(kept) {
                self.keep_draft_copy(lost, lost_id)?;
            }
        }
        let mut both = vn;
        for (d, n) in vo {
            let at = both.entry(d).or_insert(0);
            *at = (*at).max(n);
        }
        if newer {
            let mut e = e.clone();
            e.payload["vv"] = json!(both);
            self.put(&e, false)
        } else {
            let mut p = old.payload;
            p["vv"] = json!(both);
            self.tx
                .execute(
                    "UPDATE sync_registers SET payload = ?3 WHERE type = ?1 AND entity = ?2",
                    params![T_DRAFT, e.entity_id, p.to_string()],
                )
                .map(|_| ())
                .map_err(db_err)
        }
    }

    /// A outra versão de um rascunho editado em dois lugares. O id sai do
    /// evento, então todos os dispositivos criam a mesma cópia.
    fn keep_draft_copy(&mut self, payload: &Value, event_id: &str) -> Result<(), CoreError> {
        let id = Uuid::new_v5(&Uuid::NAMESPACE_OID, event_id.as_bytes()).to_string();
        if self.register(T_DRAFT, &id)?.is_some() {
            return Ok(());
        }
        let mut p = payload.clone();
        p["vv"] = json!({});
        self.conflicts += 1;
        // Publicada como qualquer rascunho: quem ainda não viu o conflito a recebe.
        self.emit(T_DRAFT, &id, p)?;
        self.tx
            .execute(
                "UPDATE sync_registers SET applied = 0 WHERE type = ?1 AND entity = ?2",
                [T_DRAFT, &id],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    // ---------------------------------------------------------- aplicar

    fn apply(&mut self) -> Result<(), CoreError> {
        let waiting: i64 = self
            .tx
            .query_row(
                "SELECT count(*) FROM sync_registers WHERE applied = 0 AND type <> ?1",
                [T_MESSAGE],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        if waiting == 0 {
            return Ok(());
        }
        self.apply_folders()?;
        for ty in CONVERSATION {
            self.apply_conversations(ty)?;
        }
        self.apply_reads()?;
        self.apply_drafts()?;
        for (address, r) in self.registers(T_IMAGES)? {
            if r.applied {
                continue;
            }
            if r.payload["on"].as_bool() == Some(true) {
                self.tx.execute(
                    "INSERT OR IGNORE INTO image_senders(address, added_at) VALUES (?1, ?2)",
                    params![address, now()],
                )
            } else {
                self.tx
                    .execute("DELETE FROM image_senders WHERE address = ?1", [&address])
            }
            .map_err(db_err)?;
            self.mark(T_IMAGES, &address)?;
        }
        // Só lidos do registro.
        self.tx
            .execute(
                "UPDATE sync_registers SET applied = 1 WHERE type IN (?1, ?2) AND applied = 0",
                [T_RECEIVER, T_DEVICE],
            )
            .map_err(db_err)?;
        Ok(())
    }

    fn folder_row(&self, sync_id: &str) -> Result<Option<i64>, CoreError> {
        self.tx
            .prepare_cached("SELECT id FROM folders WHERE sync_id = ?1")
            .and_then(|mut q| q.query_row([sync_id], |r| r.get(0)).optional())
            .map_err(db_err)
    }

    /// Segue junções de pastas com o mesmo nome até a que ficou.
    fn folder_target(&self, sync_id: &str) -> Result<Target, CoreError> {
        let mut id = sync_id.to_string();
        for _ in 0..64 {
            if let Some(row) = self.folder_row(&id)? {
                return Ok(Target::Row(row));
            }
            let Some(r) = self.register(T_FOLDER, &id)? else {
                return Ok(Target::Unknown);
            };
            match r.payload["merged_into"].as_str() {
                Some(next) => id = next.to_string(),
                None if r.applied || is_tombstone(T_FOLDER, &r.payload) => return Ok(Target::Gone),
                None => return Ok(Target::Unknown),
            }
        }
        Ok(Target::Gone)
    }

    fn apply_folders(&mut self) -> Result<(), CoreError> {
        // A pasta de cima pode vir depois: repete enquanto houver avanço.
        loop {
            let waiting: Vec<_> = self
                .registers(T_FOLDER)?
                .into_iter()
                .filter(|(_, r)| !r.applied)
                .collect();
            let mut moved = false;
            for (id, r) in waiting {
                if self.apply_folder(&id, &r.payload)? {
                    self.mark(T_FOLDER, &id)?;
                    self.changed = true;
                    moved = true;
                }
            }
            if !moved {
                return Ok(());
            }
        }
    }

    fn apply_folder(&mut self, id: &str, p: &Value) -> Result<bool, CoreError> {
        let row = self.folder_row(id)?;
        if is_tombstone(T_FOLDER, p) {
            let Some(row) = row else { return Ok(true) };
            match p["merged_into"].as_str() {
                Some(to) => match self.folder_target(to)? {
                    Target::Row(target) if target != row => self.join_folders(row, target)?,
                    Target::Row(_) => {}
                    // A que ficou ainda não chegou: esta assume o lugar dela.
                    Target::Unknown => {
                        self.tx
                            .execute(
                                "UPDATE folders SET sync_id = ?2 WHERE id = ?1",
                                params![row, to],
                            )
                            .map_err(db_err)?;
                    }
                    Target::Gone => self.delete_folder(row)?,
                },
                None => self.delete_folder(row)?,
            }
            return Ok(true);
        }
        let Some(name) = p["name"]
            .as_str()
            .and_then(|n| mailflow_core::validate_folder_name(n).ok())
        else {
            return Ok(true);
        };
        let parent = match p["parent"].as_str() {
            None => None,
            Some(up) => match self.folder_target(up)? {
                Target::Row(i) => Some(i),
                Target::Unknown => return Ok(false),
                // Criada dentro de uma pasta que outro dispositivo apagou.
                Target::Gone => return Ok(true),
            },
        };
        let twin: Option<(i64, Option<String>)> = self
            .tx
            .query_row(
                "SELECT id, sync_id FROM folders WHERE kind = 'local' AND parent_id IS ?1
                    AND lower(name) = lower(?2) AND id IS NOT ?3 LIMIT 1",
                params![parent, name, row],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_err)?;
        match (row, twin) {
            (Some(row), None) => {
                self.tx
                    .execute(
                        "UPDATE folders SET name = ?2 WHERE id = ?1",
                        params![row, name],
                    )
                    .map_err(db_err)?;
            }
            (None, None) => {
                self.tx
                    .execute(
                        "INSERT INTO folders(parent_id, name, kind, position, sync_id)
                         VALUES (?1, ?2, 'local',
                                 (SELECT coalesce(max(position), 0) + 1 FROM folders WHERE parent_id IS ?1), ?3)",
                        params![parent, name, id],
                    )
                    .map_err(db_err)?;
            }
            // Pasta daqui que ainda não foi publicada: é a mesma.
            (None, Some((there, None))) => {
                self.tx
                    .execute(
                        "UPDATE folders SET sync_id = ?2, name = ?3 WHERE id = ?1",
                        params![there, id, name],
                    )
                    .map_err(db_err)?;
            }
            (Some(row), Some((there, None))) => {
                self.join_folders(there, row)?;
                self.tx
                    .execute(
                        "UPDATE folders SET name = ?2 WHERE id = ?1",
                        params![row, name],
                    )
                    .map_err(db_err)?;
            }
            // Mesmo nome, criada em dois lugares: fica a de menor identidade.
            (row, Some((there, Some(other)))) => {
                let mine_stays = other.as_str() < id;
                let (keep, lose) = if mine_stays {
                    (other.as_str(), id)
                } else {
                    (id, other.as_str())
                };
                let (keep, lose) = (keep.to_string(), lose.to_string());
                if let Some(row) = row {
                    self.join_folders(row, there)?;
                }
                self.tx
                    .execute(
                        "UPDATE folders SET sync_id = ?2, name = ?3 WHERE id = ?1",
                        params![there, keep, name],
                    )
                    .map_err(db_err)?;
                self.emit(
                    T_FOLDER,
                    &lose,
                    json!({ "deleted": true, "merged_into": keep }),
                )?;
            }
        }
        Ok(true)
    }

    /// Apagar solta as conversas; as subpastas vão junto, como na tela.
    fn delete_folder(&mut self, row: i64) -> Result<(), CoreError> {
        self.tx
            .execute("DELETE FROM folders WHERE id = ?1", [row])
            .map(|_| ())
            .map_err(db_err)
    }

    /// Passa conversas e subpastas de `from` para `to` e apaga `from`.
    fn join_folders(&mut self, from: i64, to: i64) -> Result<(), CoreError> {
        for table in ["conversations", "imported_messages"] {
            self.tx
                .execute(
                    &format!("UPDATE {table} SET folder_id = ?2 WHERE folder_id = ?1"),
                    [from, to],
                )
                .map_err(db_err)?;
        }
        let children: Vec<(i64, String)> = self
            .tx
            .prepare("SELECT id, name FROM folders WHERE parent_id = ?1")
            .and_then(|mut q| {
                q.query_map([from], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect()
            })
            .map_err(db_err)?;
        for (child, name) in children {
            let same: Option<i64> = self
                .tx
                .query_row(
                    "SELECT id FROM folders WHERE parent_id = ?1 AND lower(name) = lower(?2)",
                    params![to, name],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db_err)?;
            match same {
                Some(s) => self.join_folders(child, s)?,
                None => {
                    self.tx
                        .execute(
                            "UPDATE folders SET parent_id = ?2 WHERE id = ?1",
                            [child, to],
                        )
                        .map_err(db_err)?;
                }
            }
        }
        self.delete_folder(from)
    }

    /// Conversa onde está a mensagem `conta|Message-ID`.
    fn conversation_of(&self, anchor: &str) -> Result<Option<i64>, CoreError> {
        let Some((key, mid)) = anchor.split_once('|') else {
            return Ok(None);
        };
        let Some(account) = self.accounts.ids.get(key) else {
            return Ok(None);
        };
        self.tx
            .prepare_cached(
                "SELECT m.conversation_id FROM mail_messages mm
                   JOIN messages m ON m.eml_id = mm.eml_id
                  WHERE mm.account_id = ?1 AND mm.message_id = ?2 LIMIT 1",
            )
            .and_then(|mut q| q.query_row([account, mid], |r| r.get(0)).optional())
            .map_err(db_err)
    }

    /// Registro que vale para cada conversa. Conversas que se juntaram têm
    /// mais de um: vale o mais novo.
    #[allow(clippy::type_complexity)]
    fn effective(
        &self,
        ty: &str,
    ) -> Result<HashMap<i64, (String, Register, Vec<String>)>, CoreError> {
        let mut out: HashMap<i64, (String, Register, Vec<String>)> = HashMap::new();
        for (anchor, r) in self.registers(ty)? {
            let Some(conv) = self.conversation_of(&anchor)? else {
                continue;
            };
            let waiting = (!r.applied).then(|| anchor.clone());
            match out.get_mut(&conv) {
                // Em ordem de versão: o último é o mais novo.
                Some(x) => {
                    x.2.extend(waiting);
                    (x.0, x.1) = (anchor, r);
                }
                None => {
                    out.insert(conv, (anchor, r, waiting.into_iter().collect()));
                }
            }
        }
        Ok(out)
    }

    fn apply_conversations(&mut self, ty: &str) -> Result<(), CoreError> {
        for (conv, (_, r, waiting)) in self.effective(ty)? {
            if waiting.is_empty() {
                continue;
            }
            let p = &r.payload;
            match ty {
                T_PINNED | T_FOLLOW => {
                    let col = if ty == T_PINNED {
                        "pinned"
                    } else {
                        "follow_up"
                    };
                    self.tx.execute(
                        &format!("UPDATE conversations SET {col} = ?2 WHERE id = ?1"),
                        params![conv, p["on"].as_bool() == Some(true)],
                    )
                }
                T_ARCHIVED => self.tx.execute(
                    "UPDATE conversations SET archived_through = ?2 WHERE id = ?1",
                    params![conv, p["through"].as_i64()],
                ),
                _ => {
                    let folder = match p["folder"].as_str() {
                        None => None,
                        Some(id) => match self.folder_target(id)? {
                            Target::Row(i) => Some(i),
                            Target::Gone => None,
                            Target::Unknown => continue,
                        },
                    };
                    self.tx.execute(
                        "UPDATE conversations SET folder_id = ?2 WHERE id = ?1",
                        params![conv, folder],
                    )
                }
            }
            .map_err(db_err)?;
            for a in waiting {
                self.mark(ty, &a)?;
            }
            self.changed = true;
        }
        Ok(())
    }

    fn apply_reads(&mut self) -> Result<(), CoreError> {
        for (entity, r) in self.registers(T_READ)? {
            if r.applied {
                continue;
            }
            let Some((key, sha)) = entity.split_once('|') else {
                continue;
            };
            let Some(account) = self.accounts.ids.get(key) else {
                continue;
            };
            let on = r.payload["on"].as_bool() == Some(true);
            let known: bool = self
                .tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM pop3_messages p JOIN eml_objects e ON e.id = p.eml_id
                                    WHERE p.account_id = ?1 AND e.sha256 = ?2)",
                    [account, sha],
                    |r| r.get(0),
                )
                .map_err(db_err)?;
            if !known {
                continue;
            }
            self.tx
                .execute(
                    "UPDATE pop3_messages SET seen = ?3 WHERE account_id = ?1
                        AND eml_id IN (SELECT id FROM eml_objects WHERE sha256 = ?2)",
                    params![account, sha, on],
                )
                .map_err(db_err)?;
            self.tx
                .execute(
                    "UPDATE conversations SET unread = (SELECT count(*) FROM messages m
                             JOIN pop3_messages p ON p.eml_id = m.eml_id
                            WHERE m.conversation_id = conversations.id AND m.is_sent = 0 AND p.seen = 0)
                      WHERE id IN (SELECT m.conversation_id FROM messages m
                                     JOIN eml_objects e ON e.id = m.eml_id
                                    WHERE e.sha256 = ?2 AND e.account_key = ?1)",
                    [account, sha],
                )
                .map_err(db_err)?;
            self.mark(T_READ, &entity)?;
            self.changed = true;
        }
        Ok(())
    }

    fn apply_drafts(&mut self) -> Result<(), CoreError> {
        for (id, r) in self.registers(T_DRAFT)? {
            if r.applied || Uuid::parse_str(&id).is_err() {
                continue;
            }
            let p = &r.payload;
            if is_tombstone(T_DRAFT, p) {
                self.tx
                    .execute("DELETE FROM drafts WHERE id = ?1", [&id])
                    .map_err(db_err)?;
                self.mark(T_DRAFT, &id)?;
                self.changed = true;
                continue;
            }
            let text = |k: &str| p[k].as_str().unwrap_or_default().to_string();
            let Some(account) = self.accounts.ids.get(&text("account")).cloned() else {
                continue;
            };
            let mode = text("mode");
            if !matches!(mode.as_str(), "new" | "reply" | "reply_all" | "forward") {
                continue;
            }
            // Resposta espera a mensagem respondida chegar.
            let eml: Option<String> = match p["about"].as_str() {
                None => None,
                Some(mid) => {
                    let found = self
                        .tx
                        .query_row(
                            "SELECT mm.eml_id FROM mail_messages mm JOIN messages m ON m.eml_id = mm.eml_id
                              WHERE mm.account_id = ?1 AND mm.message_id = ?2 LIMIT 1",
                            params![account, mid],
                            |r| r.get(0),
                        )
                        .optional()
                        .map_err(db_err)?;
                    if found.is_none() {
                        continue;
                    }
                    found
                }
            };
            // Os arquivos ficam onde foram anexados: aqui aparecem como faltando.
            let files: Vec<crate::drafts::DraftFile> = p["files"]
                .as_array()
                .into_iter()
                .flatten()
                .take(100)
                .map(|f| crate::drafts::DraftFile {
                    path: String::new(),
                    name: f["name"].as_str().unwrap_or_default().to_string(),
                    size: f["size"].as_u64().unwrap_or(0),
                })
                .collect();
            let files = serde_json::to_string(&files).unwrap_or_else(|_| "[]".into());
            self.tx
                .execute(
                    "INSERT INTO drafts(id, account_id, eml_id, mode, to_text, cc_text, bcc_text, subject,
                                        body, include_original, attachments_json, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                     ON CONFLICT(id) DO UPDATE SET account_id = ?2, eml_id = ?3, mode = ?4, to_text = ?5,
                        cc_text = ?6, bcc_text = ?7, subject = ?8, body = ?9, include_original = ?10,
                        -- Quem tem os arquivos continua com eles.
                        attachments_json = CASE WHEN attachments_json LIKE '%\"path\":\"_%'
                                                THEN attachments_json ELSE ?11 END,
                        updated_at = ?12",
                    params![
                        id,
                        account,
                        eml,
                        mode,
                        text("to"),
                        text("cc"),
                        text("bcc"),
                        text("subject"),
                        text("body"),
                        p["include_original"].as_bool().unwrap_or(true),
                        files,
                        p["updated_at"].as_i64().unwrap_or(r.clock)
                    ],
                )
                .map_err(db_err)?;
            self.mark(T_DRAFT, &id)?;
            self.changed = true;
        }
        Ok(())
    }

    // ---------------------------------------------------------- mudanças daqui

    fn scan(&mut self) -> Result<(), CoreError> {
        self.scan_folders()?;
        self.scan_conversations()?;
        self.scan_reads()?;
        self.scan_drafts()?;
        self.scan_images()?;
        // Conta POP3 sem dono: quem a conectou primeiro recebe.
        for id in self.accounts.pop3.clone() {
            let key = self.accounts.keys[&id].clone();
            if self.register(T_RECEIVER, &key)?.is_none() {
                let me = self.device.clone();
                self.emit(T_RECEIVER, &key, json!({ "device": me }))?;
            }
        }
        Ok(())
    }

    fn scan_folders(&mut self) -> Result<(), CoreError> {
        type Row = (i64, Option<i64>, String, Option<String>);
        // Por nível: a de cima ganha identidade antes.
        let rows: Vec<Row> = self
            .tx
            .prepare(
                "WITH RECURSIVE t(id, parent_id, name, sync_id, depth) AS (
                     SELECT id, parent_id, name, sync_id, 0 FROM folders
                      WHERE parent_id IS NULL AND kind = 'local'
                     UNION ALL
                     SELECT f.id, f.parent_id, f.name, f.sync_id, t.depth + 1
                       FROM folders f JOIN t ON f.parent_id = t.id)
                 SELECT id, parent_id, name, sync_id FROM t ORDER BY depth, id",
            )
            .and_then(|mut q| {
                q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                    .collect()
            })
            .map_err(db_err)?;
        let mut ids: HashMap<i64, String> = HashMap::new();
        for (row, parent, name, sync_id) in rows {
            let id = match sync_id {
                Some(id) => id,
                None => {
                    let id = Uuid::new_v4().to_string();
                    self.tx
                        .execute(
                            "UPDATE folders SET sync_id = ?2 WHERE id = ?1",
                            params![row, id],
                        )
                        .map_err(db_err)?;
                    id
                }
            };
            let up = parent.and_then(|p| ids.get(&p)).cloned();
            let known = self.register(T_FOLDER, &id)?;
            // A pasta de cima não muda; só o nome.
            if known
                .as_ref()
                .is_none_or(|r| r.payload["name"].as_str() != Some(name.as_str()))
            {
                self.emit(T_FOLDER, &id, json!({ "name": name, "parent": up }))?;
            }
            ids.insert(row, id);
        }
        let alive: HashSet<&String> = ids.values().collect();
        let gone: Vec<String> = self
            .registers(T_FOLDER)?
            .into_iter()
            .filter(|(id, r)| {
                r.applied && !is_tombstone(T_FOLDER, &r.payload) && !alive.contains(id)
            })
            .map(|(id, _)| id)
            .collect();
        for id in gone {
            self.emit(T_FOLDER, &id, json!({ "deleted": true }))?;
        }
        Ok(())
    }

    /// A mensagem mais antiga da conversa, que a identifica nos outros
    /// dispositivos. `None` sem Message-ID.
    fn anchor(&self, conv: i64) -> Result<Option<String>, CoreError> {
        let found: Option<(String, String)> = self
            .tx
            .prepare_cached(
                "SELECT mm.account_id, mm.message_id FROM messages m
                   JOIN mail_messages mm ON mm.eml_id = m.eml_id
                  WHERE m.conversation_id = ?1 AND mm.message_id IS NOT NULL
                  ORDER BY m.sent_at, m.id LIMIT 1",
            )
            .and_then(|mut q| {
                q.query_row([conv], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()
            })
            .map_err(db_err)?;
        Ok(found.and_then(|(acc, mid)| Some(format!("{}|{mid}", self.accounts.keys.get(&acc)?))))
    }

    fn scan_conversations(&mut self) -> Result<(), CoreError> {
        for ty in CONVERSATION {
            let col = match ty {
                T_PINNED => "nullif(pinned, 0)",
                T_FOLLOW => "nullif(follow_up, 0)",
                T_ARCHIVED => "archived_through",
                _ => "folder_id",
            };
            let effective = self.effective(ty)?;
            let mut now_set: HashMap<i64, Option<i64>> = self
                .tx
                .prepare(&format!(
                    "SELECT id, {col} FROM conversations WHERE {col} IS NOT NULL AND thread_key IS NOT NULL"
                ))
                .and_then(|mut q| {
                    q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
                })
                .map_err(db_err)?;
            for conv in effective.keys() {
                now_set.entry(*conv).or_insert(None);
            }
            let mut order: Vec<_> = now_set.into_iter().collect();
            order.sort_unstable();
            for (conv, value) in order {
                let reg = effective.get(&conv);
                // Recebido e ainda sem efeito não é mudança do usuário.
                if reg.is_some_and(|r| !r.2.is_empty()) {
                    continue;
                }
                let current = match reg {
                    None => None,
                    Some((_, r, _)) => match ty {
                        T_PINNED | T_FOLLOW => {
                            (r.payload["on"].as_bool() == Some(true)).then_some(1)
                        }
                        T_ARCHIVED => r.payload["through"].as_i64(),
                        _ => match r.payload["folder"].as_str() {
                            None => None,
                            Some(id) => match self.folder_target(id)? {
                                Target::Row(i) => Some(i),
                                _ => None,
                            },
                        },
                    },
                };
                if current == value {
                    continue;
                }
                let anchor = match reg {
                    Some((a, ..)) => Some(a.clone()),
                    None => self.anchor(conv)?,
                };
                let Some(anchor) = anchor else { continue };
                let payload = match ty {
                    T_PINNED | T_FOLLOW => json!({ "on": value.is_some() }),
                    T_ARCHIVED => json!({ "through": value }),
                    _ => {
                        let folder: Option<String> = match value {
                            None => None,
                            Some(f) => {
                                let id: Option<String> = self
                                    .tx
                                    .query_row(
                                        "SELECT sync_id FROM folders WHERE id = ?1",
                                        [f],
                                        |r| r.get(0),
                                    )
                                    .optional()
                                    .map_err(db_err)?
                                    .flatten();
                                // Pasta só do servidor não é sincronizada.
                                if id.is_none() {
                                    continue;
                                }
                                id
                            }
                        };
                        json!({ "folder": folder })
                    }
                };
                self.emit(ty, &anchor, payload)?;
            }
        }
        Ok(())
    }

    fn scan_reads(&mut self) -> Result<(), CoreError> {
        let rows: Vec<(String, String, bool)> = self
            .tx
            .prepare(
                "SELECT p.account_id, e.sha256, max(p.seen) FROM pop3_messages p
                   JOIN eml_objects e ON e.id = p.eml_id GROUP BY p.account_id, e.sha256",
            )
            .and_then(|mut q| {
                q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect()
            })
            .map_err(db_err)?;
        for (account, sha, seen) in rows {
            let Some(key) = self.accounts.keys.get(&account) else {
                continue;
            };
            let entity = format!("{key}|{sha}");
            let reg = self.register(T_READ, &entity)?;
            let known = match &reg {
                Some(r) if !r.applied => continue,
                Some(r) => r.payload["on"].as_bool() == Some(true),
                None => false,
            };
            if known != seen {
                self.emit(T_READ, &entity, json!({ "on": seen }))?;
            }
        }
        Ok(())
    }

    fn scan_drafts(&mut self) -> Result<(), CoreError> {
        let rows: Vec<(String, String, Value)> = self
            .tx
            .prepare(
                "SELECT d.id, d.account_id, d.mode, mm.message_id, d.to_text, d.cc_text, d.bcc_text,
                        d.subject, d.body, d.include_original, d.attachments_json, d.updated_at
                   FROM drafts d LEFT JOIN mail_messages mm ON mm.eml_id = d.eml_id",
            )
            .and_then(|mut q| {
                q.query_map([], |r| {
                    let files: Vec<crate::drafts::DraftFile> =
                        serde_json::from_str(&r.get::<_, String>(10)?).unwrap_or_default();
                    let files: Vec<Value> = files
                        .iter()
                        .map(|f| json!({ "name": f.name, "size": f.size }))
                        .collect();
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        json!({
                            "mode": r.get::<_, String>(2)?,
                            "about": r.get::<_, Option<String>>(3)?,
                            "to": r.get::<_, String>(4)?,
                            "cc": r.get::<_, String>(5)?,
                            "bcc": r.get::<_, String>(6)?,
                            "subject": r.get::<_, String>(7)?,
                            "body": r.get::<_, String>(8)?,
                            "include_original": r.get::<_, bool>(9)?,
                            "files": files,
                            "updated_at": r.get::<_, i64>(11)?,
                        }),
                    ))
                })?
                .collect()
            })
            .map_err(db_err)?;
        let mut alive = HashSet::new();
        for (id, account, mut p) in rows {
            alive.insert(id.clone());
            let Some(key) = self.accounts.keys.get(&account) else {
                continue;
            };
            p["account"] = json!(key);
            let reg = self.register(T_DRAFT, &id)?;
            let mut vv = match &reg {
                // Chegou outra versão e ela ainda não foi mostrada aqui.
                Some(r) if !r.applied => continue,
                Some(r) if draft_content(&r.payload) == draft_content(&p) => continue,
                Some(r) => versions(&r.payload),
                None => Versions::new(),
            };
            vv.insert(self.device.clone(), self.clock + 1);
            p["vv"] = json!(vv);
            if p.to_string().len() > MAX_PAYLOAD {
                continue;
            }
            self.emit(T_DRAFT, &id, p)?;
        }
        for (id, r) in self.registers(T_DRAFT)? {
            if r.applied && !is_tombstone(T_DRAFT, &r.payload) && !alive.contains(&id) {
                let mut vv = versions(&r.payload);
                vv.insert(self.device.clone(), self.clock + 1);
                self.emit(T_DRAFT, &id, json!({ "deleted": true, "vv": vv }))?;
            }
        }
        Ok(())
    }

    fn scan_images(&mut self) -> Result<(), CoreError> {
        let here: HashSet<String> = self
            .tx
            .prepare("SELECT lower(address) FROM image_senders")
            .and_then(|mut q| q.query_map([], |r| r.get(0))?.collect())
            .map_err(db_err)?;
        let known: HashMap<String, (bool, bool)> = self
            .registers(T_IMAGES)?
            .into_iter()
            .map(|(a, r)| (a, (r.payload["on"].as_bool() == Some(true), r.applied)))
            .collect();
        for a in &here {
            if known.get(a).is_none_or(|(on, applied)| !on && *applied) {
                self.emit(T_IMAGES, a, json!({ "on": true }))?;
            }
        }
        for (a, (on, applied)) in known {
            if on && applied && !here.contains(&a) {
                self.emit(T_IMAGES, &a, json!({ "on": false }))?;
            }
        }
        Ok(())
    }
}

/// Mensagens que existem só aqui: POP3, importadas e enviadas por conta POP3.
const LOCAL_ONLY: &str = "
    SELECT e.id, e.account_key, e.sha256, e.size, p.uidl, '' AS source, 0 AS in_sent
      FROM pop3_messages p JOIN eml_objects e ON e.id = p.eml_id
     WHERE e.availability = 'complete'
    UNION ALL
    SELECT e.id, e.account_key, e.sha256, e.size, NULL, i.source, i.in_sent
      FROM imported_messages i JOIN eml_objects e ON e.id = i.eml_id
     WHERE e.availability = 'complete'
    UNION ALL
    SELECT e.id, e.account_key, e.sha256, e.size, NULL, 'Enviados', 1
      FROM outgoing_queue o JOIN eml_objects e ON e.id = o.eml_id
      JOIN mail_accounts a ON a.id = o.account_id
     WHERE e.availability = 'complete' AND o.state = 'accepted'
       AND json_extract(a.settings_json, '$.incoming_protocol') = 'pop3'";

impl Store {
    pub fn sync_state(&self) -> Result<Option<SyncState>, CoreError> {
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        Ok(state(&tx)?.map(|s| s.0))
    }

    /// Liga este computador a uma sincronização, com identidade nova.
    pub fn sync_setup(&mut self, n: &NewSync<'_>) -> Result<(), CoreError> {
        self.sync_forget()?;
        let tx = self.conn.transaction().map_err(db_err)?;
        tx.execute(
            "INSERT INTO sync_state(id, sync_id, kind, path, device_id, content, joined, created_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                n.sync_id,
                n.kind.as_str(),
                n.path,
                Uuid::new_v4().to_string(),
                n.content,
                n.first,
                now()
            ],
        )
        .map_err(db_err)?;
        if let Some(mut r) = Round::open(&tx)? {
            let me = r.device.clone();
            r.emit(
                T_DEVICE,
                &me,
                json!({ "name": n.name.chars().take(60).collect::<String>(), "platform": n.platform }),
            )?;
            r.close()?;
        }
        tx.commit().map_err(db_err)
    }

    /// Para de sincronizar aqui. Mensagens, pastas e marcas ficam como estão.
    pub fn sync_forget(&mut self) -> Result<(), CoreError> {
        self.conn
            .execute_batch(
                "BEGIN;
                 DELETE FROM sync_state;
                 DELETE FROM sync_registers;
                 DELETE FROM sync_outbox;
                 DELETE FROM sync_cursors;
                 UPDATE folders SET sync_id = NULL;
                 COMMIT;",
            )
            .map_err(db_err)
    }

    pub fn sync_set_content(&self, on: bool) -> Result<(), CoreError> {
        self.conn
            .execute("UPDATE sync_state SET content = ?1", [on])
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn sync_clear_conflicts(&self) -> Result<(), CoreError> {
        self.conn
            .execute("UPDATE sync_state SET conflicts = 0", [])
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn sync_finish(&self, error: Option<&str>) -> Result<(), CoreError> {
        self.conn
            .execute(
                "UPDATE sync_state SET last_error = ?1, last_attempt_at = ?2,
                        last_ok_at = CASE WHEN ?1 IS NULL THEN ?2 ELSE last_ok_at END",
                params![error, now()],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Identidade nova: o banco voltou no tempo (backup restaurado) e repetir
    /// a numeração antiga faria os outros ignorarem as mudanças daqui.
    pub fn sync_renew_identity(&mut self) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        let events: Vec<String> = tx
            .prepare("SELECT event FROM sync_outbox ORDER BY seq")
            .and_then(|mut q| q.query_map([], |r| r.get(0))?.collect())
            .map_err(db_err)?;
        let old: Option<(String, Value)> = match state(&tx)? {
            None => None,
            Some((s, _)) => tx
                .query_row(
                    "SELECT payload FROM sync_registers WHERE type = ?1 AND entity = ?2",
                    [T_DEVICE, &s.device_id],
                    |r| r.get::<_, String>(0),
                )
                .optional()
                .map_err(db_err)?
                .map(|p| (s.device_id, serde_json::from_str(&p).unwrap_or(json!({})))),
        };
        tx.execute("DELETE FROM sync_outbox", []).map_err(db_err)?;
        tx.execute(
            "UPDATE sync_state SET device_id = ?1, seq = 0, renew = 0",
            [Uuid::new_v4().to_string()],
        )
        .map_err(db_err)?;
        if let Some(mut r) = Round::open(&tx)? {
            let me = r.device.clone();
            if let Some((id, p)) = &old {
                r.emit(
                    T_DEVICE,
                    &me,
                    json!({ "name": p["name"], "platform": p["platform"] }),
                )?;
                // A conta POP3 que era deste computador continua sendo.
                for (key, reg) in r.registers(T_RECEIVER)? {
                    if reg.payload["device"].as_str() == Some(id) {
                        r.emit(T_RECEIVER, &key, json!({ "device": me }))?;
                    }
                }
            }
            for raw in events {
                let e: Event = serde_json::from_str(&raw).map_err(json_err)?;
                if e.event_type != T_DEVICE && e.event_type != T_RECEIVER {
                    r.emit(&e.event_type, &e.entity_id, e.payload)?;
                }
            }
            r.close()?;
        }
        tx.commit().map_err(db_err)
    }

    pub fn sync_cursors(&self) -> Result<HashMap<String, i64>, CoreError> {
        self.conn
            .prepare("SELECT device, seq FROM sync_cursors")
            .and_then(|mut q| q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .map_err(db_err)
    }

    /// Junta um lote de outro dispositivo. Tudo ou nada: valores, cursor e o
    /// efeito na tela saem na mesma transação. Repetir não muda nada.
    pub fn sync_merge(
        &mut self,
        device: &str,
        events: &[Event],
        to: i64,
        seen_at: i64,
    ) -> Result<bool, CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        let Some((s, _)) = state(&tx)? else {
            return Ok(false);
        };
        let from: i64 = tx
            .query_row(
                "SELECT coalesce((SELECT seq FROM sync_cursors WHERE device = ?1), 0)",
                [device],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let Some(mut r) = Round::open(&tx)? else {
            return Ok(false);
        };
        if s.joined {
            // O que o usuário mudou aqui ganha versão antes de ouvir os outros.
            r.apply()?;
            r.scan()?;
        }
        for e in events.iter().filter(|e| e.device_sequence > from) {
            r.merge(e)?;
        }
        r.apply()?;
        let changed = r.close()?;
        tx.execute(
            "INSERT INTO sync_cursors(device, seq, last_seen) VALUES (?1, ?2, ?3)
             ON CONFLICT(device) DO UPDATE SET seq = max(seq, excluded.seq),
                last_seen = max(last_seen, excluded.last_seen)",
            params![device, to, seen_at],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(changed)
    }

    /// Aplica o que esperava (a conversa chegou) e põe na fila o que mudou
    /// aqui. Na primeira vez só depois de ler todos os outros.
    pub fn sync_reconcile(&mut self, all_read: bool) -> Result<bool, CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        let Some((s, _)) = state(&tx)? else {
            return Ok(false);
        };
        let Some(mut r) = Round::open(&tx)? else {
            return Ok(false);
        };
        r.apply()?;
        if s.joined || all_read {
            r.scan()?;
            r.apply()?;
        }
        let changed = r.close()?;
        if all_read && !s.joined {
            tx.execute("UPDATE sync_state SET joined = 1", [])
                .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(changed)
    }

    pub fn sync_outbox(&self, limit: u32) -> Result<Vec<Event>, CoreError> {
        let raw: Vec<String> = self
            .conn
            .prepare("SELECT event FROM sync_outbox ORDER BY seq LIMIT ?1")
            .and_then(|mut q| q.query_map([limit], |r| r.get(0))?.collect())
            .map_err(db_err)?;
        raw.iter()
            .map(|r| serde_json::from_str(r).map_err(json_err))
            .collect()
    }

    pub fn sync_outbox_sent(&self, to: i64) -> Result<(), CoreError> {
        self.conn
            .execute("DELETE FROM sync_outbox WHERE seq <= ?1", [to])
            .map(|_| ())
            .map_err(db_err)
    }

    /// Tudo o que este dispositivo ainda tem de vigente, para trocar muitos
    /// lotes por um.
    pub fn sync_own_state(&self) -> Result<Vec<Event>, CoreError> {
        let rows: Vec<(Event, String)> = self
            .conn
            .prepare(
                "SELECT r.type, r.entity, r.clock, r.device, r.seq, r.event_id, r.at, r.payload
                   FROM sync_registers r JOIN sync_state s ON s.device_id = r.device ORDER BY r.seq",
            )
            .and_then(|mut q| {
                q.query_map([], |r| {
                    Ok((
                        Event {
                            schema_version: EVENT_SCHEMA,
                            event_type: r.get(0)?,
                            entity_id: r.get(1)?,
                            logical_clock: r.get(2)?,
                            device_id: r.get(3)?,
                            device_sequence: r.get(4)?,
                            event_id: r.get(5)?,
                            occurred_at: r.get(6)?,
                            payload: Value::Null,
                        },
                        r.get(7)?,
                    ))
                })?
                .collect()
            })
            .map_err(db_err)?;
        rows.into_iter()
            .map(|(mut e, raw)| {
                e.payload = serde_json::from_str(&raw).map_err(json_err)?;
                Ok(e)
            })
            .collect()
    }

    // ---------------------------------------------------------- dispositivos

    pub fn sync_devices(&self) -> Result<Vec<SyncDevice>, CoreError> {
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        let Some(r) = Round::open(&tx)? else {
            return Ok(Vec::new());
        };
        let seen: HashMap<String, i64> = tx
            .prepare("SELECT device, last_seen FROM sync_cursors")
            .and_then(|mut q| q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .map_err(db_err)?;
        let mut out: Vec<SyncDevice> = r
            .registers(T_DEVICE)?
            .into_iter()
            .map(|(id, reg)| SyncDevice {
                name: reg.payload["name"].as_str().unwrap_or("Sem nome").into(),
                platform: reg.payload["platform"].as_str().unwrap_or_default().into(),
                this: id == r.device,
                revoked: reg.payload["revoked"].as_bool() == Some(true),
                last_seen: seen.get(&id).copied(),
                id,
            })
            .collect();
        out.sort_by_key(|d| (d.revoked, !d.this, std::cmp::Reverse(d.last_seen)));
        Ok(out)
    }

    /// Tira um dispositivo. Ele para de sincronizar quando se conectar; o que
    /// já tem guardado continua lá. As contas POP3 dele passam para cá.
    pub fn sync_revoke(&mut self, device: &str) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        let Some(mut r) = Round::open(&tx)? else {
            return Err(CoreError::NotFound);
        };
        if device == r.device {
            return Err(CoreError::InvalidInput("este é o próprio aparelho".into()));
        }
        let mut p = r
            .register(T_DEVICE, device)?
            .ok_or(CoreError::NotFound)?
            .payload;
        p["revoked"] = json!(true);
        r.emit(T_DEVICE, device, p)?;
        for id in r.accounts.pop3.clone() {
            let (key, me) = (r.accounts.keys[&id].clone(), r.device.clone());
            if r.register(T_RECEIVER, &key)?
                .is_some_and(|x| x.payload["device"].as_str() == Some(device))
            {
                r.emit(T_RECEIVER, &key, json!({ "device": me }))?;
            }
        }
        r.close()?;
        tx.commit().map_err(db_err)
    }

    /// Contas POP3 conectadas aqui e quem recebe os e-mails de cada uma.
    pub fn sync_receivers(&self) -> Result<Vec<Receiver>, CoreError> {
        let emails: HashMap<String, String> = self
            .mail_accounts()?
            .into_iter()
            .map(|a| (a.account.id, a.account.settings.email))
            .collect();
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        let Some(r) = Round::open(&tx)? else {
            return Ok(Vec::new());
        };
        r.accounts
            .pop3
            .iter()
            .map(|id| {
                Ok(Receiver {
                    account_id: id.clone(),
                    email: emails.get(id).cloned().unwrap_or_default(),
                    device_id: r
                        .register(T_RECEIVER, &r.accounts.keys[id])?
                        .and_then(|x| x.payload["device"].as_str().map(str::to_string)),
                })
            })
            .collect()
    }

    /// Escolha do usuário: os e-mails desta conta POP3 passam a chegar por aqui.
    pub fn sync_receive_here(&mut self, account_id: &str) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        let Some(mut r) = Round::open(&tx)? else {
            return Err(CoreError::NotFound);
        };
        if !r.accounts.pop3.iter().any(|a| a == account_id) {
            return Err(CoreError::NotFound);
        }
        let (key, me) = (r.accounts.keys[account_id].clone(), r.device.clone());
        r.emit(T_RECEIVER, &key, json!({ "device": me }))?;
        r.close()?;
        tx.commit().map_err(db_err)
    }

    /// Outro dispositivo recebe os e-mails desta conta POP3? Antes da primeira
    /// leitura completa ainda não se sabe: espera.
    pub fn sync_pop3_elsewhere(&self, account_id: &str) -> Result<bool, CoreError> {
        let Some(s) = self.sync_state()? else {
            return Ok(false);
        };
        if !s.joined {
            return Ok(true);
        }
        let r = self.sync_receivers()?;
        Ok(r.into_iter()
            .find(|r| r.account_id == account_id)
            .and_then(|r| r.device_id)
            .is_some_and(|d| d != s.device_id))
    }

    /// Por que a política de retenção não pode remover nada desta conta
    /// enquanto a sincronização estiver ligada.
    pub fn sync_retention_block(
        &self,
        account_id: &str,
        pop3: bool,
    ) -> Result<Option<&'static str>, CoreError> {
        let Some(s) = self.sync_state()? else {
            return Ok(None);
        };
        if !pop3 {
            // Os outros leem direto do servidor: remover de lá esconderia.
            return Ok(Some("sync_imap"));
        }
        if !s.content {
            return Ok(Some("sync_content"));
        }
        if self.sync_pop3_elsewhere(account_id)? {
            return Ok(Some("sync_receiver"));
        }
        let waiting: bool = self
            .conn
            .query_row("SELECT EXISTS(SELECT 1 FROM sync_outbox)", [], |r| r.get(0))
            .map_err(db_err)?;
        if waiting || s.last_error.is_some() || !self.sync_unpublished(1)?.is_empty() {
            return Ok(Some("sync_pending"));
        }
        Ok(None)
    }

    // ---------------------------------------------------------- mensagens

    /// Mensagens daqui que os outros não têm de onde baixar.
    pub fn sync_unpublished(&self, limit: u32) -> Result<Vec<Unpublished>, CoreError> {
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        let Some(r) = Round::open(&tx)? else {
            return Ok(Vec::new());
        };
        // A chave da conta é calculada aqui: vai como tabela para o SQL.
        let keys: Vec<Value> = r
            .accounts
            .keys
            .iter()
            .map(|(id, key)| json!([id, key]))
            .collect();
        let mut q = tx
            .prepare(&format!(
                "WITH k AS (SELECT json_extract(value, '$[0]') AS id, json_extract(value, '$[1]') AS key
                              FROM json_each(?1))
                 SELECT x.*, k.key || '|' || x.sha256 AS entity FROM ({LOCAL_ONLY}) x
                   JOIN k ON k.id = x.account_key
                  WHERE NOT EXISTS (SELECT 1 FROM sync_registers s
                                     WHERE s.type = ?2 AND s.entity = k.key || '|' || x.sha256)
                  GROUP BY entity LIMIT ?3"
            ))
            .map_err(db_err)?;
        q.query_map(
            params![Value::from(keys).to_string(), T_MESSAGE, limit],
            |r| {
                let size = r.get::<_, i64>(3)? as u64;
                Ok(Unpublished {
                    eml_id: r.get(0)?,
                    sha256: r.get(2)?,
                    size,
                    entity: r.get(7)?,
                    meta: MessageMeta {
                        uidl: r.get(4)?,
                        source: r.get(5)?,
                        in_sent: r.get(6)?,
                        size,
                        pack: String::new(),
                        raw: 0,
                    },
                })
            },
        )
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)
    }

    /// O pacote já está no destino: só agora os outros ficam sabendo.
    pub fn sync_published(
        &mut self,
        items: &[Unpublished],
        pack: &str,
        raw: u64,
    ) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        if let Some(mut r) = Round::open(&tx)? {
            for i in items {
                let mut m = i.meta.clone();
                (m.pack, m.raw) = (pack.to_string(), raw);
                r.emit(T_MESSAGE, &i.entity, json!(m))?;
            }
            r.close()?;
        }
        tx.commit().map_err(db_err)
    }

    /// Mensagens anunciadas que faltam aqui, por pacote. O segundo valor conta
    /// as de contas que ainda não foram conectadas neste computador.
    pub fn sync_wanted(&mut self) -> Result<(Vec<Wanted>, u32), CoreError> {
        let local_missing = {
            let tx = self.conn.transaction().map_err(db_err)?;
            let a = accounts(&tx)?;
            let any: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sync_registers
                                    WHERE type = ?1 AND applied = 0 AND entity LIKE 'local|%')",
                    [T_MESSAGE],
                    |r| r.get(0),
                )
                .map_err(db_err)?;
            any && !a.ids.contains_key(LOCAL_KEY)
        };
        if local_missing {
            self.local_account_ensure("")?;
        }
        let tx = self.conn.transaction().map_err(db_err)?;
        let Some(r) = Round::open(&tx)? else {
            return Ok((Vec::new(), 0));
        };
        let rows: Vec<(String, String)> = tx
            .prepare("SELECT entity, payload FROM sync_registers WHERE type = ?1 AND applied = 0")
            .and_then(|mut q| {
                q.query_map([T_MESSAGE], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect()
            })
            .map_err(db_err)?;
        let (mut out, mut waiting) = (Vec::new(), 0);
        for (entity, raw) in rows {
            let Some((key, sha)) = entity.split_once('|') else {
                continue;
            };
            let Some(account) = r.accounts.ids.get(key) else {
                waiting += 1;
                continue;
            };
            let Ok(meta) = serde_json::from_str::<MessageMeta>(&raw) else {
                continue;
            };
            out.push(Wanted {
                account_id: account.clone(),
                sha256: sha.to_string(),
                meta,
                entity: entity.clone(),
            });
        }
        out.sort_by(|a, b| a.meta.pack.cmp(&b.meta.pack));
        Ok((out, waiting))
    }

    /// A mensagem já está guardada nesta conta (veio por outro caminho)?
    pub fn sync_have(&self, account: &str, sha: &str) -> Result<Option<String>, CoreError> {
        self.conn
            .query_row(
                "SELECT id FROM eml_objects
                  WHERE account_key = ?1 AND sha256 = ?2 AND availability = 'complete'",
                [account, sha],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)
    }

    pub fn sync_received(&self, entity: &str) -> Result<(), CoreError> {
        self.conn
            .execute(
                "UPDATE sync_registers SET applied = 1 WHERE type = ?1 AND entity = ?2",
                [T_MESSAGE, entity],
            )
            .map(|_| ())
            .map_err(db_err)
    }
}
