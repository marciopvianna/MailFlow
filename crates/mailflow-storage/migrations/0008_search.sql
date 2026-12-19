-- Fase 3 (3.8): busca por destinatário, endereço e nome de anexo.
-- O índice é derivado dos .eml: pode ser descartado e refeito sem perda.
DROP TABLE messages_fts;
CREATE VIRTUAL TABLE messages_fts USING fts5(
    title, sender, recipients, files, body,
    content = '',
    contentless_delete = 1,
    tokenize = 'unicode61 remove_diacritics 2'
);
-- Dados sintéticos guardam o texto inteiro no banco: reindexa aqui mesmo.
INSERT INTO messages_fts(rowid, title, sender, recipients, files, body)
SELECT m.id, c.title, m.sender, '', coalesce(m.attachment_name, ''), m.body_text
  FROM messages m JOIN conversations c ON c.id = m.conversation_id
 WHERE m.eml_id IS NULL;
-- Mensagens reais voltam para a fila de indexação (lida dos .eml).
UPDATE messages SET indexed = 0 WHERE eml_id IS NOT NULL;
