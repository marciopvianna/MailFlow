-- Estrela na fila de ações (ADR 0019) e contraproposta em convite (ADR 0014).
CREATE TABLE server_actions_new (
    id                INTEGER PRIMARY KEY,
    batch             INTEGER NOT NULL,
    account_id        TEXT NOT NULL REFERENCES mail_accounts(id),
    mailbox_id        INTEGER NOT NULL REFERENCES mailboxes(id),
    uid_validity      INTEGER NOT NULL,
    uid               INTEGER NOT NULL,
    eml_id            TEXT NOT NULL REFERENCES eml_objects(id) ON UPDATE CASCADE,
    op                TEXT NOT NULL CHECK (op IN ('seen', 'unseen', 'star', 'unstar', 'move')),
    target_mailbox_id INTEGER REFERENCES mailboxes(id),
    state             TEXT NOT NULL DEFAULT 'pending'
                      CHECK (state IN ('pending', 'running', 'done', 'failed', 'cancelled')),
    attempts          INTEGER NOT NULL DEFAULT 0,
    not_before        INTEGER NOT NULL,
    last_error        TEXT,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL,
    CHECK ((op = 'move') = (target_mailbox_id IS NOT NULL))
);
INSERT INTO server_actions_new SELECT * FROM server_actions;
DROP TABLE server_actions;
ALTER TABLE server_actions_new RENAME TO server_actions;
CREATE INDEX server_actions_due ON server_actions(account_id, state, not_before);
CREATE INDEX server_actions_eml ON server_actions(eml_id);

-- As poucas mensagens com estrela, sem percorrer todas.
CREATE INDEX message_locations_starred ON message_locations(eml_id) WHERE (flags & 4) = 4;

CREATE TABLE calendar_parts_new (
    eml_id       TEXT PRIMARY KEY REFERENCES eml_objects(id) ON UPDATE CASCADE,
    account_id   TEXT NOT NULL,
    method       TEXT NOT NULL CHECK (method IN ('request', 'cancel', 'reply', 'publish', 'counter')),
    uid          TEXT NOT NULL,
    event_json   TEXT NOT NULL,
    -- Quem respondeu ('reply') ou propôs outro horário ('counter').
    reply_name   TEXT,
    reply_status TEXT CHECK (reply_status IN ('accepted', 'tentative', 'declined')),
    -- Horário proposto, só em 'counter'.
    counter_start   INTEGER,
    counter_all_day INTEGER NOT NULL DEFAULT 0
);
INSERT INTO calendar_parts_new(eml_id, account_id, method, uid, event_json, reply_name, reply_status)
    SELECT eml_id, account_id, method, uid, event_json, reply_name, reply_status FROM calendar_parts;
DROP TABLE calendar_parts;
ALTER TABLE calendar_parts_new RENAME TO calendar_parts;
CREATE INDEX calendar_parts_account ON calendar_parts(account_id);

-- POP3 não guarda lida no servidor: a marca é deste programa.
ALTER TABLE pop3_messages ADD COLUMN seen INTEGER NOT NULL DEFAULT 0;
CREATE INDEX pop3_messages_eml ON pop3_messages(eml_id);
