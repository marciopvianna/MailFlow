-- Fase 3: conversas reais (ADR 0011). As tabelas que a interface já lê
-- (accounts, conversations, messages, messages_fts) passam a ser uma projeção
-- das mensagens guardadas. Linhas sem vínculo (mail_account_id, thread_key,
-- eml_id nulos) são dados sintéticos.

-- Conta da interface ligada à conta de e-mail real.
ALTER TABLE accounts ADD COLUMN mail_account_id TEXT;
CREATE UNIQUE INDEX accounts_mail ON accounts(mail_account_id) WHERE mail_account_id IS NOT NULL;

-- Chave estável da conversa (mailflow-threading). Preserva fixar, pasta e
-- acompanhamento entre recálculos.
ALTER TABLE conversations ADD COLUMN thread_key TEXT;
CREATE UNIQUE INDEX conv_thread ON conversations(account_id, thread_key) WHERE thread_key IS NOT NULL;

-- Mensagem da interface ligada ao .eml. body_text guarda só a prévia; o texto
-- completo é lido do .eml sob demanda. indexed = 0: ainda fora da busca.
ALTER TABLE messages ADD COLUMN eml_id TEXT REFERENCES eml_objects(id) ON UPDATE CASCADE;
ALTER TABLE messages ADD COLUMN indexed INTEGER NOT NULL DEFAULT 1;
CREATE UNIQUE INDEX messages_eml ON messages(eml_id) WHERE eml_id IS NOT NULL;
CREATE INDEX messages_unindexed ON messages(id) WHERE indexed = 0;

-- Campos extraídos do .eml para agrupar e listar (reprocessáveis).
-- extract_v = versão da extração; 0 = só o resumo da sincronização.
ALTER TABLE mail_messages ADD COLUMN refs TEXT NOT NULL DEFAULT '';
ALTER TABLE mail_messages ADD COLUMN recipients_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE mail_messages ADD COLUMN snippet TEXT NOT NULL DEFAULT '';
ALTER TABLE mail_messages ADD COLUMN attachment_name TEXT;
ALTER TABLE mail_messages ADD COLUMN attachment_size INTEGER;
ALTER TABLE mail_messages ADD COLUMN extract_v INTEGER NOT NULL DEFAULT 0;
CREATE INDEX mail_messages_extract ON mail_messages(account_id, extract_v);
