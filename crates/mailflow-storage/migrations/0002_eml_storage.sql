-- MailFlow schema v2 (Fase 1): armazenamento durável de .eml. Ver docs/STORAGE.md.
-- Os arquivos são a fonte original e imutáveis; estas tabelas só os indexam.

CREATE TABLE eml_objects (
    id           TEXT PRIMARY KEY,            -- UUID; também é o nome do arquivo
    account_key  TEXT NOT NULL,               -- UUID da conta (nome da pasta)
    rel_path     TEXT NOT NULL UNIQUE,        -- relativo à raiz do perfil, com '/'
    sha256       TEXT NOT NULL CHECK (length(sha256) = 64),
    size         INTEGER NOT NULL CHECK (size >= 0),
    availability TEXT NOT NULL CHECK (availability IN ('complete', 'missing')),
    stored_at    INTEGER NOT NULL,
    UNIQUE (account_key, sha256)              -- deduplicação por conta e conteúdo
);

-- Escritas em andamento. Uma linha existe do início da escrita até o registro
-- final em eml_objects (mesma transação que a remove). Ver recuperação em eml.rs.
CREATE TABLE storage_journal (
    id          TEXT PRIMARY KEY,
    account_key TEXT NOT NULL,
    tmp_path    TEXT NOT NULL,
    final_path  TEXT NOT NULL,
    state       TEXT NOT NULL CHECK (state IN ('writing', 'synced')),
    sha256      TEXT,
    size        INTEGER,
    created_at  INTEGER NOT NULL
);
