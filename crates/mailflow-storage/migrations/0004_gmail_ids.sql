-- Fase 3: identificador estável do Gmail (X-GM-MSGID) por localização.
-- A mesma mensagem tem o mesmo X-GM-MSGID em todos os marcadores e em
-- "Todos os e-mails"; com ele, a pasta \All é sincronizada sem baixar de novo
-- o que já está guardado (ADR 0010, adendo). NULL em servidores que não são Gmail.
-- Guardado como INTEGER com sinal (u64 reinterpretado bit a bit).
ALTER TABLE message_locations ADD COLUMN gm_msgid INTEGER;
CREATE INDEX message_locations_gm ON message_locations(gm_msgid) WHERE gm_msgid IS NOT NULL;
