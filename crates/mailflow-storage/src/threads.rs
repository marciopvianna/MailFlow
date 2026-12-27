//! Projeção das mensagens reais nas tabelas que a interface lê (ADR 0011).
//!
//! `mail_messages` guarda o que foi extraído de cada `.eml`; o agrupamento é
//! calculado fora daqui (mailflow-threading, mailflow-engine) e gravado por
//! [`Store::threads_apply`]. Nada aqui toca em `.eml` nem em localizações.

use std::collections::{HashMap, HashSet};

use mailflow_core::CoreError;
use rusqlite::{OptionalExtension, params};

use crate::{Store, db_err};

/// Versão da extração de `.eml` gravada em `mail_messages.extract_v`.
/// Subir o número faz tudo ser reextraído (os `.eml` não mudam).
/// v2: prévia a partir do texto conversacional (sem histórico nem assinatura).
/// v3: convites e respostas de reunião (`calendar_parts`).
/// v4: assinatura de gerador com nomes de ícone (`mobilePhone`…) fora da prévia.
pub const EXTRACT_V: i64 = 4;

/// Cores das contas na interface (mesma paleta do gerador sintético).
const COLORS: [&str; 5] = ["#1E3A8A", "#6B8500", "#8A2E22", "#5B3A8A", "#0F6B6B"];

/// Campos extraídos de um `.eml` (reprocessáveis).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtractRow {
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub refs: Vec<String>,
    pub subject: Option<String>,
    pub from_addr: Option<String>,
    pub from_name: Option<String>,
    /// Para e Cc: (nome, endereço).
    pub recipients: Vec<(Option<String>, String)>,
    pub sent_date: Option<i64>,
    pub snippet: String,
    pub attachment: Option<(String, u64)>,
    pub has_attachments: bool,
    pub calendar: Option<crate::calendar::CalendarPart>,
}

/// Uma mensagem candidata a aparecer nas conversas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadInput {
    pub eml_id: String,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub refs: Vec<String>,
    pub subject: Option<String>,
    pub from_addr: Option<String>,
    pub from_name: Option<String>,
    pub recipients: Vec<(Option<String>, String)>,
    pub sent_date: Option<i64>,
    /// Menor INTERNALDATE entre as localizações.
    pub internal_date: Option<i64>,
    pub stored_at: i64,
    pub snippet: String,
    pub attachment_name: Option<String>,
    pub attachment_size: Option<i64>,
    pub has_attachments: bool,
    /// Alguma localização tem \Seen.
    pub seen: bool,
    /// Alguma localização está na pasta de enviados.
    pub in_sent: bool,
    /// Tem pelo menos uma localização no servidor (a cópia local de um envio não tem).
    pub on_server: bool,
    /// Só está em Spam/Lixeira (nem em outra pasta, nem na fila de envio).
    pub junk_or_trash_only: bool,
    /// Veio de um arquivo, não do servidor.
    pub imported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgPlan {
    pub eml_id: String,
    pub sender: String,
    pub is_sent: bool,
    pub sent_at: i64,
    pub snippet: String,
    pub attachment_name: Option<String>,
    pub attachment_size: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvPlan {
    pub key: String,
    pub title: String,
    pub participants: String,
    pub last_at: i64,
    pub last_preview: String,
    pub unread: u32,
    pub has_attachment: bool,
    /// Todas as mensagens estão só em Spam/Lixeira: fora da lista padrão.
    pub hidden: bool,
    pub messages: Vec<MsgPlan>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct ApplyReport {
    pub conversations: u32,
    pub conversations_created: u32,
    pub conversations_removed: u32,
    pub messages: u32,
    pub messages_added: u32,
    pub messages_removed: u32,
}

/// Mensagem ainda fora da busca.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FtsPending {
    pub message_id: i64,
    pub eml_id: String,
    /// Assunto da própria mensagem (ou o título da conversa, se vazio).
    pub title: String,
    /// Nome e endereço do remetente.
    pub sender: String,
    /// Nomes e endereços dos destinatários.
    pub recipients: String,
}

/// Linha do índice de busca.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FtsRow {
    pub message_id: i64,
    pub title: String,
    pub sender: String,
    pub recipients: String,
    pub files: String,
    pub body: String,
}

fn split_refs(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_string).collect()
}

/// Pessoa que escreveu numa conversa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationSender {
    pub name: String,
    pub address: String,
    /// (mensagem, data), da mais nova à mais antiga.
    pub messages: Vec<(i64, i64)>,
}

