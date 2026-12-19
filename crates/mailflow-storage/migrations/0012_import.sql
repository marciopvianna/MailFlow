-- Fase 4: mensagens importadas de arquivos (EML, MBOX, Thunderbird). ADR 0018.

-- Conta sem servidor, só para guardar o que foi importado sem uma conta
-- conectada. Não sincroniza, não envia e não aparece em Configurações → Contas.
ALTER TABLE mail_accounts ADD COLUMN local INTEGER NOT NULL DEFAULT 0;

-- Uma linha por mensagem que veio de arquivo. Contam como lidas.
CREATE TABLE imported_messages (
    eml_id      TEXT PRIMARY KEY REFERENCES eml_objects(id) ON UPDATE CASCADE,
    source      TEXT NOT NULL,               -- pasta de origem, como mostrada
    in_sent     INTEGER NOT NULL DEFAULT 0,  -- veio de uma pasta de enviados
    -- Pasta do MailFlow pedida na importação; NULL depois de aplicada.
    folder_id   INTEGER REFERENCES folders(id) ON DELETE SET NULL,
    imported_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX imported_folder ON imported_messages(folder_id) WHERE folder_id IS NOT NULL;
