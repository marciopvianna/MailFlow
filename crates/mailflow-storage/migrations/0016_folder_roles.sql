-- Fase 4 (4.11, ADR 0025): pasta que o usuário indicou como Lixeira ou
-- Arquivo, quando o servidor não diz qual é. O que o servidor diz vale mais.
ALTER TABLE mailboxes ADD COLUMN user_role TEXT
    CHECK (user_role IS NULL OR user_role IN ('trash', 'archive'));

-- conversations.hidden vira máscara: 1 = só Spam ou Lixeira; 2 = a conta
-- desconectada (ou o arquivo de importados) foi tirada da lista. Zero = visível.
