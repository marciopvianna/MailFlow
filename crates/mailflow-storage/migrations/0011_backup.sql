-- Fase 4: backup local (ADR 0017). Só controle; as cópias ficam no destino.
-- Nenhuma chave aqui: ela fica no cofre do SO e com o usuário.

CREATE TABLE backup_targets (
    id               TEXT PRIMARY KEY,          -- UUID; nome da pasta no destino
    kind             TEXT NOT NULL CHECK (kind IN ('local', 'google_drive')),
    path             TEXT NOT NULL,             -- pasta escolhida pelo usuário
    frequency        TEXT NOT NULL DEFAULT 'daily' CHECK (frequency IN ('off', 'daily', 'weekly')),
    created_at       INTEGER NOT NULL,
    -- O usuário provou que tem a chave de recuperação.
    key_confirmed_at INTEGER,
    last_ok_at       INTEGER,
    last_attempt_at  INTEGER,
    last_error       TEXT,                      -- código estável
    last_problems    INTEGER NOT NULL DEFAULT 0, -- mensagens que não puderam ser copiadas
    last_verified_at INTEGER,
    -- Parar de usar não apaga as cópias.
    removed_at       INTEGER
);

-- Pacotes publicados e verificados no destino.
CREATE TABLE backup_packs (
    target_id  TEXT NOT NULL REFERENCES backup_targets(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,                   -- SHA-256 do arquivo criptografado
    size       INTEGER NOT NULL,
    raw_size   INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (target_id, name)
) WITHOUT ROWID;

CREATE TABLE backup_objects (
    target_id TEXT NOT NULL,
    sha256    TEXT NOT NULL,                    -- conteúdo do .eml
    pack      TEXT NOT NULL,
    PRIMARY KEY (target_id, sha256),
    FOREIGN KEY (target_id, pack) REFERENCES backup_packs(target_id, name) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE INDEX backup_objects_pack ON backup_objects(target_id, pack);

CREATE TABLE backup_snapshots (
    target_id  TEXT NOT NULL REFERENCES backup_targets(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    objects    INTEGER NOT NULL,
    PRIMARY KEY (target_id, name)
) WITHOUT ROWID;
