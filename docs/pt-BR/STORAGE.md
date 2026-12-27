<a href="../STORAGE.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="STORAGE.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# Armazenamento (EML)

Status: **implementado na Fase 1** (ADR 0006, ADR 0007). Regras normativas na spec §7.

## Layout
```text
<data>/
  database/mailflow.sqlite3
  accounts/<account-uuid>/messages/<AAAA>/<MM>/<message-uuid>.eml
  accounts/<account-uuid>/drafts/
  cache/{attachments,thumbnails,avatars}/   (limitado por bytes, LRU)
  backups/  config/  logs/
```
- `<data>`, em ordem: `MAILFLOW_DATA_DIR`; `<exe>/data` se existir o arquivo `portable` ao lado do executável; a pasta do ponteiro `data-location.txt` (escolhida em Configurações); a pasta padrão `%LOCALAPPDATA%\MailFlow-dev` (Windows) ou `$XDG_DATA_HOME/mailflow-dev` / `~/.local/share/mailflow-dev` (Linux). O sufixo `-dev` vale só na compilação de desenvolvimento; a de release usa `MailFlow-perfil` (Windows; `MailFlow` é a pasta do programa instalado) e `mailflow`.
- Arquivos de controle: `.mailflow.lock` (bloqueio exclusivo do perfil) e `.running` (existe enquanto o app roda; se sobrar, o próximo início faz a recuperação completa).
- Recebidos e enviados no mesmo diretório; direção fica nos metadados.

## Escrita durável (implementada em `crates/mailflow-storage/src/eml.rs`)
1. Linha em `storage_journal` (`writing`).
2. Stream para `accounts/<conta>/messages/.tmp/<uuid>.part` (mesma partição), SHA-256 e tamanho por blocos de 64 KiB, limite de 256 MiB; `fsync`; journal vira `synced`.
3. Mesmo hash já registrado na conta → apaga o temporário e devolve o existente.
4. Publicação sem sobrescrever (`MoveFileExW` com `MOVEFILE_WRITE_THROUGH` no Windows; `rename` + `fsync` da pasta no Unix).
5. Transação: insere `eml_objects` (`complete`) e apaga o journal.
6. Recuperação: rápida a cada início (journal, `.part` órfãos); completa após encerramento não limpo (reindexa `.eml` sem registro, remove cópia idêntica a um registro íntegro, marca `missing`, restaura os que voltam, conta e preserva arquivos alterados fora do app).

## Invariantes
- `.eml` imutável; nomes = UUID; nunca caminhos vindos do conteúdo.
- Deduplicação por (conta, SHA-256) + localizações do servidor; Message-ID é só índice.
- Lock de perfil (arquivo de lock exclusivo) impede duas instâncias.
- SQLite ativo em rede, mídia removível ou pasta sincronizada: recusado com aviso.

## Estado na Fase 1
O banco fica em `<data>/database/mailflow.sqlite3`; as conversas ainda são sintéticas. O armazenamento `.eml` está pronto e testado, mas só os testes gravam arquivos: não há contas reais até a Fase 2. O antigo `MailFlow-dev\mailflow-synthetic.sqlite3` da Fase 0 não é mais usado.

Testes: `crates/mailflow-storage/tests/eml_durability.rs` (crash real com `abort()` em cada ponto, erro de E/S em cada ponto, órfãos, gêmeos, ausentes).
