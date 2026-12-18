-- Fase 3: remetentes cujas imagens externas o usuário mandou sempre carregar
-- ("Sempre carregar deste remetente"). Só o endereço e quando; nada do
-- conteúdo. As imagens continuam sendo buscadas pelo backend, nunca pelo WebView.
CREATE TABLE image_senders (
    address  TEXT PRIMARY KEY COLLATE NOCASE,
    added_at INTEGER NOT NULL
) WITHOUT ROWID;
