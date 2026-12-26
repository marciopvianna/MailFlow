//! Política de retenção (spec §9, ADR 0022): escolhe o que pode sair do
//! servidor e guarda a autorização e o resultado de cada remoção. Nada aqui
//! fala com o servidor nem apaga algo local.

use mailflow_core::CoreError;
use mailflow_core::account::IncomingProtocol;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::{Store, db_err, mail::now};

/// Entre ligar a política e a primeira remoção, para dar tempo de desistir.
pub const GRACE_SECS: i64 = 86_400;
/// Mensagem recusada numa rodada só volta a ser avaliada depois disso.
const KEPT_SECS: i64 = 7 * 86_400;
/// Voltou da conferência sem ter saído: pode tentar na próxima rodada.
pub const RETRY: &str = "retry";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Retention {
    /// `None` = manter tudo no servidor.
    pub days: Option<u32>,
    pub since: Option<i64>,
    pub checked_at: Option<i64>,
    /// Por que nada sai agora (código estável).
    pub error: Option<String>,
    pub removed: u32,
}

/// Onde a mensagem está no servidor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Imap {
        mailbox_id: i64,
        mailbox: String,
        uid_validity: u32,
        uid: u32,
    },
    Pop3 {
        uidl: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub eml_id: String,
    pub sha256: String,
    pub size: u64,
    /// Pacote do backup que guarda a mensagem.
    pub pack: String,
    pub place: Place,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removal {
    pub id: i64,
    pub place: Place,
}

/// Mensagens que a política alcança, sem olhar o backup. ?1 conta, ?2 limite
/// de data. Ficam de fora: não lidas, com estrela, rascunhos, já marcadas
/// como apagadas, Lixeira, Spam e qualquer uma com ação do usuário na fila.
const IMAP_REACH: &str = "
    FROM message_locations l
    JOIN mailboxes b ON b.id = l.mailbox_id
    JOIN eml_objects e ON e.id = l.eml_id
   WHERE b.account_id = ?1 AND b.present = 1 AND b.selectable = 1
     AND coalesce(b.role, '') NOT IN ('drafts', 'trash', 'junk', 'all', 'flagged')
     AND l.remote_state = 'present' AND l.uid_validity = b.uid_validity
     AND l.gm_msgid IS NULL
     AND l.first_seen_at <= ?2 AND (l.flags & 29) = 1
     AND e.availability = 'complete'
     AND NOT EXISTS (SELECT 1 FROM server_actions s
                      WHERE s.eml_id = l.eml_id AND s.state IN ('pending', 'running'))";
const POP3_REACH: &str = "
    FROM pop3_messages l
    JOIN eml_objects e ON e.id = l.eml_id
   WHERE l.account_id = ?1 AND l.remote_state = 'present'
     AND l.first_seen_at <= ?2 AND e.availability = 'complete'";

fn cutoff(days: u32, at: i64) -> i64 {
    at - i64::from(days) * 86_400
}

impl Store {
    pub fn retention(&self, account: &str) -> Result<Retention, CoreError> {
        self.conn
            .query_row(
                "SELECT retention_days, retention_since, retention_checked_at, retention_error,
                        (SELECT count(*) FROM retention_removals
                          WHERE account_id = ?1 AND state = 'done')
                   FROM mail_accounts WHERE id = ?1",
                [account],
                |r| {
                    Ok(Retention {
                        days: r.get(0)?,
                        since: r.get(1)?,
                        checked_at: r.get(2)?,
                        error: r.get(3)?,
                        removed: r.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)?
            .ok_or(CoreError::NotFound)
    }

    /// Só chamar com a confirmação do usuário. Encurtar o prazo recomeça a espera.
    pub fn retention_set(&self, account: &str, days: Option<u32>) -> Result<(), CoreError> {
        if days.is_some_and(|d| d > 3650) {
            return Err(CoreError::InvalidInput("prazo de remoção".into()));
        }
        let n = self
            .conn
            .execute(
                "UPDATE mail_accounts SET
                    retention_since = CASE WHEN ?2 IS NULL THEN NULL
                                           WHEN retention_days <= ?2 THEN retention_since
                                           ELSE ?3 END,
                    retention_days = ?2, retention_checked_at = NULL, retention_error = NULL
                  WHERE id = ?1 AND removed_at IS NULL",
                params![account, days, now()],
            )
            .map_err(db_err)?;
        if n == 0 {
            return Err(CoreError::NotFound);
        }
        Ok(())
    }

    pub fn retention_note(&self, account: &str, error: Option<&str>) -> Result<(), CoreError> {
        self.conn
            .execute(
                "UPDATE mail_accounts SET retention_checked_at = ?2, retention_error = ?3 WHERE id = ?1",
                params![account, now(), error],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Condição da conta ou do backup que impede qualquer remoção.
    pub fn retention_block(&self, account: &str) -> Result<Option<&'static str>, CoreError> {
        let a = self.mail_account(account)?;
        if !a.pop3_uidl_reliable {
            return Ok(Some("uidl_unreliable"));
        }
        let gmail: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM message_locations l JOIN mailboxes b ON b.id = l.mailbox_id
                                WHERE b.account_id = ?1 AND l.gm_msgid IS NOT NULL)",
                [account],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        if gmail {
            return Ok(Some("retention_gmail"));
        }
        let Some(t) = self.backup_target()? else {
            return Ok(Some("backup_missing"));
        };
        if t.key_confirmed_at.is_none() {
            return Ok(Some("backup_key"));
        }
        if t.last_error.is_some() {
            return Ok(Some("backup_failed"));
        }
        if t.last_ok_at.is_none() || self.backup_snapshots(&t.id)?.is_empty() {
            return Ok(Some("backup_never"));
        }
        // Outros dispositivos podem depender do que está no servidor.
        let pop3 = a.account.settings.incoming_protocol == IncomingProtocol::Pop3;
        self.sync_retention_block(account, pop3)
    }

    /// Quantas mensagens o prazo alcança hoje, tenham ou não cópia no backup.
    pub fn retention_reach(&self, account: &str, days: u32, at: i64) -> Result<u32, CoreError> {
        let mut n = 0;
        for sql in [IMAP_REACH, POP3_REACH] {
            n += self
                .conn
                .query_row(
                    &format!("SELECT count(*) {sql}"),
                    params![account, cutoff(days, at)],
                    |r| r.get::<_, u32>(0),
                )
                .map_err(db_err)?;
        }
        Ok(n)
    }

    /// Mensagens que podem sair agora, agrupadas por pacote: política ligada
    /// há mais de um dia e cópia num ponto de restauração concluído.
    pub fn retention_candidates(
        &self,
        account: &str,
        at: i64,
        limit: u32,
    ) -> Result<Vec<Candidate>, CoreError> {
        let p = self.retention(account)?;
        let (Some(days), Some(since)) = (p.days, p.since) else {
            return Ok(Vec::new());
        };
        if at < since + GRACE_SECS || self.retention_block(account)?.is_some() {
            return Ok(Vec::new());
        }
        let Some(target) = self.backup_target()? else {
            return Ok(Vec::new());
        };
        // O pacote tem de ser anterior ao último backup que terminou bem: um
        // pacote sem manifesto não dá para restaurar.
        let backed = "
            AND EXISTS (SELECT 1 FROM backup_objects o
                          JOIN backup_packs p ON p.target_id = o.target_id AND p.name = o.pack
                         WHERE o.target_id = ?3 AND o.sha256 = e.sha256 AND p.created_at <= ?4)
            AND NOT EXISTS (SELECT 1 FROM retention_removals r
                             WHERE r.eml_id = l.eml_id
                               AND (r.state = 'running'
                                    OR (r.state = 'kept' AND r.reason <> 'retry' AND r.updated_at > ?5)))
            ORDER BY pack, l.first_seen_at LIMIT ?6";
        let pack = "(SELECT o.pack FROM backup_objects o WHERE o.target_id = ?3 AND o.sha256 = e.sha256) AS pack";
        let args = params![
            account,
            cutoff(days, at),
            target.id,
            target.last_ok_at,
            at - KEPT_SECS,
            limit
        ];
        let mut out = Vec::new();
        let mut st = self
            .conn
            .prepare(&format!(
                "SELECT l.eml_id, e.sha256, e.size, {pack}, l.mailbox_id, b.name, l.uid_validity, l.uid
                 {IMAP_REACH} {backed}"
            ))
            .map_err(db_err)?;
        let rows = st
            .query_map(args, |r| {
                Ok(Candidate {
                    eml_id: r.get(0)?,
                    sha256: r.get(1)?,
                    size: r.get::<_, i64>(2)? as u64,
                    pack: r.get(3)?,
                    place: Place::Imap {
                        mailbox_id: r.get(4)?,
                        mailbox: r.get(5)?,
                        uid_validity: r.get(6)?,
                        uid: r.get(7)?,
                    },
                })
            })
            .map_err(db_err)?;
        for r in rows {
            out.push(r.map_err(db_err)?);
        }
        let mut st = self
            .conn
            .prepare(&format!(
                "SELECT l.eml_id, e.sha256, e.size, {pack}, l.uidl {POP3_REACH} {backed}"
            ))
            .map_err(db_err)?;
        let rows = st
            .query_map(args, |r| {
                Ok(Candidate {
                    eml_id: r.get(0)?,
                    sha256: r.get(1)?,
                    size: r.get::<_, i64>(2)? as u64,
                    pack: r.get(3)?,
                    place: Place::Pop3 { uidl: r.get(4)? },
                })
            })
            .map_err(db_err)?;
        for r in rows {
            out.push(r.map_err(db_err)?);
        }
        Ok(out)
    }

    /// Grava a autorização. A partir daqui o resultado é incerto até ser
    /// conferido no servidor.
    pub fn retention_open(
        &mut self,
        account: &str,
        items: &[&Candidate],
    ) -> Result<Vec<Removal>, CoreError> {
        let at = now();
        let target = self.backup_target()?.ok_or(CoreError::NotFound)?;
        let tx = self.conn.transaction().map_err(db_err)?;
        let mut out = Vec::new();
        for c in items {
            let (mb, validity, uid, uidl) = parts(&c.place);
            tx.execute(
                "INSERT INTO retention_removals(account_id, eml_id, mailbox_id, uid_validity, uid, uidl,
                                                backup_target_id, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
                params![account, c.eml_id, mb, validity, uid, uidl, target.id, at],
            )
            .map_err(db_err)?;
            out.push(Removal {
                id: tx.last_insert_rowid(),
                place: c.place.clone(),
            });
        }
        tx.commit().map_err(db_err)?;
        Ok(out)
    }

    /// Remoções cujo resultado ainda não foi conferido.
    pub fn retention_pending(&self, account: &str) -> Result<Vec<Removal>, CoreError> {
        let mut st = self
            .conn
            .prepare(
                "SELECT r.id, r.uidl, r.mailbox_id, b.name, r.uid_validity, r.uid
                   FROM retention_removals r LEFT JOIN mailboxes b ON b.id = r.mailbox_id
                  WHERE r.account_id = ?1 AND r.state = 'running'
                  ORDER BY r.mailbox_id, r.uid_validity, r.uid",
            )
            .map_err(db_err)?;
        st.query_map([account], |r| {
            Ok(Removal {
                id: r.get(0)?,
                place: match r.get::<_, Option<String>>(1)? {
                    Some(uidl) => Place::Pop3 { uidl },
                    None => Place::Imap {
                        mailbox_id: r.get(2)?,
                        mailbox: r.get(3)?,
                        uid_validity: r.get(4)?,
                        uid: r.get(5)?,
                    },
                },
            })
        })
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)
    }

    /// O servidor confirmou que a mensagem não está mais lá.
    pub fn retention_done(&mut self, account: &str, rows: &[&Removal]) -> Result<(), CoreError> {
        let at = now();
        let tx = self.conn.transaction().map_err(db_err)?;
        for r in rows {
            tx.execute(
                "UPDATE retention_removals SET state = 'done', reason = NULL, updated_at = ?2 WHERE id = ?1",
                params![r.id, at],
            )
            .map_err(db_err)?;
            let (mb, validity, uid, uidl) = parts(&r.place);
            if uidl.is_some() {
                tx.execute(
                    "UPDATE pop3_messages SET remote_state = 'gone', retired_at = ?3
                      WHERE account_id = ?1 AND uidl = ?2",
                    params![account, uidl, at],
                )
            } else {
                tx.execute(
                    "UPDATE message_locations SET remote_state = 'gone', retired_at = ?4
                      WHERE mailbox_id = ?1 AND uid_validity = ?2 AND uid = ?3",
                    params![mb, validity, uid, at],
                )
            }
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)
    }

    /// Autorizada, mas ficou no servidor.
    pub fn retention_close(
        &self,
        rows: &[&Removal],
        uncertain: bool,
        reason: &str,
    ) -> Result<(), CoreError> {
        let state = if uncertain { "uncertain" } else { "kept" };
        for r in rows {
            self.conn
                .execute(
                    "UPDATE retention_removals SET state = ?2, reason = ?3, updated_at = ?4 WHERE id = ?1",
                    params![r.id, state, reason, now()],
                )
                .map_err(db_err)?;
        }
        Ok(())
    }

    /// Recusada antes de chegar ao servidor: não é reavaliada por uma semana.
    pub fn retention_skip(
        &mut self,
        account: &str,
        items: &[&Candidate],
        reason: &str,
    ) -> Result<(), CoreError> {
        let rows = self.retention_open(account, items)?;
        self.retention_close(&rows.iter().collect::<Vec<_>>(), false, reason)
    }
}

type Parts<'a> = (Option<i64>, Option<u32>, Option<u32>, Option<&'a str>);

fn parts(p: &Place) -> Parts<'_> {
    match p {
        Place::Imap {
            mailbox_id,
            uid_validity,
            uid,
            ..
        } => (Some(*mailbox_id), Some(*uid_validity), Some(*uid), None),
        Place::Pop3 { uidl } => (None, None, None, Some(uidl)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::{PackRow, TargetKind};
    use crate::eml::no_faults;

    const ACC: &str = "6f1c1f0e-4444-4444-8444-444444444444";
    const DAY: i64 = 86_400;

    fn settings() -> String {
        let server = |p: u16| {
            format!(
                r#"{{"host":"h","port":{p},"security":"tls","username":"u","trust":{{"kind":"platform"}}}}"#
            )
        };
        format!(
            r#"{{"display_name":"","email":"a@example.org","incoming_protocol":"imap","incoming":{},"smtp":{},"sent_copy":"none","signature":"","signature_html":""}}"#,
            server(993),
            server(465)
        )
    }

    /// Uma mensagem lida na Caixa de entrada, guardada há 40 dias.
    fn setup() -> (Store, std::path::PathBuf, i64) {
        let mut s = Store::open_in_memory().unwrap();
        let dir = std::env::temp_dir().join(format!("mf-ret-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        s.conn
            .execute(
                "INSERT INTO mail_accounts(id, settings_json, created_at) VALUES (?1, ?2, 0)",
                [ACC, &settings()],
            )
            .unwrap();
        let eml = s
            .eml_persist(&dir, ACC, &mut &b"Subject: a\r\n\r\na\r\n"[..], &no_faults)
            .unwrap()
            .id;
        let at = now();
        s.conn
            .execute_batch(&format!(
                "INSERT INTO mailboxes(id, account_id, name, role, selectable, uid_validity) VALUES
                   (1, '{ACC}', 'INBOX', 'inbox', 1, 7), (2, '{ACC}', 'Lixeira', 'trash', 1, 7);
                 INSERT INTO message_locations(mailbox_id, uid_validity, uid, eml_id, flags, first_seen_at)
                 VALUES (1, 7, 10, '{eml}', 1, {}), (2, 7, 11, '{eml}', 1, 1);",
                at - 40 * DAY
            ))
            .unwrap();
        (s, dir, at)
    }

    fn backup(s: &mut Store) {
        let sha: String = s
            .conn
            .query_row("SELECT sha256 FROM eml_objects", [], |r| r.get(0))
            .unwrap();
        s.backup_target_set("t", TargetKind::Local, "x").unwrap();
        let p = PackRow {
            name: "p".into(),
            size: 1,
            raw_size: 1,
        };
        s.backup_pack_add("t", &p, &[sha]).unwrap();
        s.backup_snapshot_add("t", "s", 1, 1).unwrap();
    }

    #[test]
    fn nothing_is_a_candidate_until_every_condition_holds() {
        let (mut s, dir, at) = setup();
        let later = at + 2 * DAY;
        let n = |s: &Store, t| s.retention_candidates(ACC, t, 50).unwrap().len();
        let block = |s: &Store| s.retention_block(ACC).unwrap();
        assert_eq!(n(&s, later), 0, "desligada por padrão");
        s.retention_set(ACC, Some(30)).unwrap();
        assert_eq!(s.retention_reach(ACC, 30, at).unwrap(), 1, "Lixeira fora");
        assert_eq!(block(&s), Some("backup_missing"));
        assert_eq!(n(&s, later), 0);
        backup(&mut s);
        assert_eq!(block(&s), Some("backup_key"));
        s.backup_key_confirmed("t").unwrap();
        assert_eq!(block(&s), Some("backup_never"));
        assert_eq!(n(&s, later), 0);
        s.backup_finish("t", None, 0).unwrap();
        assert_eq!(block(&s), None);
        assert_eq!(n(&s, at), 0, "um dia para desistir");
        assert_eq!(n(&s, later), 1);

        // Cada condição, sozinha, segura a mensagem.
        let hold = |sql: &str, undo: &str| {
            s.conn.execute_batch(sql).unwrap();
            assert_eq!(n(&s, later), 0, "{sql}");
            s.conn.execute_batch(undo).unwrap();
            assert_eq!(n(&s, later), 1, "{undo}");
        };
        for flags in [0, 1 | 4, 1 | 8, 1 | 16] {
            hold(
                &format!("UPDATE message_locations SET flags = {flags} WHERE uid = 10"),
                "UPDATE message_locations SET flags = 3 WHERE uid = 10",
            );
        }
        hold(
            "UPDATE eml_objects SET availability = 'missing'",
            "UPDATE eml_objects SET availability = 'complete'",
        );
        hold(
            "UPDATE mailboxes SET uid_validity = 8 WHERE id = 1",
            "UPDATE mailboxes SET uid_validity = 7 WHERE id = 1",
        );
        hold(
            "UPDATE backup_packs SET created_at = created_at + 999999999",
            "UPDATE backup_packs SET created_at = 1",
        );
        hold(
            "UPDATE backup_targets SET last_error = 'offline'",
            "UPDATE backup_targets SET last_error = NULL",
        );
        hold(
            "UPDATE mail_accounts SET pop3_uidl_reliable = 0",
            "UPDATE mail_accounts SET pop3_uidl_reliable = 1",
        );
        hold(
            "UPDATE message_locations SET gm_msgid = 5",
            "UPDATE message_locations SET gm_msgid = NULL",
        );
        hold(
            "INSERT INTO server_actions(batch, account_id, mailbox_id, uid_validity, uid, eml_id, op, not_before, created_at, updated_at)
             SELECT 1, b.account_id, 1, 7, 10, l.eml_id, 'seen', 0, 0, 0
               FROM message_locations l JOIN mailboxes b ON b.id = l.mailbox_id WHERE uid = 10",
            "DELETE FROM server_actions",
        );
        // Outro destino de backup não vale pelo anterior.
        s.backup_target_set("novo", TargetKind::Local, "y").unwrap();
        assert_eq!(n(&s, later), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn removed_message_stays_in_its_folder_and_shorter_term_waits_again() {
        let (mut s, dir, at) = setup();
        backup(&mut s);
        s.backup_key_confirmed("t").unwrap();
        s.backup_finish("t", None, 0).unwrap();
        s.retention_set(ACC, Some(30)).unwrap();
        s.conn
            .execute("UPDATE mail_accounts SET retention_since = 5", [])
            .unwrap();
        s.retention_set(ACC, Some(90)).unwrap();
        assert_eq!(s.retention(ACC).unwrap().since, Some(5));
        s.retention_set(ACC, Some(0)).unwrap();
        assert!(s.retention(ACC).unwrap().since >= Some(at));

        let c = s.retention_candidates(ACC, at + 2 * DAY, 50).unwrap();
        let rows = s.retention_open(ACC, &[&c[0]]).unwrap();
        assert_eq!(s.retention_pending(ACC).unwrap(), rows);
        let n = |s: &Store| s.retention_candidates(ACC, at + 2 * DAY, 50).unwrap().len();
        assert_eq!(n(&s), 0, "em andamento não entra de novo");
        s.retention_close(&[&rows[0]], false, RETRY).unwrap();
        assert_eq!(n(&s), 1);
        s.retention_skip(ACC, &[&c[0]], "changed").unwrap();
        assert_eq!(n(&s), 0, "recusada espera uma semana");
        s.retention_done(ACC, &[&rows[0]]).unwrap();
        assert_eq!(s.retention(ACC).unwrap().removed, 1);
        let (state, retired): (String, Option<i64>) = s
            .conn
            .query_row(
                "SELECT remote_state, retired_at FROM message_locations WHERE uid = 10",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(state, "gone");
        assert!(retired.is_some());
        let _ = std::fs::remove_dir_all(dir);
    }
}
