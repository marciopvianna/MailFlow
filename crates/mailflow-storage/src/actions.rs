//! Fila de ações no servidor (ADR 0019): marcar lida, arquivar, mover para a
//! Lixeira e restaurar. Aqui só se escolhe o alvo exato e se guarda o estado;
//! quem fala com o servidor é o motor.

use mailflow_core::{ConversationAction, CoreError};
use rusqlite::{OptionalExtension, params};

use crate::{Store, db_err, mail::now};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionOp {
    Seen,
    Unseen,
    Star,
    Unstar,
    Move,
}

impl ActionOp {
    fn as_str(self) -> &'static str {
        match self {
            ActionOp::Seen => "seen",
            ActionOp::Unseen => "unseen",
            ActionOp::Star => "star",
            ActionOp::Unstar => "unstar",
            ActionOp::Move => "move",
        }
    }

    fn parse(s: &str) -> ActionOp {
        match s {
            "seen" => ActionOp::Seen,
            "unseen" => ActionOp::Unseen,
            "star" => ActionOp::Star,
            "unstar" => ActionOp::Unstar,
            _ => ActionOp::Move,
        }
    }

    /// A decisão contrária sobre a mesma coisa (a própria, ao mover).
    fn opposite(self) -> ActionOp {
        match self {
            ActionOp::Seen => ActionOp::Unseen,
            ActionOp::Unseen => ActionOp::Seen,
            ActionOp::Star => ActionOp::Unstar,
            ActionOp::Unstar => ActionOp::Star,
            ActionOp::Move => ActionOp::Move,
        }
    }

    /// (bit da marca, ligar ou desligar); `None` ao mover.
    fn flag(self) -> Option<(u8, bool)> {
        match self {
            ActionOp::Seen => Some((1, true)),
            ActionOp::Unseen => Some((1, false)),
            ActionOp::Star => Some((4, true)),
            ActionOp::Unstar => Some((4, false)),
            ActionOp::Move => None,
        }
    }
}

