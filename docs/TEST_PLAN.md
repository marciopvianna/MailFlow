# Plano de testes

## Matriz por fase
| Fase | Tipo | Cobertura |
|---|---|---|
| 0 | Unitário Rust | geração sintética determinística (mesma semente → mesmo hash), migrations idempotentes, paginação por cursor sem duplicar/pular, filtros, FTS (acentos, prefixo), validação de limites dos commands |
| 0 | Unitário TS (vitest) | janela de virtualização (cálculo de faixa visível, âncora ao prepender), formatação de datas, calendário do mês |
| 0 | Typecheck/lint | `svelte-check`, `cargo clippy -D warnings`, `cargo fmt --check` |
| 0 | Desempenho | `scripts/bench-windows.ps1` (memória da árvore, start, idle), microbench SQLite |
| 1 | Durabilidade | crash em cada ponto da escrita EML/SQLite, recuperação de órfãos, lock de perfil |
| 1 | Acessibilidade | contraste dos tokens (teste automatizado), foco/teclado |
| 2 | Integração | servidor IMAP/POP3/SMTP de teste local (ex.: GreenMail/Dovecot em container **só no ambiente de teste**), UIDVALIDITY mudando, SMTP ambíguo |
| 3 | Threading/ics | fixtures MIME e .ics (fusos, recorrência, CANCEL, SEQUENCE, malformados) |
| 4 | Backup | interrompido, manifesto ausente, corrupção, chave errada, quota |
| 5 | Sync | 2–3 dispositivos, fora de ordem, duplicados, relógios diferentes |
| 3+ | Segurança | XSS, CSS exfil, pixel de rastreio, IPC a partir do conteúdo, path traversal |

## Fixtures
`tests/fixtures/`: somente sintéticas ou anonimizadas. Nunca e-mails pessoais.

## CI (proposta, Fase 1)
Runners Windows e Linux separados: fmt, clippy, test, svelte-check, vitest, build, `cargo audit`, `pnpm audit`. Linux não valida Windows nem Android.
