-- Sincronização entre dispositivos (ADR 0026, docs/SYNC_PROTOCOL.md).

-- Identidade da pasta igual em todos os dispositivos.
ALTER TABLE folders ADD COLUMN sync_id TEXT;
CREATE UNIQUE INDEX folders_sync ON folders(sync_id) WHERE sync_id IS NOT NULL;

-- Uma linha no máximo.
CREATE TABLE sync_state (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    sync_id     TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('local', 'google_drive')),
    path        TEXT NOT NULL,              -- pasta ou conta do Google
    device_id   TEXT NOT NULL,
    seq         INTEGER NOT NULL DEFAULT 0, -- último evento deste dispositivo
    clock       INTEGER NOT NULL DEFAULT 0, -- relógio lógico
    -- Leva também as mensagens de contas POP3 e importadas.
    content     INTEGER NOT NULL DEFAULT 1,
    -- 0 até a primeira leitura completa: antes disso nada daqui é publicado.
    joined      INTEGER NOT NULL DEFAULT 0,
    -- Banco restaurado de um backup: precisa de identidade nova.
    renew       INTEGER NOT NULL DEFAULT 0,
    conflicts   INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL,
    last_ok_at  INTEGER,
    last_attempt_at INTEGER,
    last_error  TEXT                        -- código estável
);

-- Valor vigente de cada item, com a versão que venceu.
CREATE TABLE sync_registers (
    type     TEXT NOT NULL,
    entity   TEXT NOT NULL,
    clock    INTEGER NOT NULL,
    device   TEXT NOT NULL,
    seq      INTEGER NOT NULL,
    event_id TEXT NOT NULL,
    at       INTEGER NOT NULL,
    payload  TEXT NOT NULL,
    -- 0 = recebido, mas ainda sem efeito aqui (falta a conversa, a pasta…).
    applied  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (type, entity)
) WITHOUT ROWID;
CREATE INDEX sync_registers_waiting ON sync_registers(type) WHERE applied = 0;

-- Eventos deste dispositivo que ainda não foram publicados.
CREATE TABLE sync_outbox (
    seq   INTEGER PRIMARY KEY,
    event TEXT NOT NULL
);

-- Até onde cada outro dispositivo já foi lido.
CREATE TABLE sync_cursors (
    device    TEXT PRIMARY KEY,
    seq       INTEGER NOT NULL,
    last_seen INTEGER NOT NULL
) WITHOUT ROWID;