impl Store {
    /// Conta da interface ligada à conta de e-mail (criada na primeira vez).
    pub fn ui_account_for_mail(
        &self,
        mail_account_id: &str,
        name: &str,
        email: &str,
    ) -> Result<i64, CoreError> {
        if let Some(id) = self
            .conn
            .query_row(
                "SELECT id FROM accounts WHERE mail_account_id = ?1",
                [mail_account_id],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .map_err(db_err)?
        {
            self.conn
                .execute(
                    "UPDATE accounts SET name = ?2, address = ?3 WHERE id = ?1",
                    params![id, name, email],
                )
                .map_err(db_err)?;
            return Ok(id);
        }
        let n: i64 = self
            .conn
            .query_row(
                "SELECT count(*) FROM accounts WHERE mail_account_id IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let color = COLORS[n as usize % COLORS.len()];
        self.conn
            .execute(
                "INSERT INTO accounts(name, address, color, mail_account_id) VALUES (?1, ?2, ?3, ?4)",
                params![name, email, color, mail_account_id],
            )
            .map_err(db_err)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Remove os dados sintéticos (contas, conversas, mensagens, convites,
    /// pastas do gerador e entradas da busca). Devolve se havia algo.
    /// Pastas criadas pelo usuário ficam.
    pub fn synthetic_purge(&mut self) -> Result<bool, CoreError> {
        let has: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM accounts WHERE mail_account_id IS NULL)",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        if !has {
            return Ok(false);
        }
        let tx = self.conn.transaction().map_err(db_err)?;
        tx.execute_batch(
            "DELETE FROM messages_fts WHERE rowid IN (SELECT id FROM messages WHERE eml_id IS NULL);
             DELETE FROM invites WHERE message_id IN (SELECT id FROM messages WHERE eml_id IS NULL);
             DELETE FROM messages WHERE eml_id IS NULL;
             DELETE FROM conversations WHERE thread_key IS NULL;
             DELETE FROM accounts WHERE mail_account_id IS NULL;
             INSERT INTO meta(key, value) VALUES ('synthetic', '0')
               ON CONFLICT(key) DO UPDATE SET value = '0';
             DELETE FROM meta WHERE key = 'seed';",
        )
        .map_err(db_err)?;
        // Pastas criadas pelo gerador (mesmo id e nome), das filhas para as
        // mães. Uma pasta com subpasta do usuário fica: apagar levaria a filha junto.
        for (id, _, name, _) in crate::synthetic::FOLDERS.iter().rev() {
            tx.execute(
                "DELETE FROM folders WHERE id = ?1 AND name = ?2
                   AND NOT EXISTS (SELECT 1 FROM folders c WHERE c.parent_id = ?1)",
                params![id, name],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(true)
    }

    /// `.eml` da conta cuja extração está desatualizada.
    pub fn extract_pending(&self, account_id: &str, limit: u32) -> Result<Vec<String>, CoreError> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT mm.eml_id FROM mail_messages mm
                   JOIN eml_objects e ON e.id = mm.eml_id AND e.availability = 'complete'
                  WHERE mm.account_id = ?1 AND mm.extract_v < ?2
                  LIMIT ?3",
            )
            .map_err(db_err)?;
        stmt.query_map(params![account_id, EXTRACT_V, limit], |r| r.get(0))
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)
    }

    /// Grava extrações. `None` marca o `.eml` como processado sem dados
    /// (ilegível): não volta à fila até a próxima versão da extração.
    pub fn extract_save(&mut self, rows: &[(String, Option<ExtractRow>)]) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        {
            let mut full = tx
                .prepare(
                    "UPDATE mail_messages SET message_id = ?2, in_reply_to = ?3, refs = ?4, subject = ?5,
                            from_addr = ?6, from_name = ?7, recipients_json = ?8, sent_date = ?9,
                            snippet = ?10, attachment_name = ?11, attachment_size = ?12,
                            has_attachments = ?13, extract_v = ?14
                      WHERE eml_id = ?1",
                )
                .map_err(db_err)?;
            let mut bare = tx
                .prepare("UPDATE mail_messages SET extract_v = ?2 WHERE eml_id = ?1")
                .map_err(db_err)?;
            let mut cal_del = tx
                .prepare("DELETE FROM calendar_parts WHERE eml_id = ?1")
                .map_err(db_err)?;
            let mut cal_ins = tx
                .prepare(
                    "INSERT INTO calendar_parts(eml_id, account_id, method, uid, event_json,
                                                reply_name, reply_status, counter_start, counter_all_day)
                     SELECT eml_id, account_id, ?2, ?3, ?4, ?5, ?6, ?7, ?8 FROM mail_messages WHERE eml_id = ?1",
                )
                .map_err(db_err)?;
            for (id, row) in rows {
                cal_del.execute([id]).map_err(db_err)?;
                if let Some(c) = row.as_ref().and_then(|x| x.calendar.as_ref()) {
                    cal_ins
                        .execute(params![
                            id,
                            c.method,
                            c.uid,
                            c.event_json,
                            c.reply
                                .as_ref()
                                .map(|r| r.0.as_str())
                                .or(c.counter.as_ref().map(|k| k.name.as_str())),
                            c.reply.as_ref().map(|r| r.1.as_str()),
                            c.counter.as_ref().map(|k| k.start),
                            c.counter.as_ref().is_some_and(|k| k.all_day),
                        ])
                        .map_err(db_err)?;
                }
                match row {
                    Some(x) => {
                        let rec =
                            serde_json::to_string(&x.recipients).unwrap_or_else(|_| "[]".into());
                        full.execute(params![
                            id,
                            x.message_id,
                            x.in_reply_to,
                            x.refs.join(" "),
                            x.subject,
                            x.from_addr,
                            x.from_name,
                            rec,
                            x.sent_date,
                            x.snippet,
                            x.attachment.as_ref().map(|a| a.0.as_str()),
                            x.attachment.as_ref().map(|a| a.1 as i64),
                            x.has_attachments,
                            EXTRACT_V
                        ])
                        .map_err(db_err)?;
                    }
                    None => {
                        bare.execute(params![id, EXTRACT_V]).map_err(db_err)?;
                    }
                }
            }
        }
        tx.commit().map_err(db_err)
    }

    /// Mensagens da conta que entram nas conversas: as que têm alguma
    /// localização fora de Spam, Lixeira e Rascunhos, e as enviadas pelo app.
    pub fn thread_inputs(&self, account_id: &str) -> Result<Vec<ThreadInput>, CoreError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT mm.eml_id, mm.message_id, mm.in_reply_to, mm.refs, mm.subject,
                        mm.from_addr, mm.from_name, mm.recipients_json, mm.sent_date,
                        (SELECT min(l.internal_date) FROM message_locations l WHERE l.eml_id = mm.eml_id),
                        e.stored_at, mm.snippet, mm.attachment_name, mm.attachment_size, mm.has_attachments,
                        -- Importadas contam como lidas.
                        i.eml_id IS NOT NULL
                          OR EXISTS(SELECT 1 FROM message_locations l WHERE l.eml_id = mm.eml_id AND (l.flags & 1) = 1)
                          OR EXISTS(SELECT 1 FROM pop3_messages p WHERE p.eml_id = mm.eml_id AND p.seen = 1),
                        coalesce(i.in_sent, 0)
                          OR EXISTS(SELECT 1 FROM message_locations l JOIN mailboxes b ON b.id = l.mailbox_id
                                WHERE l.eml_id = mm.eml_id AND b.role = 'sent'),
                        EXISTS(SELECT 1 FROM message_locations l WHERE l.eml_id = mm.eml_id)
                          OR EXISTS(SELECT 1 FROM pop3_messages p WHERE p.eml_id = mm.eml_id),
                        -- Só em Spam ou Lixeira: vale onde a mensagem está agora. Se
                        -- sumiu do servidor, vale o último lugar conhecido.
                        i.eml_id IS NULL AND (
                          EXISTS(SELECT 1 FROM server_actions s JOIN mailboxes t ON t.id = s.target_mailbox_id
                                  WHERE s.eml_id = mm.eml_id AND t.role = 'trash'
                                    AND s.state IN ('pending', 'running'))
                          OR CASE WHEN EXISTS(SELECT 1 FROM message_locations l
                                               WHERE l.eml_id = mm.eml_id AND l.remote_state = 'present')
                             THEN NOT EXISTS(SELECT 1 FROM message_locations l JOIN mailboxes b ON b.id = l.mailbox_id
                                              WHERE l.eml_id = mm.eml_id AND l.remote_state = 'present'
                                                AND coalesce(b.role, '') NOT IN ('junk', 'trash', 'drafts'))
                             ELSE coalesce((SELECT coalesce(b.role, '') IN ('junk', 'trash', 'drafts')
                                              FROM message_locations l JOIN mailboxes b ON b.id = l.mailbox_id
                                             WHERE l.eml_id = mm.eml_id
                                             ORDER BY l.first_seen_at DESC, l.uid DESC LIMIT 1), 0)
                               OR EXISTS(SELECT 1 FROM server_actions s JOIN mailboxes t ON t.id = s.target_mailbox_id
                                          WHERE s.eml_id = mm.eml_id AND t.role = 'trash' AND s.state = 'done'
                                            AND s.updated_at >= (SELECT max(l.first_seen_at) FROM message_locations l
                                                                  WHERE l.eml_id = mm.eml_id))
                             END),
                        i.eml_id IS NOT NULL
                   FROM mail_messages mm
                   JOIN eml_objects e ON e.id = mm.eml_id
                   LEFT JOIN imported_messages i ON i.eml_id = mm.eml_id
                  WHERE mm.account_id = ?1
                    -- Rascunhos ficam de fora (são do compositor).
                    AND (i.eml_id IS NOT NULL
                         OR EXISTS(SELECT 1 FROM pop3_messages p WHERE p.eml_id = mm.eml_id)
                         OR EXISTS(SELECT 1 FROM message_locations l JOIN mailboxes b ON b.id = l.mailbox_id
                                 WHERE l.eml_id = mm.eml_id AND coalesce(b.role, '') <> 'drafts')
                         OR EXISTS(SELECT 1 FROM outgoing_queue o
                                    WHERE o.eml_id = mm.eml_id AND o.state <> 'cancelled'))",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([account_id], |r| {
                let refs: String = r.get(3)?;
                let rec: String = r.get(7)?;
                Ok(ThreadInput {
                    eml_id: r.get(0)?,
                    message_id: r.get(1)?,
                    in_reply_to: r.get(2)?,
                    refs: split_refs(&refs),
                    subject: r.get(4)?,
                    from_addr: r.get(5)?,
                    from_name: r.get(6)?,
                    recipients: serde_json::from_str(&rec).unwrap_or_default(),
                    sent_date: r.get(8)?,
                    internal_date: r.get(9)?,
                    stored_at: r.get(10)?,
                    snippet: r.get(11)?,
                    attachment_name: r.get(12)?,
                    attachment_size: r.get(13)?,
                    has_attachments: r.get(14)?,
                    seen: r.get(15)?,
                    in_sent: r.get(16)?,
                    on_server: r.get(17)?,
                    junk_or_trash_only: r.get(18)?,
                    imported: r.get(19)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    /// Grava o agrupamento da conta numa transação. Conversas existentes são
    /// atualizadas pela chave (fixar, pasta e acompanhamento ficam); as que
    /// ficaram vazias saem. Mensagens que deixaram de aparecer saem da
    /// interface e da busca; o `.eml` continua guardado.
    pub fn threads_apply(
        &mut self,
        ui_account: i64,
        plans: &[ConvPlan],
    ) -> Result<ApplyReport, CoreError> {
        let mut rep = ApplyReport::default();
        let tx = self.conn.transaction().map_err(db_err)?;
        {
            let mut existing_conv: HashMap<String, i64> = HashMap::new();
            {
                let mut q = tx
                    .prepare("SELECT thread_key, id FROM conversations WHERE account_id = ?1 AND thread_key IS NOT NULL")
                    .map_err(db_err)?;
                for row in q
                    .query_map([ui_account], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                    })
                    .map_err(db_err)?
                {
                    let (k, id) = row.map_err(db_err)?;
                    existing_conv.insert(k, id);
                }
            }
            let mut existing_msg: HashMap<String, i64> = HashMap::new();
            {
                let mut q = tx
                    .prepare("SELECT eml_id, id FROM messages WHERE account_id = ?1 AND eml_id IS NOT NULL")
                    .map_err(db_err)?;
                for row in q
                    .query_map([ui_account], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                    })
                    .map_err(db_err)?
                {
                    let (k, id) = row.map_err(db_err)?;
                    existing_msg.insert(k, id);
                }
            }

            let mut upd_conv = tx
                .prepare(
                    "UPDATE conversations SET title = ?2, participants = ?3, last_at = ?4, last_preview = ?5,
                            unread = ?6, has_attachment = ?7, msg_count = ?8, hidden = ?9 WHERE id = ?1",
                )
                .map_err(db_err)?;
            let mut ins_conv = tx
                .prepare(
                    "INSERT INTO conversations(account_id, title, participants, last_at, last_preview, unread,
                                               has_attachment, msg_count, thread_key, hidden)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                )
                .map_err(db_err)?;
            let mut upd_msg = tx
                .prepare(
                    "UPDATE messages SET conversation_id = ?2, sender = ?3, is_sent = ?4, sent_at = ?5,
                            body_text = ?6, attachment_name = ?7, attachment_size = ?8 WHERE id = ?1",
                )
                .map_err(db_err)?;
            let mut ins_msg = tx
                .prepare(
                    "INSERT INTO messages(conversation_id, account_id, sender, is_sent, sent_at, body_text,
                                          attachment_name, attachment_size, eml_id, indexed)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0)",
                )
                .map_err(db_err)?;

            let mut keep_conv: HashSet<i64> = HashSet::new();
            let mut keep_msg: HashSet<&str> = HashSet::new();
            for p in plans {
                let msg_count = p.messages.len() as i64;
                let conv_id = match existing_conv.get(&p.key) {
                    Some(&id) => {
                        upd_conv
                            .execute(params![
                                id,
                                p.title,
                                p.participants,
                                p.last_at,
                                p.last_preview,
                                p.unread,
                                p.has_attachment,
                                msg_count,
                                p.hidden
                            ])
                            .map_err(db_err)?;
                        id
                    }
                    None => {
                        ins_conv
                            .execute(params![
                                ui_account,
                                p.title,
                                p.participants,
                                p.last_at,
                                p.last_preview,
                                p.unread,
                                p.has_attachment,
                                msg_count,
                                p.key,
                                p.hidden
                            ])
                            .map_err(db_err)?;
                        rep.conversations_created += 1;
                        tx.last_insert_rowid()
                    }
                };
                keep_conv.insert(conv_id);
                for m in &p.messages {
                    keep_msg.insert(m.eml_id.as_str());
                    match existing_msg.get(&m.eml_id) {
                        Some(&id) => {
                            upd_msg
                                .execute(params![
                                    id,
                                    conv_id,
                                    m.sender,
                                    m.is_sent,
                                    m.sent_at,
                                    m.snippet,
                                    m.attachment_name,
                                    m.attachment_size
                                ])
                                .map_err(db_err)?;
                        }
                        None => {
                            ins_msg
                                .execute(params![
                                    conv_id,
                                    ui_account,
                                    m.sender,
                                    m.is_sent,
                                    m.sent_at,
                                    m.snippet,
                                    m.attachment_name,
                                    m.attachment_size,
                                    m.eml_id
                                ])
                                .map_err(db_err)?;
                            rep.messages_added += 1;
                        }
                    }
                }
            }
            rep.conversations = plans.len() as u32;
            rep.messages = keep_msg.len() as u32;

            let mut del_fts = tx
                .prepare("DELETE FROM messages_fts WHERE rowid = ?1")
                .map_err(db_err)?;
            let mut del_msg = tx
                .prepare("DELETE FROM messages WHERE id = ?1")
                .map_err(db_err)?;
            for (eml, id) in &existing_msg {
                if !keep_msg.contains(eml.as_str()) {
                    del_fts.execute([id]).map_err(db_err)?;
                    del_msg.execute([id]).map_err(db_err)?;
                    rep.messages_removed += 1;
                }
            }
            let mut del_conv = tx
                .prepare("DELETE FROM conversations WHERE id = ?1")
                .map_err(db_err)?;
            for id in existing_conv.values() {
                if !keep_conv.contains(id) {
                    del_conv.execute([id]).map_err(db_err)?;
                    rep.conversations_removed += 1;
                }
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(rep)
    }

    /// Mensagens reais ainda fora da busca.
    pub fn fts_pending(&self, limit: u32) -> Result<Vec<FtsPending>, CoreError> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT m.id, m.eml_id, coalesce(nullif(trim(mm.subject), ''), c.title),
                        m.sender || ' ' || coalesce(mm.from_name, '') || ' ' || coalesce(mm.from_addr, ''),
                        coalesce(mm.recipients_json, '[]')
                   FROM messages m
                   JOIN conversations c ON c.id = m.conversation_id
                   LEFT JOIN mail_messages mm ON mm.eml_id = m.eml_id
                  WHERE m.indexed = 0 AND m.eml_id IS NOT NULL
                  LIMIT ?1",
            )
            .map_err(db_err)?;
        stmt.query_map([limit], |r| {
            Ok(FtsPending {
                message_id: r.get(0)?,
                eml_id: r.get(1)?,
                title: r.get(2)?,
                sender: r.get(3)?,
                recipients: {
                    let json: String = r.get(4)?;
                    let list: Vec<(Option<String>, String)> =
                        serde_json::from_str(&json).unwrap_or_default();
                    list.into_iter()
                        .map(|(n, a)| format!("{} {a}", n.unwrap_or_default()))
                        .collect::<Vec<_>>()
                        .join("\n")
                },
            })
        })
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)
    }

    /// Grava as linhas na busca e marca como indexadas.
    pub fn fts_save(&mut self, rows: &[FtsRow]) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        {
            let mut del = tx
                .prepare("DELETE FROM messages_fts WHERE rowid = ?1")
                .map_err(db_err)?;
            let mut ins = tx
                .prepare(
                    "INSERT INTO messages_fts(rowid, title, sender, recipients, files, body)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )
                .map_err(db_err)?;
            let mut done = tx
                .prepare("UPDATE messages SET indexed = 1 WHERE id = ?1")
                .map_err(db_err)?;
            for r in rows {
                del.execute([r.message_id]).map_err(db_err)?;
                ins.execute(params![
                    r.message_id,
                    r.title,
                    r.sender,
                    r.recipients,
                    r.files,
                    r.body
                ])
                .map_err(db_err)?;
                done.execute([r.message_id]).map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)
    }

    /// O usuário mandou sempre carregar as imagens externas deste remetente?
    pub fn image_sender_trusted(&self, address: &str) -> Result<bool, CoreError> {
        self.conn
            .query_row(
                "SELECT 1 FROM image_senders WHERE address = ?1",
                [address.trim()],
                |_| Ok(()),
            )
            .optional()
            .map(|r| r.is_some())
            .map_err(db_err)
    }

    pub fn image_sender_set(
        &self,
        address: &str,
        trusted: bool,
        now: i64,
    ) -> Result<(), CoreError> {
        let a = address.trim();
        if a.is_empty() || a.len() > 320 || !a.contains('@') {
            return Err(CoreError::InvalidInput("remetente".into()));
        }
        if trusted {
            self.conn.execute(
                "INSERT INTO image_senders(address, added_at) VALUES (?1, ?2)
                 ON CONFLICT(address) DO NOTHING",
                rusqlite::params![a, now],
            )
        } else {
            self.conn
                .execute("DELETE FROM image_senders WHERE address = ?1", [a])
        }
        .map(|_| ())
        .map_err(db_err)
    }

    /// Conta real (id em `mail_accounts`) e `.eml` de uma mensagem da
    /// interface, para responder ou encaminhar. `None` se for sintética.
    pub fn reply_source(&self, message_id: i64) -> Result<Option<(String, String)>, CoreError> {
        self.conn
            .query_row(
                // A conta local não envia: quem responde é a primeira conectada.
                "SELECT s.id, m.eml_id FROM messages m
                 JOIN conversations c ON c.id = m.conversation_id
                 JOIN accounts a ON a.id = c.account_id
                 JOIN mail_accounts o ON o.id = a.mail_account_id
                 JOIN mail_accounts s ON s.id = CASE o.local WHEN 0 THEN o.id ELSE
                      (SELECT x.id FROM mail_accounts x WHERE x.local = 0 AND x.removed_at IS NULL
                        ORDER BY x.created_at, x.id LIMIT 1) END
                 WHERE m.id = ?1 AND m.eml_id IS NOT NULL",
                [message_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_err)
    }

    /// `.eml` de mensagens da interface (para ler o texto completo sob demanda).
    pub fn messages_eml(&self, ids: &[i64]) -> Result<HashMap<i64, String>, CoreError> {
        let mut out = HashMap::new();
        let mut stmt = self
            .conn
            .prepare_cached("SELECT eml_id FROM messages WHERE id = ?1 AND eml_id IS NOT NULL")
            .map_err(db_err)?;
        for id in ids {
            if let Some(e) = stmt
                .query_row([id], |r| r.get::<_, String>(0))
                .optional()
                .map_err(db_err)?
            {
                out.insert(*id, e);
            }
        }
        Ok(out)
    }

    /// Quem escreveu na conversa (menos o usuário), de quem falou por último
    /// ao mais antigo, com as mensagens mais novas de cada pessoa (até `each`).
    pub fn conversation_senders(
        &self,
        conversation_id: i64,
        each: usize,
    ) -> Result<Vec<ConversationSender>, CoreError> {
        const MAX_PEOPLE: usize = 30;
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT m.id, m.sent_at, m.sender, mm.from_addr
                   FROM messages m JOIN mail_messages mm ON mm.eml_id = m.eml_id
                  WHERE m.conversation_id = ?1 AND m.is_sent = 0
                  ORDER BY m.sent_at DESC, m.id DESC",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([conversation_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })
            .map_err(db_err)?;
        let mut out: Vec<ConversationSender> = Vec::new();
        for row in rows {
            let (id, at, name, address) = row.map_err(db_err)?;
            let address = address.unwrap_or_default().trim().to_lowercase();
            let same = |p: &ConversationSender| {
                p.address == address && (!address.is_empty() || p.name == name)
            };
            match out.iter().position(same) {
                Some(i) if out[i].messages.len() < each => out[i].messages.push((id, at)),
                Some(_) => {}
                None if out.len() < MAX_PEOPLE => out.push(ConversationSender {
                    name,
                    address,
                    messages: vec![(id, at)],
                }),
                None => {}
            }
        }
        Ok(out)
    }

    /// Quantas mensagens reais ainda faltam extrair e indexar (para o progresso).
    pub fn index_backlog(&self, account_id: &str) -> Result<(u32, u32), CoreError> {
        let extract: u32 = self
            .conn
            .query_row(
                "SELECT count(*) FROM mail_messages WHERE account_id = ?1 AND extract_v < ?2",
                params![account_id, EXTRACT_V],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let fts: u32 = self
            .conn
            .query_row(
                "SELECT count(*) FROM messages WHERE indexed = 0 AND eml_id IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        Ok((extract, fts))
    }

    /// Pastas e marcadores do servidor que têm conversas, para os filtros da
    /// lista. `all` fica de fora (é a visão padrão); `flagged` é virtual no
    /// Gmail e conta pela marca de estrela. Nome bruto: a interface decodifica.
    pub fn server_folder_rows(&self) -> Result<Vec<ServerFolderRow>, CoreError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT b.id, a.id, b.name, b.delimiter, b.role
                   FROM mailboxes b
                   JOIN mail_accounts ma ON ma.id = b.account_id AND ma.removed_at IS NULL
                   JOIN accounts a ON a.mail_account_id = b.account_id
                  WHERE b.present = 1
                    AND (b.selectable = 1 OR b.role = 'flagged')
                    AND COALESCE(b.role, '') <> 'all'
                  ORDER BY a.id, b.id",
            )
            .map_err(db_err)?;
        let mut rows: Vec<ServerFolderRow> = stmt
            .query_map([], |r| {
                Ok(ServerFolderRow {
                    mailbox: MailboxRef {
                        id: r.get(0)?,
                        account_id: r.get(1)?,
                        name: r.get(2)?,
                        delimiter: r.get(3)?,
                        role: r.get(4)?,
                    },
                    conversations: 0,
                    unread: 0,
                })
            })
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)?;
        let mut by_box = self
            .conn
            .prepare_cached(
                "SELECT count(*), COALESCE(sum(c.unread > 0), 0) FROM conversations c
                  WHERE c.id IN (SELECT m.conversation_id FROM message_locations l
                                   JOIN messages m ON m.eml_id = l.eml_id
                                  WHERE l.mailbox_id = ?1 AND (l.remote_state = 'present' OR l.retired_at IS NOT NULL))",
            )
            .map_err(db_err)?;
        let mut by_star = self
            .conn
            .prepare_cached(
                "SELECT count(*), COALESCE(sum(c.unread > 0), 0) FROM conversations c
                  WHERE c.hidden = 0
                    AND c.id IN (SELECT m.conversation_id FROM message_locations l
                                   JOIN messages m ON m.eml_id = l.eml_id
                                   JOIN mailboxes b ON b.id = l.mailbox_id
                                  WHERE b.account_id = (SELECT account_id FROM mailboxes WHERE id = ?1)
                                    AND (l.flags & 4) = 4 AND (l.remote_state = 'present' OR l.retired_at IS NOT NULL))",
            )
            .map_err(db_err)?;
        for row in &mut rows {
            let stmt = if row.mailbox.role.as_deref() == Some("flagged") {
                &mut by_star
            } else {
                &mut by_box
            };
            let (n, unread): (i64, i64) = stmt
                .query_row([row.mailbox.id], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(db_err)?;
            row.conversations = n as u32;
            row.unread = unread as u32;
        }
        rows.retain(|r| r.conversations > 0 || r.mailbox.role.as_deref() == Some("inbox"));
        Ok(rows)
    }

    /// Pastas comuns da conta para onde a conversa pode ir (ação `Move`).
    /// Lixeira, Spam, Enviados e Rascunhos ficam de fora.
    pub fn move_targets(&self, conversation_id: i64) -> Result<Vec<MailboxRef>, CoreError> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT b.id, a.id, b.name, b.delimiter, b.role
                   FROM conversations c
                   JOIN accounts a ON a.id = c.account_id
                   JOIN mail_accounts ma ON ma.id = a.mail_account_id
                   JOIN mailboxes b ON b.account_id = ma.id
                  WHERE c.id = ?1 AND ma.removed_at IS NULL AND ma.enabled = 1
                    AND b.present = 1 AND b.selectable = 1
                    AND coalesce(b.role, 'archive') IN ('archive', 'inbox')
                    -- Já está toda lá.
                    AND EXISTS (SELECT 1 FROM messages m WHERE m.conversation_id = c.id
                         AND m.eml_id IS NOT NULL AND m.is_sent = 0
                         AND NOT EXISTS (SELECT 1 FROM message_locations l
                              WHERE l.eml_id = m.eml_id AND l.mailbox_id = b.id
                                AND l.remote_state = 'present'))
                  ORDER BY b.id",
            )
            .map_err(db_err)?;
        stmt.query_map([conversation_id], |r| {
            Ok(MailboxRef {
                id: r.get(0)?,
                account_id: r.get(1)?,
                name: r.get(2)?,
                delimiter: r.get(3)?,
                role: r.get(4)?,
            })
        })
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)
    }

    /// Pastas do servidor onde a conversa está (inclui "Com estrela" quando
    /// alguma mensagem tem a marca).
    pub fn conversation_mailboxes(
        &self,
        conversation_id: i64,
    ) -> Result<Vec<MailboxRef>, CoreError> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT b.id, a.id, b.name, b.delimiter, b.role
                   FROM mailboxes b JOIN accounts a ON a.mail_account_id = b.account_id
                  WHERE b.id IN (SELECT l.mailbox_id FROM messages m
                                   JOIN message_locations l ON l.eml_id = m.eml_id
                                  WHERE m.conversation_id = ?1 AND (l.remote_state = 'present' OR l.retired_at IS NOT NULL))
                     OR (b.role = 'flagged' AND EXISTS (
                           SELECT 1 FROM messages m
                             JOIN message_locations l ON l.eml_id = m.eml_id
                             JOIN mailboxes x ON x.id = l.mailbox_id
                            WHERE m.conversation_id = ?1 AND x.account_id = b.account_id
                              AND (l.flags & 4) = 4 AND (l.remote_state = 'present' OR l.retired_at IS NOT NULL)))
                  ORDER BY b.id",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([conversation_id], |r| {
                Ok(MailboxRef {
                    id: r.get(0)?,
                    account_id: r.get(1)?,
                    name: r.get(2)?,
                    delimiter: r.get(3)?,
                    role: r.get(4)?,
                })
            })
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        Ok(rows
            .into_iter()
            .filter(|m| m.role.as_deref() != Some("all"))
            .collect())
    }
}

