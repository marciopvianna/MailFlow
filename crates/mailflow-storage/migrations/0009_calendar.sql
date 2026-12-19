-- Fase 3 (3.9): convites reais (ADR 0014).

-- O que cada .eml traz de calendário (reprocessável, como mail_messages).
-- event_json é mailflow_mail::ical::Event.
CREATE TABLE calendar_parts (
    eml_id       TEXT PRIMARY KEY REFERENCES eml_objects(id) ON UPDATE CASCADE,
    account_id   TEXT NOT NULL,
    method       TEXT NOT NULL CHECK (method IN ('request', 'cancel', 'reply', 'publish')),
    uid          TEXT NOT NULL,
    event_json   TEXT NOT NULL,
    -- Só em 'reply': quem respondeu e o quê, para a linha compacta na conversa.
    reply_name   TEXT,
    reply_status TEXT CHECK (reply_status IN ('accepted', 'tentative', 'declined'))
);
CREATE INDEX calendar_parts_account ON calendar_parts(account_id);

-- invites passa a ser projeção dos convites reais, uma linha por mensagem.
-- is_current = 0: há versão mais nova do mesmo evento (fica fora da agenda).
ALTER TABLE invites ADD COLUMN is_current INTEGER NOT NULL DEFAULT 1;
ALTER TABLE invites ADD COLUMN cancelled INTEGER NOT NULL DEFAULT 0;
ALTER TABLE invites ADD COLUMN all_day INTEGER NOT NULL DEFAULT 0;
ALTER TABLE invites ADD COLUMN recurrence TEXT;
ALTER TABLE invites ADD COLUMN zone_assumed INTEGER NOT NULL DEFAULT 0;
-- Endereço para onde a resposta vai; nulo = não pede resposta (ou sintético).
ALTER TABLE invites ADD COLUMN reply_to TEXT;
