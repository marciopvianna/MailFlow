-- Rascunhos do compositor e contatos (ADR 0015 e 0016).

-- Rascunho local: nunca vai ao servidor. Anexos são só o caminho do arquivo
-- escolhido pelo usuário; os bytes continuam no arquivo dele.
CREATE TABLE drafts (
    id               TEXT PRIMARY KEY,         -- UUID
    account_id       TEXT NOT NULL,            -- mail_accounts.id
    -- Mensagem respondida ou encaminhada; nulo em mensagem nova.
    eml_id           TEXT REFERENCES eml_objects(id) ON UPDATE CASCADE ON DELETE SET NULL,
    mode             TEXT NOT NULL CHECK (mode IN ('new', 'reply', 'reply_all', 'forward')),
    to_text          TEXT NOT NULL DEFAULT '',
    cc_text          TEXT NOT NULL DEFAULT '',
    bcc_text         TEXT NOT NULL DEFAULT '',
    subject          TEXT NOT NULL DEFAULT '',
    body             TEXT NOT NULL DEFAULT '',
    include_original INTEGER NOT NULL DEFAULT 1,
    attachments_json TEXT NOT NULL DEFAULT '[]',
    updated_at       INTEGER NOT NULL
);
CREATE INDEX drafts_updated ON drafts(updated_at DESC);
CREATE INDEX drafts_eml ON drafts(eml_id);

-- Projeção das mensagens visíveis: quem escreveu para o usuário ou recebeu
-- dele. Refeita depois de cada agrupamento; nada aqui é digitado.
CREATE TABLE contacts (
    address    TEXT PRIMARY KEY,               -- minúsculas
    name       TEXT NOT NULL,                  -- vazio se só há o endereço
    sort_key   TEXT NOT NULL,                  -- nome (ou endereço) sem acento
    search_key TEXT NOT NULL,
    sent_to    INTEGER NOT NULL,
    received   INTEGER NOT NULL,
    last_at    INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX contacts_sort ON contacts(sort_key, address);
