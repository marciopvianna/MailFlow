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
    Move,
}

impl ActionOp {
    fn as_str(self) -> &'static str {
        match self {
            ActionOp::Seen => "seen",
            ActionOp::Unseen => "unseen",
            ActionOp::Move => "move",
        }
    }

    fn parse(s: &str) -> ActionOp {
        match s {
            "seen" => ActionOp::Seen,
            "unseen" => ActionOp::Unseen,
            _ => ActionOp::Move,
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
    /// da conversa. `None`: a conversa não é de uma
    /// conta de e-mail ativa (importada, sintética ou desconectada).
    pub fn action_plan(
        &self,
        conversation_id: i64,
        action: ConversationAction,
        message: Option<i64>,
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
        };
        let mut destination = None;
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
        // A mesma mensagem guardada duas vezes (mesmo Message-ID) vai junto.
        let mut stmt = self
            .conn
            .prepare(
                "WITH chosen AS (
                     SELECT eml_id FROM messages
                      WHERE conversation_id = ?1 AND eml_id IS NOT NULL AND (NOT ?3 OR is_sent = 0)
                        AND (?4 IS NULL OR id = ?4)
                      ORDER BY sent_at DESC, id DESC LIMIT CASE WHEN ?3 THEN 1 ELSE -1 END),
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
                    message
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
                        r.get::<_, i64>(6)? & 1 == 1,
                    ))
                },
            )
            .map_err(db_err)?;
        let rows: Vec<_> = rows.collect::<Result<_, _>>().map_err(db_err)?;
        let any = |roles: &[&str]| rows.iter().any(|r| roles.contains(&r.1.as_str()));
        // Restaurar tira da Lixeira ou do Spam; sem isso, desarquiva.
        let thrown = any(&["trash", "junk"]);
        let in_inbox = any(&["inbox"]);
        let mut seen_gm = std::collections::HashSet::new();
        let mut targets = Vec::new();
        for (t, role, gm, seen) in rows {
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
                    AND (op = 'move') = ?4 AND state = 'pending'",
                params![
                    t.mailbox_id,
                    t.uid_validity,
                    t.uid,
                    p.op == ActionOp::Move,
                    at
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
            if p.op != ActionOp::Move {
                set_seen(&tx, &t.eml_id, p.op == ActionOp::Seen)?;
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
            if r.op != ActionOp::Move {
                set_seen(&tx, &r.eml_id, r.op == ActionOp::Unseen)?;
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

fn set_seen(tx: &rusqlite::Transaction<'_>, eml_id: &str, seen: bool) -> Result<(), CoreError> {
    tx.execute(
        "UPDATE message_locations SET flags = CASE WHEN ?2 THEN flags | 1 ELSE flags & ~1 END
          WHERE eml_id = ?1",
        params![eml_id, seen],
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
        let plan = |s: &Store, a| s.action_plan(conv, a, None).unwrap().unwrap();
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
    fn newer_decision_replaces_the_pending_one_and_recovery_requeues() {
        let (mut s, conv, _, dir) = gmail();
        let read = s
            .action_plan(conv, ConversationAction::Read, None)
            .unwrap()
            .unwrap();
        s.actions_enqueue(&read, 0).unwrap();
        let unread = s
            .action_plan(conv, ConversationAction::Unread, None)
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