/// Pasta do servidor (nome bruto, como o servidor envia).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailboxRef {
    pub id: i64,
    /// Conta da interface (`accounts.id`).
    pub account_id: i64,
    pub name: String,
    pub delimiter: Option<String>,
    pub role: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerFolderRow {
    pub mailbox: MailboxRef,
    pub conversations: u32,
    pub unread: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eml::no_faults;
    use crate::synthetic::{SeedConfig, seed};

    const ACC: &str = "6f1c1f0e-2222-4222-8222-222222222222";

    fn store_with_eml(n: usize) -> (Store, Vec<String>, std::path::PathBuf) {
        let mut s = Store::open_in_memory().unwrap();
        let dir = std::env::temp_dir().join(format!("mf-threads-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let ids = (0..n)
            .map(|i| {
                let raw = format!("Subject: {i}\r\n\r\ncorpo {i}\r\n");
                s.eml_persist(&dir, ACC, &mut raw.as_bytes(), &no_faults)
                    .unwrap()
                    .id
            })
            .collect();
        (s, ids, dir)
    }

    fn msg(eml: &str, at: i64) -> MsgPlan {
        MsgPlan {
            eml_id: eml.into(),
            sender: "Ana".into(),
            is_sent: false,
            sent_at: at,
            snippet: format!("prévia {at}"),
            attachment_name: None,
            attachment_size: None,
        }
    }

    fn conv(key: &str, msgs: Vec<MsgPlan>) -> ConvPlan {
        ConvPlan {
            key: key.into(),
            title: format!("T {key}"),
            participants: "Ana".into(),
            last_at: msgs.last().unwrap().sent_at,
            last_preview: "p".into(),
            unread: 1,
            has_attachment: false,
            hidden: false,
            messages: msgs,
        }
    }

    #[test]
    fn notices_count_only_what_arrived_since_the_last_one() {
        let (mut s, e, dir) = store_with_eml(5);
        let ui = s.ui_account_for_mail(ACC, "Conta", "a@x.org").unwrap();
        let apply = |s: &mut Store, plans: &[ConvPlan]| s.threads_apply(ui, plans).unwrap();
        let count = |s: &Store| s.take_unnoticed(10, 4).unwrap().count;
        let base = conv("k1", vec![msg(&e[0], 20)]);
        apply(&mut s, std::slice::from_ref(&base));
        // Primeira vez: só marca o que já estava aqui.
        assert_eq!(count(&s), 0);

        let mut sent = msg(&e[1], 22);
        sent.is_sent = true;
        let mut read = conv("k3", vec![msg(&e[3], 24)]);
        read.unread = 0;
        let plans = [
            conv("k1", vec![msg(&e[0], 20), msg(&e[2], 21), sent]),
            read,
            // Histórico que só agora foi baixado.
            conv("k4", vec![msg(&e[4], 5)]),
        ];
        apply(&mut s, &plans);
        let n = s.take_unnoticed(10, 4).unwrap();
        assert_eq!((n.count, n.senders), (1, vec!["Ana".to_string()]));
        // Avisado uma vez, não volta, nem ao reorganizar.
        assert_eq!(count(&s), 0);
        apply(&mut s, &plans);
        assert_eq!(count(&s), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn senders_are_grouped_by_address_newest_first() {
        let (mut s, e, dir) = store_with_eml(5);
        let ui = s.ui_account_for_mail(ACC, "Conta", "a@x.org").unwrap();
        for (i, from) in [
            "ana@x.org",
            "Ana@x.org",
            "bia@x.org",
            "a@x.org",
            "ana@x.org",
        ]
        .iter()
        .enumerate()
        {
            s.conn
                .execute(
                    "INSERT INTO mail_messages(eml_id, account_id, from_addr, summarized_at) VALUES (?1, ?2, ?3, 0)",
                    params![e[i], ACC, from],
                )
                .unwrap();
        }
        let mut bia = msg(&e[2], 4);
        bia.sender = "Bia".into();
        let mut sent = msg(&e[3], 5);
        sent.is_sent = true;
        let msgs = vec![msg(&e[0], 1), msg(&e[1], 2), msg(&e[4], 3), bia, sent];
        s.threads_apply(ui, &[conv("k", msgs)]).unwrap();
        let id = s
            .conn
            .query_row("SELECT id FROM conversations", [], |r| r.get(0))
            .unwrap();
        let v = s.conversation_senders(id, 2).unwrap();
        let got: Vec<_> = v
            .iter()
            .map(|p| {
                let at: Vec<i64> = p.messages.iter().map(|m| m.1).collect();
                (p.name.as_str(), p.address.as_str(), at)
            })
            .collect();
        assert_eq!(
            got,
            [
                ("Bia", "bia@x.org", vec![4]),
                ("Ana", "ana@x.org", vec![3, 2])
            ]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn apply_is_idempotent_keeps_user_state_and_cleans_search() {
        let (mut s, e, dir) = store_with_eml(3);
        let ui = s.ui_account_for_mail(ACC, "Conta", "a@x.org").unwrap();
        assert_eq!(
            s.ui_account_for_mail(ACC, "Conta 2", "a@x.org").unwrap(),
            ui
        );

        let r = s
            .threads_apply(
                ui,
                &[
                    conv("k1", vec![msg(&e[0], 1), msg(&e[1], 2)]),
                    conv("k2", vec![msg(&e[2], 3)]),
                ],
            )
            .unwrap();
        assert_eq!((r.conversations_created, r.messages_added), (2, 3));
        // Fixa k1 e indexa tudo.
        s.conn
            .execute(
                "UPDATE conversations SET pinned = 1 WHERE thread_key = 'k1'",
                [],
            )
            .unwrap();
        let pending = s.fts_pending(10).unwrap();
        assert_eq!(pending.len(), 3);
        let rows: Vec<_> = pending
            .iter()
            .map(|p| FtsRow {
                message_id: p.message_id,
                title: p.title.clone(),
                sender: p.sender.clone(),
                body: "palavraunica".into(),
                ..FtsRow::default()
            })
            .collect();
        s.fts_save(&rows).unwrap();
        assert!(s.fts_pending(10).unwrap().is_empty());

        // Mesmo plano de novo: nada criado nem removido.
        let again = s
            .threads_apply(
                ui,
                &[
                    conv("k1", vec![msg(&e[0], 1), msg(&e[1], 2)]),
                    conv("k2", vec![msg(&e[2], 3)]),
                ],
            )
            .unwrap();
        assert_eq!(
            (
                again.conversations_created,
                again.messages_added,
                again.messages_removed,
                again.conversations_removed
            ),
            (0, 0, 0, 0)
        );

        // e[2] passa a responder k1; e[1] deixa de aparecer (foi para a Lixeira).
        let r = s
            .threads_apply(ui, &[conv("k1", vec![msg(&e[0], 1), msg(&e[2], 3)])])
            .unwrap();
        assert_eq!((r.messages_removed, r.conversations_removed), (1, 1));
        let pinned: bool = s
            .conn
            .query_row(
                "SELECT pinned FROM conversations WHERE thread_key = 'k1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(pinned, "fixar sobrevive ao recálculo");
        let hits: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM messages_fts WHERE messages_fts MATCH 'palavraunica'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hits, 2, "mensagem removida sai da busca");
        // O .eml continua guardado.
        assert_eq!(s.eml_stats().unwrap().complete, 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn purge_removes_only_synthetic_data() {
        let (mut s, e, dir) = store_with_eml(1);
        seed(
            &mut s,
            &SeedConfig {
                accounts: 1,
                messages: 50,
                now: 1_700_000_000,
                ..SeedConfig::default()
            },
        )
        .unwrap();
        let ui = s.ui_account_for_mail(ACC, "Conta", "a@x.org").unwrap();
        s.threads_apply(ui, &[conv("k", vec![msg(&e[0], 1)])])
            .unwrap();
        s.folder_create("Minha pasta", None).unwrap();
        // Subpasta do usuário dentro de uma pasta do gerador: as duas ficam.
        s.folder_create("Minha sub", Some(3)).unwrap();

        assert!(s.synthetic_purge().unwrap());
        assert!(!s.synthetic_purge().unwrap());
        let count = |sql: &str| -> i64 { s.conn.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(count("SELECT count(*) FROM accounts"), 1);
        assert_eq!(count("SELECT count(*) FROM conversations"), 1);
        assert_eq!(count("SELECT count(*) FROM messages"), 1);
        assert_eq!(count("SELECT count(*) FROM invites"), 0);
        assert_eq!(
            count("SELECT count(*) FROM folders WHERE name = 'Minha pasta'"),
            1
        );
        assert_eq!(count("SELECT count(*) FROM folders WHERE kind = 'imap'"), 0);
        assert!(!s.dataset_info().unwrap().synthetic);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn server_folders_filter_and_hide_spam_only_conversations() {
        use mailflow_core::{ConversationQuery, SearchQuery};
        let (mut s, e, dir) = store_with_eml(3);
        s.conn
            .execute(
                "INSERT INTO mail_accounts (id, settings_json, created_at) VALUES (?1, '{}', 0)",
                [ACC],
            )
            .unwrap();
        let ui = s.ui_account_for_mail(ACC, "Conta", "a@x.org").unwrap();
        let boxes = [
            ("INBOX", Some("inbox"), 1),
            ("[Gmail]", None, 0),
            ("[Gmail]/Spam", Some("junk"), 1),
            ("[Gmail]/Com estrela", Some("flagged"), 1),
            ("[Gmail]/Todos os e-mails", Some("all"), 1),
            ("Not&AO0-cias", None, 1),
            ("Vazia", None, 1),
        ];
        let mut ids = HashMap::new();
        for (name, role, selectable) in boxes {
            s.conn
                .execute(
                    "INSERT INTO mailboxes (account_id, name, delimiter, role, selectable)
                     VALUES (?1, ?2, '/', ?3, ?4)",
                    params![ACC, name, role, selectable],
                )
                .unwrap();
            ids.insert(name, s.conn.last_insert_rowid());
        }
        // e0: entrada com estrela e lida; e1: só no Spam; e2: marcador, não lida.
        let locs = [
            ("INBOX", &e[0], 5),
            ("[Gmail]/Todos os e-mails", &e[0], 5),
            ("[Gmail]/Spam", &e[1], 1),
            ("Not&AO0-cias", &e[2], 0),
        ];
        for (i, (mb, eml, flags)) in locs.iter().enumerate() {
            s.conn
                .execute(
                    "INSERT INTO message_locations (mailbox_id, uid_validity, uid, eml_id, flags, first_seen_at)
                     VALUES (?1, 1, ?2, ?3, ?4, 0)",
                    params![ids[mb], i as i64 + 1, eml, flags],
                )
                .unwrap();
        }
        let mut spam = conv("k2", vec![msg(&e[1], 2)]);
        spam.hidden = true;
        s.threads_apply(
            ui,
            &[
                conv("k1", vec![msg(&e[0], 1)]),
                spam,
                conv("k3", vec![msg(&e[2], 3)]),
            ],
        )
        .unwrap();
        let rows: Vec<(i64, String)> = s
            .fts_pending(10)
            .unwrap()
            .iter()
            .map(|p| (p.message_id, p.title.clone()))
            .collect();
        let fts: Vec<_> = rows
            .into_iter()
            .map(|(message_id, title)| FtsRow {
                message_id,
                title,
                body: "termocomum".into(),
                ..FtsRow::default()
            })
            .collect();
        s.fts_save(&fts).unwrap();

        let keys = |s: &Store, mailbox_id: Option<i64>| -> Vec<String> {
            let page = s
                .conversations_list(&ConversationQuery {
                    mailbox_id,
                    limit: 50,
                    ..ConversationQuery::default()
                })
                .unwrap();
            page.items.iter().map(|c| c.title.clone()).collect()
        };
        assert_eq!(
            keys(&s, None),
            ["T k3", "T k1"],
            "só-Spam fica fora da lista padrão"
        );
        assert_eq!(keys(&s, Some(ids["[Gmail]/Spam"])), ["T k2"]);
        assert_eq!(keys(&s, Some(ids["[Gmail]/Com estrela"])), ["T k1"]);
        assert_eq!(keys(&s, Some(ids["Not&AO0-cias"])), ["T k3"]);
        assert!(
            s.conversations_list(&ConversationQuery {
                mailbox_id: Some(9999),
                limit: 10,
                ..ConversationQuery::default()
            })
            .is_err()
        );
        let find = |text: &str, mailbox: Option<&str>| {
            s.search(&SearchQuery {
                text: text.into(),
                mailbox_id: mailbox.map(|m| ids[m]),
                limit: 10,
                ..SearchQuery::default()
            })
            .unwrap()
        };
        let found = |text: &str, mailbox: Option<&str>| -> Vec<String> {
            find(text, mailbox)
                .items
                .into_iter()
                .map(|h| h.title)
                .collect()
        };
        assert_eq!(find("termocomum", None).pending, 0);
        assert_eq!(
            found("termocomum", None),
            ["T k3", "T k1"],
            "conversa oculta fica fora da busca"
        );
        assert_eq!(found("termocomum", Some("[Gmail]/Spam")), ["T k2"]);
        assert_eq!(found("termocomum", Some("[Gmail]/Com estrela")), ["T k1"]);
        assert!(found("termocomum", Some("Vazia")).is_empty());
        assert_eq!(found("antes:1971 assunto:k3", None), ["T k3"]);
        // Só filtros, sem palavra.
        assert_eq!(found("antes:1971", None), ["T k3", "T k1"]);
        assert!(found("depois:1971", None).is_empty());
        assert!(found("tem:anexo", None).is_empty());

        let folders: Vec<(String, u32, u32)> = s
            .server_folder_rows()
            .unwrap()
            .into_iter()
            .map(|r| (r.mailbox.name, r.conversations, r.unread))
            .collect();
        assert_eq!(
            folders,
            [
                ("INBOX".to_string(), 1, 1),
                ("[Gmail]/Spam".to_string(), 1, 1),
                ("[Gmail]/Com estrela".to_string(), 1, 1),
                ("Not&AO0-cias".to_string(), 1, 1),
            ]
        );
        let k1: i64 = s
            .conn
            .query_row(
                "SELECT id FROM conversations WHERE thread_key = 'k1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let in_k1: Vec<String> = s
            .conversation_mailboxes(k1)
            .unwrap()
            .into_iter()
            .map(|m| m.name)
            .collect();
        assert_eq!(in_k1, ["INBOX", "[Gmail]/Com estrela"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn image_senders_roundtrip_case_insensitive() {
        let s = Store::open_in_memory().unwrap();
        assert!(!s.image_sender_trusted("Ana@Example.test").unwrap());
        s.image_sender_set("ana@example.test", true, 1).unwrap();
        s.image_sender_set("ana@example.test", true, 2).unwrap();
        assert!(s.image_sender_trusted("ANA@example.test").unwrap());
        s.image_sender_set("Ana@Example.test", false, 3).unwrap();
        assert!(!s.image_sender_trusted("ana@example.test").unwrap());
        assert!(s.image_sender_set("x", true, 1).is_err());
    }
}
