-- MailFlow schema v1 (Fase 0). Ver docs/DATABASE.md.

CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE accounts (
    id      INTEGER PRIMARY KEY,
    name    TEXT NOT NULL,
    address TEXT NOT NULL,
    color   TEXT NOT NULL
);

CREATE TABLE folders (
    id        INTEGER PRIMARY KEY,
    parent_id INTEGER REFERENCES folders(id) ON DELETE CASCADE,
    name      TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
    kind      TEXT NOT NULL CHECK (kind IN ('local', 'imap')),
    position  INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX folders_parent ON folders(parent_id, position);

CREATE TABLE conversations (
    id             INTEGER PRIMARY KEY,
    account_id     INTEGER NOT NULL REFERENCES accounts(id),
    title          TEXT NOT NULL,
    participants   TEXT NOT NULL,
    last_at        INTEGER NOT NULL,
    last_preview   TEXT NOT NULL,
    unread         INTEGER NOT NULL DEFAULT 0,
    pinned         INTEGER NOT NULL DEFAULT 0,
    follow_up      INTEGER NOT NULL DEFAULT 0,
    has_attachment INTEGER NOT NULL DEFAULT 0,
    folder_id      INTEGER REFERENCES folders(id) ON DELETE SET NULL,
    msg_count      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX conv_recent  ON conversations(last_at DESC, id DESC);
CREATE INDEX conv_folder  ON conversations(folder_id, last_at DESC, id DESC);
CREATE INDEX conv_account ON conversations(account_id, last_at DESC, id DESC);
CREATE INDEX conv_unread  ON conversations(last_at DESC, id DESC) WHERE unread > 0;

CREATE TABLE messages (
    id              INTEGER PRIMARY KEY,
    conversation_id INTEGER NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    account_id      INTEGER NOT NULL REFERENCES accounts(id),
    sender          TEXT NOT NULL,
    is_sent         INTEGER NOT NULL,
    sent_at         INTEGER NOT NULL,
    body_text       TEXT NOT NULL,
    attachment_name TEXT,
    attachment_size INTEGER
);
CREATE INDEX msg_conv ON messages(conversation_id, sent_at DESC, id DESC);

CREATE TABLE invites (
    id              INTEGER PRIMARY KEY,
    conversation_id INTEGER NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    message_id      INTEGER NOT NULL UNIQUE REFERENCES messages(id) ON DELETE CASCADE,
    title           TEXT NOT NULL,
    starts_at       INTEGER NOT NULL,
    ends_at         INTEGER NOT NULL,
    location        TEXT NOT NULL,
    organizer       TEXT NOT NULL,
    attendees_json  TEXT NOT NULL,
    my_response     TEXT CHECK (my_response IN ('accepted', 'tentative', 'declined'))
);
CREATE INDEX invites_start ON invites(starts_at);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- Índice de busca sem cópia do conteúdo (contentless); rowid = messages.id.
CREATE VIRTUAL TABLE messages_fts USING fts5(
    title, sender, body,
    content = '',
    contentless_delete = 1,
    tokenize = 'unicode61 remove_diacritics 2'
);
