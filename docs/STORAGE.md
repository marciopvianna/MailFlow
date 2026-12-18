# Armazenamento (EML)

Status: **proposta** — implementação na Fase 1. Regras normativas na spec §7.

## Layout
```text
<data>/
  database/mailflow.sqlite3
  accounts/<account-uuid>/messages/<AAAA>/<MM>/<message-uuid>.eml
  accounts/<account-uuid>/drafts/
  cache/{attachments,thumbnails,avatars}/   (limitado por bytes, LRU)
  backups/  config/  logs/
```
- `<data>`: `%LOCALAPPDATA%\MailFlow` (Windows), `$XDG_DATA_HOME/mailflow` ou `~/.local/share/mailflow` (Linux), `MailFlow/data` ao lado do executável no modo portátil.
- Recebidos e enviados no mesmo diretório; direção fica nos metadados.

## Escrita durável
1. Stream para `<dir>/.tmp/<uuid>.part` na mesma partição, calculando SHA-256 e tamanho por blocos.
2. `fsync` do arquivo → `rename` atômico para o nome final → `fsync` do diretório (Linux).
3. Registro em `messages` com `availability = 'complete'` na mesma transação que remove a entrada do journal `storage_journal`.
4. Recuperação no início: `.part` órfãos apagados; finais sem linha no banco reindexados; linhas sem arquivo marcadas `missing`.

## Invariantes
- `.eml` imutável; nomes = UUID; nunca caminhos vindos do conteúdo.
- Deduplicação por (conta, SHA-256) + localizações do servidor; Message-ID é só índice.
- Lock de perfil (arquivo de lock exclusivo) impede duas instâncias.
- SQLite ativo em rede, mídia removível ou pasta sincronizada: recusado com aviso.

## Fase 0
Somente o banco sintético em `%LOCALAPPDATA%\MailFlow-dev\mailflow-synthetic.sqlite3`. Nenhum `.eml` é gerado.
