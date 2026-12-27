<a href="../../adr/0007-durable-eml-storage.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0007-durable-eml-storage.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0007 — Armazenamento durável de `.eml` com journal

- **Status:** aceita (Fase 1, 2026-12-18)

## Contexto
`.eml` completos são a fonte original e imutável (spec §7). Não existe transação atômica entre sistema de arquivos e SQLite; a spec pede journal/outbox e recuperação testada, com fault injection em cada ponto.

## Alternativas
1. Gravar o arquivo e depois o banco, sem journal: um crash entre os dois deixa órfãos sem rastreio.
2. BLOB no SQLite: proibido pela spec (sem BLOBs de anexo, `.eml` interoperável).
3. **Journal no SQLite + temporário na mesma partição + publicação atômica + recuperação idempotente** (escolhida).

## Decisão
Escrita (`Store::eml_persist`):
1. Linha `storage_journal(state='writing')`.
2. Stream para `accounts/<conta>/messages/.tmp/<uuid>.part`, SHA-256 e tamanho por blocos de 64 KiB; limite de 256 MiB (recusa, nunca trunca); `fsync`.
3. Journal vira `synced` com hash e tamanho. Se a conta já tem o mesmo hash: apaga o temporário e devolve o existente (deduplicação por conta + SHA-256; Message-ID não é critério).
4. Publicação em `AAAA/MM/<uuid>.eml` **sem sobrescrever**: `MoveFileExW(MOVEFILE_WRITE_THROUGH)` sem `REPLACE_EXISTING` no Windows; `rename` + `fsync` da pasta no Unix.
5. Transação: insere `eml_objects(availability='complete')` e apaga o journal.

Recuperação (`Store::eml_recover`): rápida a cada início (journal + `.part` órfãos); **completa** quando a marca `.running` do último início ainda existe (encerramento não limpo): também reindexa `.eml` sem registro, remove cópia byte a byte idêntica a um registro íntegro, marca ausentes como `missing` e restaura os que voltam. Arquivo alterado fora do app é contado (`hash_mismatch`) e **nunca apagado**. Nomes fora do padrão `AAAA/MM/<uuid>.eml` são ignorados e preservados.

## Consequências
- Uma mensagem só é "armazenada" depois do passo 5. Até lá, a origem (servidor) continua sendo a cópia válida: a política de retenção (Fase 4) deve exigir `availability='complete'` e hash verificado antes de qualquer remoção remota.
- `synchronous=NORMAL` em WAL: numa queda de energia, as últimas transações podem voltar atrás; o arquivo publicado sem registro é reindexado pela recuperação completa. Queda de energia real **não** foi simulada (só término abrupto do processo).
- Varredura completa custa O(n) arquivos; só acontece após encerramento não limpo. Ainda não medida com muitos arquivos (não há `.eml` reais antes da Fase 2).

## Evidência
`crates/mailflow-storage/tests/eml_durability.rs`: processo filho (`mailflow-crashtest`) **abortado** com `std::process::abort()` em cada um dos 5 pontos; em todos, a recuperação deixa journal vazio, nenhum `.part`, nenhum arquivo perdido (publicado → registrado com bytes idênticos; não publicado → descartado), é idempotente, e regravar a mesma mensagem não duplica. Também: erro de E/S injetado em cada ponto, órfãos, gêmeos, ausentes, restaurados, `publish` recusando destino existente.
