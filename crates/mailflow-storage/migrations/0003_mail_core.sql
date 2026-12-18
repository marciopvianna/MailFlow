-- MailFlow schema v3 (Fase 2): contas reais, pastas remotas, localização
-- IMAP/POP3 das mensagens e fila de envio. Ver docs/DATABASE.md.
-- As tabelas da Fase 0 (accounts, conversations, messages...) continuam
-- servindo o conjunto sintético até a Fase 3.

-- Conta real. id = UUID = pasta em accounts/<id>/ e account_key de eml_objects.
-- Nunca guarda senha: ela fica no cofre do SO.
CREATE TABLE mail_accounts (
    id            TEXT PRIMARY KEY,
    settings_json TEXT NOT NULL,              -- AccountSettings normalizado
    enabled       INTEGER NOT NULL DEFAULT 1,
    created_at    INTEGER NOT NULL,
    -- Remover a conta só a desconecta: .eml e índice ficam (prioridade 1).
    removed_at    INTEGER,
    last_sync_at  INTEGER,
    last_error    TEXT,                       -- código estável, nunca texto do servidor
    -- POP3: 0 se o servidor já entregou UIDL repetido ou fora do padrão.
    -- Conta assim nunca terá remoção remota automática.
    pop3_uidl_reliable INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE mailboxes (
    id            INTEGER PRIMARY KEY,
    account_id    TEXT NOT NULL REFERENCES mail_accounts(id),
    name          TEXT NOT NULL,              -- nome bruto do servidor
    delimiter     TEXT,
    role          TEXT,                       -- inbox, sent, drafts, archive, junk, trash, all, flagged
    selectable    INTEGER NOT NULL,
    sync_enabled  INTEGER NOT NULL DEFAULT 1,
    uid_validity  INTEGER,                    -- última vista
    uid_next      INTEGER,
    -- 0 quando a pasta sumiu do servidor (nada local é apagado).
    present       INTEGER NOT NULL DEFAULT 1,
    last_sync_at  INTEGER,
    UNIQUE (account_id, name)
);

-- Identidade IMAP = (conta, pasta, UIDVALIDITY, UID). Uma mudança de
-- UIDVALIDITY cria novas linhas; as antigas ficam como histórico.
CREATE TABLE message_locations (
    mailbox_id    INTEGER NOT NULL REFERENCES mailboxes(id),
    uid_validity  INTEGER NOT NULL,
    uid           INTEGER NOT NULL,
    eml_id        TEXT NOT NULL REFERENCES eml_objects(id) ON UPDATE CASCADE,
    flags         INTEGER NOT NULL DEFAULT 0,  -- máscara: 1 lida, 2 respondida, 4 estrela, 8 apagada, 16 rascunho
    internal_date INTEGER,
    first_seen_at INTEGER NOT NULL,
    -- 'gone' = não aparece mais no servidor. Só registro; nada local é removido.
    remote_state  TEXT NOT NULL DEFAULT 'present' CHECK (remote_state IN ('present', 'gone')),
    PRIMARY KEY (mailbox_id, uid_validity, uid)
) WITHOUT ROWID;
CREATE INDEX message_locations_eml ON message_locations(eml_id);

CREATE TABLE pop3_messages (
    account_id    TEXT NOT NULL REFERENCES mail_accounts(id),
    uidl          TEXT NOT NULL,
    eml_id        TEXT NOT NULL REFERENCES eml_objects(id) ON UPDATE CASCADE,
    first_seen_at INTEGER NOT NULL,
    remote_state  TEXT NOT NULL DEFAULT 'present' CHECK (remote_state IN ('present', 'gone')),
    PRIMARY KEY (account_id, uidl)
) WITHOUT ROWID;

-- Resumo derivado dos cabeçalhos; pode ser refeito a partir do .eml.
CREATE TABLE mail_messages (
    eml_id          TEXT PRIMARY KEY REFERENCES eml_objects(id) ON UPDATE CASCADE,
    account_id      TEXT NOT NULL,
    message_id      TEXT,
    in_reply_to     TEXT,
    subject         TEXT,
    from_addr       TEXT,
    from_name       TEXT,
    sent_date       INTEGER,
    has_attachments INTEGER NOT NULL DEFAULT 0,
    summarized_at   INTEGER NOT NULL
);
CREATE INDEX mail_messages_msgid ON mail_messages(account_id, message_id);
CREATE INDEX mail_messages_date ON mail_messages(account_id, sent_date DESC);

-- Fila de envio. 'sending' encontrado no início vira 'uncertain': não dá
-- para saber se o servidor recebeu o DATA. Nada sai de 'uncertain' sem o usuário.
CREATE TABLE outgoing_queue (
    id              TEXT PRIMARY KEY,
    account_id      TEXT NOT NULL REFERENCES mail_accounts(id),
    eml_id          TEXT NOT NULL REFERENCES eml_objects(id) ON UPDATE CASCADE,
    envelope_json   TEXT NOT NULL,
    state           TEXT NOT NULL CHECK (state IN
                        ('queued', 'sending', 'accepted', 'failed', 'uncertain', 'cancelled')),
    attempts        INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER,
    last_error      TEXT,
    last_code       INTEGER,
    sent_copy       TEXT CHECK (sent_copy IN ('pending', 'done', 'skipped', 'failed')),
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);
CREATE INDEX outgoing_due ON outgoing_queue(state, next_attempt_at);
