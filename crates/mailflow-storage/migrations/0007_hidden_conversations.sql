-- Fase 3 (3.3): mensagens de Spam e Lixeira entram nas conversas, mas uma
-- conversa só com elas fica oculta da lista padrão e da busca; aparece ao
-- filtrar pela pasta. O filtro por pasta/marcador do servidor usa
-- message_locations (índice por pasta abaixo).
ALTER TABLE conversations ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;
CREATE INDEX conversations_visible ON conversations(hidden, last_at DESC, id DESC);
