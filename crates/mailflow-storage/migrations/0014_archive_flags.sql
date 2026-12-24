-- Fase 4 (4.5 e 4.10, ADR 0019).

-- Arquivada pelo MailFlow até esta data de atividade: mensagem mais nova traz
-- a conversa de volta. NULL = nunca arquivada aqui.
ALTER TABLE conversations ADD COLUMN archived_through INTEGER;

-- Última versão das marcas (HIGHESTMODSEQ, RFC 7162) já trazida desta pasta.
ALTER TABLE mailboxes ADD COLUMN modseq INTEGER;
