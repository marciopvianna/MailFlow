-- Fase 4 (4.6, ADR 0022): política de retenção por conta. Desligada por padrão.

-- NULL = manter tudo no servidor. Senão, dias desde que a mensagem foi
-- guardada aqui (0 = assim que o backup estiver provado).
ALTER TABLE mail_accounts ADD COLUMN retention_days INTEGER
    CHECK (retention_days IS NULL OR retention_days BETWEEN 0 AND 3650);
-- Quando o usuário confirmou. Nada sai antes de um dia inteiro.
ALTER TABLE mail_accounts ADD COLUMN retention_since INTEGER;
ALTER TABLE mail_accounts ADD COLUMN retention_checked_at INTEGER;
-- Por que a última rodada não removeu (código estável).
ALTER TABLE mail_accounts ADD COLUMN retention_error TEXT;

-- Saiu do servidor pela política, e não por ação do usuário: continua na
-- pasta em que estava para filtros e busca.
ALTER TABLE message_locations ADD COLUMN retired_at INTEGER;
ALTER TABLE pop3_messages ADD COLUMN retired_at INTEGER;

-- Autorização gravada antes de cada remoção, e o resultado. Sem conteúdo.
CREATE TABLE retention_removals (
    id               INTEGER PRIMARY KEY,
    account_id       TEXT NOT NULL REFERENCES mail_accounts(id),
    eml_id           TEXT NOT NULL REFERENCES eml_objects(id) ON UPDATE CASCADE,
    mailbox_id       INTEGER REFERENCES mailboxes(id),
    uid_validity     INTEGER,
    uid              INTEGER,
    uidl             TEXT,
    backup_target_id TEXT NOT NULL,
    -- running: pode ter saído; é conferido no servidor antes de qualquer outra coisa.
    state            TEXT NOT NULL DEFAULT 'running'
                     CHECK (state IN ('running', 'done', 'kept', 'uncertain')),
    reason           TEXT,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL,
    CHECK ((uidl IS NULL) = (uid IS NOT NULL AND mailbox_id IS NOT NULL AND uid_validity IS NOT NULL))
);
CREATE INDEX retention_removals_state ON retention_removals(account_id, state);
CREATE INDEX retention_removals_eml ON retention_removals(eml_id);