/// Uma mensagem numa pasta do servidor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionTarget {
    pub mailbox_id: i64,
    pub uid_validity: u32,
    pub uid: u32,
    pub eml_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionPlan {
    pub conversation_id: i64,
    pub account_id: String,
    pub action: ConversationAction,
    pub op: ActionOp,
    /// Pasta de destino de um `Move`; `None` se o servidor não tem a pasta.
    pub destination: Option<i64>,
    pub targets: Vec<ActionTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionRow {
    pub id: i64,
    pub mailbox_id: i64,
    pub mailbox: String,
    pub uid_validity: u32,
    pub uid: u32,
    pub eml_id: String,
    pub op: ActionOp,
    /// Origem é "Todos os e-mails" do Gmail: a mensagem nunca sai de lá.
    pub from_all: bool,
    pub to_trash: bool,
    /// (id, nome bruto) do destino.
    pub destination: Option<(i64, String)>,
    pub attempts: u32,
}

const MAX_BACKOFF: i64 = 3600;

impl Store {
    /// Alvos exatos da ação, sem gravar nada; `message` limita a uma mensagem
    /// da conversa; `to` é a pasta de um `Move`. `None`: a conversa não é de uma
    /// conta de e-mail ativa (importada, sintética ou desconectada).
    pub fn action_plan(
        &self,
        conversation_id: i64,
        action: ConversationAction,
        message: Option<i64>,
        to: Option<i64>,
    ) -> Result<Option<ActionPlan>, CoreError> {
        let account: Option<String> = self
            .conn
            .query_row(
                "SELECT a.mail_account_id FROM conversations c
                   JOIN accounts a ON a.id = c.account_id
                   JOIN mail_accounts ma ON ma.id = a.mail_account_id
                  WHERE c.id = ?1 AND ma.removed_at IS NULL AND ma.enabled = 1",
                [conversation_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let Some(account_id) = account else {
            return Ok(None);
        };
        let (op, folder_roles): (ActionOp, &[&str]) = match action {
            ConversationAction::Read => (ActionOp::Seen, &[]),
            ConversationAction::Unread => (ActionOp::Unseen, &[]),
            // O Gmail não tem pasta de arquivo: sair da Caixa de entrada para
            // "Todos os e-mails" é arquivar.
            ConversationAction::Archive => (ActionOp::Move, &["archive", "all"]),
            ConversationAction::Trash => (ActionOp::Move, &["trash"]),
            ConversationAction::Restore => (ActionOp::Move, &["inbox"]),
            ConversationAction::Star => (ActionOp::Star, &[]),
            ConversationAction::Unstar => (ActionOp::Unstar, &[]),
            ConversationAction::Move => (ActionOp::Move, &[]),
        };
        let mut destination = None;
        if let (ConversationAction::Move, Some(id)) = (action, to) {
            // Só pasta comum desta conta: Lixeira e Spam têm ações próprias.
            destination = self
                .conn
                .query_row(
                    "SELECT id FROM mailboxes WHERE account_id = ?1 AND id = ?2 AND present = 1
                        AND selectable = 1 AND coalesce(role, 'archive') IN ('archive', 'inbox')",
                    params![account_id, id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db_err)?;
        }
        for role in folder_roles {
            destination = self
                .conn
                .query_row(
                    "SELECT id FROM mailboxes WHERE account_id = ?1 AND role = ?2
                        AND present = 1 AND selectable = 1 ORDER BY id LIMIT 1",
                    params![account_id, role],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db_err)?;
            if destination.is_some() {
                break;
            }
        }
        // Não lida: só a última mensagem recebida, como nos outros programas.
        // Estrela: só a última mensagem.
        // A mesma mensagem guardada duas vezes (mesmo Message-ID) vai junto.
        let mut stmt = self
            .conn
            .prepare(
                "WITH chosen AS (
                     SELECT eml_id FROM messages
                      WHERE conversation_id = ?1 AND eml_id IS NOT NULL AND (NOT ?3 OR is_sent = 0)
                        AND (?4 IS NULL OR id = ?4)
                      ORDER BY sent_at DESC, id DESC LIMIT CASE WHEN ?3 OR ?5 THEN 1 ELSE -1 END),
                 twins AS (
                     SELECT eml_id FROM chosen
                     UNION
                     SELECT b.eml_id FROM chosen c
                       JOIN mail_messages a ON a.eml_id = c.eml_id
                       JOIN mail_messages b ON b.account_id = a.account_id AND b.message_id = a.message_id)
                 SELECT l.mailbox_id, l.uid_validity, l.uid, l.eml_id, coalesce(b.role, ''), l.gm_msgid, l.flags
                   FROM twins t
                   JOIN message_locations l ON l.eml_id = t.eml_id
                   JOIN mailboxes b ON b.id = l.mailbox_id
                  WHERE b.account_id = ?2 AND b.present = 1 AND b.selectable = 1
                    AND l.remote_state = 'present' AND l.uid_validity = b.uid_validity
                  -- No Gmail fica a primeira de cada mensagem: um marcador, não \"Todos\".
                  ORDER BY coalesce(b.role, '') = 'all', l.mailbox_id, l.uid",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(
                params![
                    conversation_id,
                    account_id,
                    action == ConversationAction::Unread,
                    message,
                    action == ConversationAction::Star
                ],
                |r| {
                    Ok((
                        ActionTarget {
                            mailbox_id: r.get(0)?,
                            uid_validity: r.get(1)?,
                            uid: r.get(2)?,
                            eml_id: r.get(3)?,
                        },
                        r.get::<_, String>(4)?,
                        r.get::<_, Option<i64>>(5)?,
                        r.get::<_, i64>(6)?,
                    ))
                },
            )
            .map_err(db_err)?;
        let rows: Vec<_> = rows.collect::<Result<_, _>>().map_err(db_err)?;
        let any = |roles: &[&str]| rows.iter().any(|r| roles.contains(&r.1.as_str()));
        // Restaurar tira da Lixeira ou do Spam; sem isso, desarquiva.
        let thrown = any(&["trash", "junk"]);
        let in_inbox = any(&["inbox"]);
        // No Gmail, mover tira da Caixa de entrada e põe o marcador; os outros
        // marcadores que a mensagem já tem não são tocados.
        let gm_in_inbox: std::collections::HashSet<i64> = rows
            .iter()
            .filter(|r| r.1 == "inbox")
            .filter_map(|r| r.2)
            .collect();
        let gm_at_target: std::collections::HashSet<i64> = rows
            .iter()
            .filter(|r| Some(r.0.mailbox_id) == destination)
            .filter_map(|r| r.2)
            .collect();
        let mut seen_gm = std::collections::HashSet::new();
        let mut targets = Vec::new();
        for (t, role, gm, flags) in rows {
            let (seen, starred) = (flags & 1 == 1, flags & 4 == 4);
            let wanted = role != "drafts"
                && match action {
                    ConversationAction::Read => !seen,
                    ConversationAction::Unread => seen,
                    ConversationAction::Archive => role == "inbox",
                    ConversationAction::Trash => role != "trash",
                    ConversationAction::Restore if thrown => role == "trash" || role == "junk",
                    ConversationAction::Restore => {
                        !in_inbox && (role == "archive" || (role == "all" && gm.is_some()))
                    }
                    ConversationAction::Star => !starred,
                    ConversationAction::Unstar => starred,
                    ConversationAction::Move => match gm {
                        Some(g) if gm_in_inbox.contains(&g) => role == "inbox",
                        Some(g) => role == "all" && !gm_at_target.contains(&g),
                        None => {
                            Some(t.mailbox_id) != destination
                                && !matches!(role.as_str(), "sent" | "trash" | "junk")
                        }
                    },
                };
            // No Gmail lida e Lixeira valem para a mensagem, não para o marcador.
            if wanted && gm.is_none_or(|g| seen_gm.insert(g)) {
                targets.push(t);
            }
        }
        Ok(Some(ActionPlan {
            conversation_id,
            account_id,
            action,
            op,
            destination,
            targets,
        }))
    }

    /// Põe a ação na fila e já mostra o efeito na lista. Devolve o lote, que
    /// serve para desfazer.
    pub fn actions_enqueue(&mut self, p: &ActionPlan, not_before: i64) -> Result<i64, CoreError> {
        let at = now();
        let tx = self.conn.transaction().map_err(db_err)?;
        let batch: i64 = tx
            .query_row(
                "SELECT coalesce(max(batch), 0) + 1 FROM server_actions",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        for t in &p.targets {
            // A decisão mais nova vale no lugar da que ainda não saiu daqui.
            tx.execute(
                "UPDATE server_actions SET state = 'cancelled', updated_at = ?5
                  WHERE mailbox_id = ?1 AND uid_validity = ?2 AND uid = ?3
                    AND op IN (?4, ?6) AND state = 'pending'",
                params![
                    t.mailbox_id,
                    t.uid_validity,
                    t.uid,
                    p.op.as_str(),
                    at,
                    p.op.opposite().as_str()
                ],
            )
            .map_err(db_err)?;
            tx.execute(
                "INSERT INTO server_actions(batch, account_id, mailbox_id, uid_validity, uid, eml_id, op,
                                            target_mailbox_id, not_before, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
                params![
                    batch,
                    p.account_id,
                    t.mailbox_id,
                    t.uid_validity,
                    t.uid,
                    t.eml_id,
                    p.op.as_str(),
                    p.destination,
                    not_before,
                    at
                ],
            )
            .map_err(db_err)?;
            if let Some((bit, on)) = p.op.flag() {
                set_flag(&tx, &t.eml_id, bit, on)?;
            }
        }
        let quick = match p.action {
            ConversationAction::Read => "UPDATE conversations SET unread = 0 WHERE id = ?1",
            ConversationAction::Unread => {
                "UPDATE conversations SET unread = max(unread, 1) WHERE id = ?1"
            }
            // Some se não sobrou mensagem fora deste lote.
            ConversationAction::Trash => {
                "UPDATE conversations SET hidden = 1 WHERE id = ?1
                    AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.conversation_id = ?1
                        AND m.eml_id NOT IN (SELECT eml_id FROM server_actions
                                              WHERE op = 'move' AND state = 'pending'))"
            }
            _ => "",
        };
        if !quick.is_empty() {
            tx.execute(quick, [p.conversation_id]).map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(batch)
    }

    /// Arquiva só na lista (até a atividade atual) ou desarquiva. Devolve se
    /// algo mudou.
    pub fn conversation_archive(&self, id: i64, on: bool) -> Result<bool, CoreError> {
        self.conn
            .execute(
                "UPDATE conversations SET archived_through = CASE WHEN ?2 THEN last_at END
                  WHERE id = ?1 AND (?2 OR archived_through IS NOT NULL)",
                params![id, on],
            )
            .map(|n| n > 0)
            .map_err(db_err)
    }

    /// Lida ou não lida numa conta POP3: só aqui, o servidor não guarda isso.
    /// Não lida vale para a última recebida. Devolve se algo mudou.
    pub fn pop3_set_seen(&mut self, conversation_id: i64, seen: bool) -> Result<bool, CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        let n = tx
            .execute(
                "UPDATE pop3_messages SET seen = ?2
                  WHERE seen <> ?2 AND eml_id IN (
                        SELECT m.eml_id FROM messages m
                         WHERE m.conversation_id = ?1 AND m.eml_id IS NOT NULL AND m.is_sent = 0
                         ORDER BY m.sent_at DESC, m.id DESC LIMIT CASE WHEN ?2 THEN -1 ELSE 1 END)",
                params![conversation_id, seen],
            )
            .map_err(db_err)?;
        if n > 0 {
            tx.execute(
                "UPDATE conversations SET unread = (SELECT count(*) FROM messages m
                         JOIN pop3_messages p ON p.eml_id = m.eml_id
                        WHERE m.conversation_id = ?1 AND m.is_sent = 0 AND p.seen = 0)
                  WHERE id = ?1",
                [conversation_id],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(n > 0)
    }

    pub fn message_conversation(&self, message_id: i64) -> Result<i64, CoreError> {
        self.conn
            .query_row(
                "SELECT conversation_id FROM messages WHERE id = ?1",
                [message_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?
            .ok_or(CoreError::NotFound)
    }

    /// Desfaz o que ainda não foi ao servidor. Devolve quantas ações saíram da
    /// fila; zero significa tarde demais. Só para lotes de mover.
    pub fn actions_cancel(&self, batch: i64) -> Result<(u32, Option<String>), CoreError> {
        let account = self
            .conn
            .query_row(
                "SELECT account_id FROM server_actions WHERE batch = ?1 LIMIT 1",
                [batch],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let n = self
            .conn
            .execute(
                "UPDATE server_actions SET state = 'cancelled', updated_at = ?2
                  WHERE batch = ?1 AND op = 'move' AND state = 'pending'",
                params![batch, now()],
            )
            .map_err(db_err)?;
        Ok((n as u32, account))
    }

    /// Conta de novo o prazo de desfazer de um lote que acabou de ser montado.
    pub fn actions_release(&self, batches: &[i64], not_before: i64) -> Result<(), CoreError> {
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        for b in batches {
            tx.execute(
                "UPDATE server_actions SET not_before = ?2 WHERE batch = ?1 AND state = 'pending'",
                params![b, not_before],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)
    }

    pub fn actions_due(&self, account_id: &str, at: i64) -> Result<bool, CoreError> {
        self.conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM server_actions
                                WHERE account_id = ?1 AND state = 'pending' AND not_before <= ?2)",
                params![account_id, at],
                |r| r.get(0),
            )
            .map_err(db_err)
    }

    /// Reserva as ações vencidas: a partir daqui não dá mais para desfazer.
    /// Marcas primeiro, porque mover troca o UID; depois agrupadas por pasta.
    pub fn actions_claim(
        &mut self,
        account_id: &str,
        at: i64,
    ) -> Result<Vec<ActionRow>, CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        let rows = {
            let mut q = tx
                .prepare(
                    "SELECT s.id, s.mailbox_id, b.name, s.uid_validity, s.uid, s.eml_id, s.op,
                            t.id, t.name, s.attempts, coalesce(b.role, '') = 'all',
                            coalesce(t.role, '') = 'trash'
                       FROM server_actions s
                       JOIN mailboxes b ON b.id = s.mailbox_id
                       LEFT JOIN mailboxes t ON t.id = s.target_mailbox_id
                      WHERE s.account_id = ?1 AND s.state = 'pending' AND s.not_before <= ?2
                      ORDER BY s.op = 'move', s.mailbox_id, s.uid_validity, s.op, t.id, s.uid",
                )
                .map_err(db_err)?;
            q.query_map(params![account_id, at], |r| {
                let id: Option<i64> = r.get(7)?;
                let name: Option<String> = r.get(8)?;
                Ok(ActionRow {
                    id: r.get(0)?,
                    mailbox_id: r.get(1)?,
                    mailbox: r.get(2)?,
                    uid_validity: r.get(3)?,
                    uid: r.get(4)?,
                    eml_id: r.get(5)?,
                    op: ActionOp::parse(&r.get::<_, String>(6)?),
                    destination: id.zip(name),
                    attempts: r.get(9)?,
                    from_all: r.get(10)?,
                    to_trash: r.get(11)?,
                })
            })
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?
        };
        for r in &rows {
            tx.execute(
                "UPDATE server_actions SET state = 'running', attempts = attempts + 1, updated_at = ?2
                  WHERE id = ?1",
                params![r.id, now()],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(rows)
    }

    /// O servidor confirmou. Mover tira a mensagem da pasta de origem; no
    /// Gmail, ir para a Lixeira a tira de todos os marcadores. O novo lugar
    /// aparece na próxima sincronização, que também corrige qualquer engano.
    pub fn actions_done(&mut self, rows: &[ActionRow]) -> Result<(), CoreError> {
        let at = now();
        let tx = self.conn.transaction().map_err(db_err)?;
        for r in rows {
            tx.execute(
                "UPDATE server_actions SET state = 'done', last_error = NULL, updated_at = ?2 WHERE id = ?1",
                params![r.id, at],
            )
            .map_err(db_err)?;
            if r.op != ActionOp::Move || (r.from_all && !r.to_trash) {
                continue;
            }
            tx.execute(
                "UPDATE message_locations SET remote_state = 'gone'
                  WHERE (mailbox_id = ?1 AND uid_validity = ?2 AND uid = ?3)
                     OR (eml_id = ?4 AND gm_msgid IS NOT NULL
                         AND (SELECT role FROM mailboxes WHERE id = ?5) = 'trash'
                         AND mailbox_id IN (SELECT id FROM mailboxes
                                             WHERE account_id = (SELECT account_id FROM mailboxes WHERE id = ?1)
                                               AND coalesce(role, '') <> 'trash'))",
                params![
                    r.mailbox_id,
                    r.uid_validity,
                    r.uid,
                    r.eml_id,
                    r.destination.as_ref().map(|d| d.0)
                ],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)
    }

    /// Falha passageira: volta para a fila com espera crescente.
    pub fn actions_retry(&mut self, rows: &[ActionRow], code: &str) -> Result<(), CoreError> {
        let at = now();
        let tx = self.conn.transaction().map_err(db_err)?;
        for r in rows {
            let wait = (60i64 << r.attempts.min(6)).min(MAX_BACKOFF);
            tx.execute(
                "UPDATE server_actions SET state = 'pending', last_error = ?2, not_before = ?3, updated_at = ?4
                  WHERE id = ?1 AND state = 'running'",
                params![r.id, code, at + wait, at],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)
    }

    /// Falha definitiva: nada mudou no servidor, então a tela volta atrás.
    pub fn actions_fail(&mut self, rows: &[ActionRow], code: &str) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db_err)?;
        for r in rows {
            tx.execute(
                "UPDATE server_actions SET state = 'failed', last_error = ?2, updated_at = ?3 WHERE id = ?1",
                params![r.id, code, now()],
            )
            .map_err(db_err)?;
            if let Some((bit, on)) = r.op.flag() {
                set_flag(&tx, &r.eml_id, bit, !on)?;
            }
        }
        tx.commit().map_err(db_err)
    }

    /// No início do app: o que estava em andamento volta para a fila. Repetir
    /// é seguro, porque o alvo é um UID exato.
    pub fn actions_recover(&self) -> Result<u32, CoreError> {
        self.conn
            .execute(
                "UPDATE server_actions SET state = 'pending' WHERE state = 'running'",
                [],
            )
            .map(|n| n as u32)
            .map_err(db_err)
    }
}

fn set_flag(
    tx: &rusqlite::Transaction<'_>,
    eml_id: &str,
    bit: u8,
    on: bool,
) -> Result<(), CoreError> {
    tx.execute(
        "UPDATE message_locations SET flags = CASE WHEN ?3 THEN flags | ?2 ELSE flags & ~?2 END
          WHERE eml_id = ?1",
        params![eml_id, bit, on],
    )
    .map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eml::no_faults;

    const ACC: &str = "6f1c1f0e-3333-4333-8333-333333333333";

    /// Uma conversa do Gmail: a mesma mensagem em Caixa de entrada, marcador e
    /// "Todos os e-mails" (mesmo X-GM-MSGID).
    fn gmail() -> (Store, i64, String, std::path::PathBuf) {
        let mut s = Store::open_in_memory().unwrap();
        let dir = std::env::temp_dir().join(format!("mf-actions-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        s.conn
            .execute(
                "INSERT INTO mail_accounts(id, settings_json, created_at) VALUES (?1, '{}', 0)",
                [ACC],
            )
            .unwrap();
        let eml = s
            .eml_persist(&dir, ACC, &mut &b"Subject: a\r\n\r\na\r\n"[..], &no_faults)
            .unwrap()
            .id;
        let ui = s.ui_account_for_mail(ACC, "Conta", "a@x.org").unwrap();
        s.conn
            .execute_batch(&format!(
                "INSERT INTO mailboxes(id, account_id, name, role, selectable, uid_validity) VALUES
                   (1, '{ACC}', 'Todos', 'all', 1, 7), (2, '{ACC}', 'INBOX', 'inbox', 1, 7),
                   (3, '{ACC}', 'Marcador', NULL, 1, 7), (4, '{ACC}', 'Lixeira', 'trash', 1, 7);
                 INSERT INTO message_locations(mailbox_id, uid_validity, uid, eml_id, first_seen_at, gm_msgid)
                 VALUES (1, 7, 90, '{eml}', 1, 555), (2, 7, 10, '{eml}', 1, 555), (3, 7, 30, '{eml}', 1, 555);
                 INSERT INTO mail_messages(eml_id, account_id, message_id, summarized_at)
                 VALUES ('{eml}', '{ACC}', 'm@x', 0);
                 INSERT INTO conversations(id, account_id, title, participants, last_at, last_preview, unread, thread_key)
                 VALUES (50, {ui}, 't', 'p', 1, 'x', 1, 'k');
                 INSERT INTO messages(conversation_id, account_id, sender, is_sent, sent_at, body_text, eml_id)
                 VALUES (50, {ui}, 'Ana', 0, 1, 'x', '{eml}');"
            ))
            .unwrap();
        (s, 50, eml, dir)
    }

    #[test]
    fn gmail_message_is_acted_on_once_and_archive_goes_to_all_mail() {
        let (mut s, conv, _, dir) = gmail();
        let plan = |s: &Store, a| s.action_plan(conv, a, None, None).unwrap().unwrap();
        for a in [ConversationAction::Read, ConversationAction::Trash] {
            let p = plan(&s, a);
            assert_eq!(
                p.targets.len(),
                1,
                "um comando por mensagem, não por marcador"
            );
            assert_ne!(p.targets[0].mailbox_id, 1);
        }
        let p = plan(&s, ConversationAction::Archive);
        assert_eq!((p.targets[0].mailbox_id, p.destination), (2, Some(1)));
        assert!(plan(&s, ConversationAction::Restore).targets.is_empty());
        assert!(plan(&s, ConversationAction::Unread).targets.is_empty());

        // Lixeira confirmada: a mensagem sai de todos os marcadores.
        let p = plan(&s, ConversationAction::Trash);
        s.actions_enqueue(&p, 0).unwrap();
        let rows = s.actions_claim(ACC, 1).unwrap();
        s.actions_done(&rows).unwrap();
        for m in 1..=3 {
            assert_eq!(s.locations_present(m, 7).unwrap(), 0);
        }
        assert!(s.thread_inputs(ACC).unwrap()[0].junk_or_trash_only);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn gmail_move_keeps_other_labels_and_star_does_not_cancel_read() {
        let (mut s, conv, eml, dir) = gmail();
        let to = |s: &Store, id| {
            s.action_plan(conv, ConversationAction::Move, None, Some(id))
                .unwrap()
                .unwrap()
        };
        // Da Caixa de entrada para o marcador novo.
        s.conn
            .execute(
                "INSERT INTO mailboxes(id, account_id, name, selectable, uid_validity)
                 VALUES (5, ?1, 'Outro', 1, 7)",
                [ACC],
            )
            .unwrap();
        let p = to(&s, 5);
        assert_eq!((p.destination, p.targets.len()), (Some(5), 1));
        assert_eq!(p.targets[0].mailbox_id, 2);
        // Lixeira e "Todos" não são destino desta ação.
        assert_eq!(to(&s, 4).destination, None);
        assert_eq!(to(&s, 1).destination, None);
        // Fora da Caixa de entrada: só acrescenta, a partir de "Todos".
        s.conn
            .execute_batch(
                "UPDATE message_locations SET remote_state = 'gone' WHERE mailbox_id = 2",
            )
            .unwrap();
        assert_eq!(to(&s, 5).targets[0].mailbox_id, 1);
        assert!(to(&s, 3).targets.is_empty(), "já tem o marcador");

        // Estrela e lida são decisões separadas.
        for a in [ConversationAction::Read, ConversationAction::Star] {
            let p = s.action_plan(conv, a, None, None).unwrap().unwrap();
            assert_eq!(p.targets.len(), 1);
            s.actions_enqueue(&p, 0).unwrap();
        }
        assert!(s.conversation_get(conv).unwrap().starred);
        let rows = s.actions_claim(ACC, 1).unwrap();
        assert_eq!(rows.len(), 2);
        // Recusada pelo servidor: a estrela some, a lida fica.
        let star: Vec<_> = rows
            .iter()
            .filter(|r| r.op == ActionOp::Star)
            .cloned()
            .collect();
        s.actions_fail(&star, "protocol").unwrap();
        assert!(!s.conversation_get(conv).unwrap().starred);
        let flags: i64 = s
            .conn
            .query_row(
                "SELECT flags FROM message_locations WHERE eml_id = ?1 LIMIT 1",
                [&eml],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(flags, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn newer_decision_replaces_the_pending_one_and_recovery_requeues() {
        let (mut s, conv, _, dir) = gmail();
        let read = s
            .action_plan(conv, ConversationAction::Read, None, None)
            .unwrap()
            .unwrap();
        s.actions_enqueue(&read, 0).unwrap();
        let unread = s
            .action_plan(conv, ConversationAction::Unread, None, None)
            .unwrap()
            .unwrap();
        s.actions_enqueue(&unread, 0).unwrap();
        let rows = s.actions_claim(ACC, 1).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].op, ActionOp::Unseen);
        // O app fechou no meio.
        assert!(s.actions_claim(ACC, 1).unwrap().is_empty());
        assert_eq!(s.actions_recover().unwrap(), 1);
        let rows = s.actions_claim(ACC, 1).unwrap();
        assert_eq!(rows[0].attempts, 1);
        // Sem rede: espera antes de tentar de novo.
        s.actions_retry(&rows, "connect").unwrap();
        assert!(!s.actions_due(ACC, now() + 60).unwrap());
        assert!(s.actions_due(ACC, now() + 3600).unwrap());
        let _ = std::fs::remove_dir_all(dir);
    }
}
