-- Fase 4 (4.5): ações do usuário no servidor (ADR 0019). Cada linha age sobre
-- um alvo exato (pasta, UIDVALIDITY, UID) e pode ser repetida sem efeito extra.
CREATE TABLE server_actions (
    id                INTEGER PRIMARY KEY,
    batch             INTEGER NOT NULL,       -- um clique do usuário
    account_id        TEXT NOT NULL REFERENCES mail_accounts(id),
    mailbox_id        INTEGER NOT NULL REFERENCES mailboxes(id),
    uid_validity      INTEGER NOT NULL,
    uid               INTEGER NOT NULL,
    eml_id            TEXT NOT NULL REFERENCES eml_objects(id) ON UPDATE CASCADE,
    op                TEXT NOT NULL CHECK (op IN ('seen', 'unseen', 'move')),
    target_mailbox_id INTEGER REFERENCES mailboxes(id),
    state             TEXT NOT NULL DEFAULT 'pending'
                      CHECK (state IN ('pending', 'running', 'done', 'failed', 'cancelled')),
    attempts          INTEGER NOT NULL DEFAULT 0,
    -- Antes disso não vai ao servidor (tempo de desfazer ou de nova tentativa).
    not_before        INTEGER NOT NULL,
    last_error        TEXT,                   -- código estável, nunca texto do servidor
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL,
    CHECK ((op = 'move') = (target_mailbox_id IS NOT NULL))
);
CREATE INDEX server_actions_due ON server_actions(account_id, state, not_before);
CREATE INDEX server_actions_eml ON server_actions(eml_id);
