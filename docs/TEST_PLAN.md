# Plano de testes

## Matriz por fase
| Fase | Tipo | Cobertura |
|---|---|---|
| 0 | Unitário Rust | geração sintética determinística (mesma semente → mesmo hash), migrations idempotentes, paginação por cursor sem duplicar/pular, filtros, FTS (acentos, prefixo), validação de limites dos commands |
| 0 | Unitário TS (vitest) | janela de virtualização (cálculo de faixa visível, âncora ao prepender), formatação de datas, calendário do mês |
| 0 | Typecheck/lint | `svelte-check`, `cargo clippy -D warnings`, `cargo fmt --check` |
| 0 | Desempenho | `scripts/bench-windows.ps1` (memória da árvore, start, idle), microbench SQLite |
| 1 | Durabilidade | crash real (processo abortado) em cada um dos 5 pontos da escrita EML, erro de E/S em cada ponto, recuperação de órfãos/gêmeos/ausentes, bloqueio de perfil (`eml_durability.rs`, `profile.rs`) |
| 1 | Cofre | ida e volta no cofre real do SO (`mailflow-vault/tests/native.rs`, `--ignored`) |
| 1 | Isolamento | `scripts/selftest-isolation.ps1`: fixture hostil no WebView2 real, 3 modos (produção, só camadas, controle positivo) |
| 1 | Acessibilidade | contraste dos tokens nos 2 temas (`contrast.test.ts`, texto 4,5:1, componentes 3:1); foco/teclado manual |
| 2 | Integração | servidor IMAP/POP3/SMTP de teste local (ex.: GreenMail/Dovecot em container **só no ambiente de teste**), UIDVALIDITY mudando, SMTP ambíguo |
| 3 | Threading/ics | fixtures MIME e .ics (fusos, recorrência, CANCEL, SEQUENCE, malformados) |
| 4 | Backup | interrompido, manifesto ausente, corrupção, chave errada, quota |
| 5 | Sync | 2–3 dispositivos, fora de ordem, duplicados, relógios diferentes |
| 3+ | Segurança | XSS, CSS exfil, pixel de rastreio, IPC a partir do conteúdo, path traversal |

## Fixtures
`tests/fixtures/`: somente sintéticas ou anonimizadas. Nunca e-mails pessoais.

## CI (`.github/workflows/ci.yml`, Fase 1)
Runners Windows e Linux separados: svelte-check, vitest, build do frontend, fmt, clippy `-D warnings`, `cargo test`; job de `pnpm audit --prod` e `cargo audit`. Linux não valida Windows nem Android. Ficam fora do CI (exigem desktop ou cofre real): autoteste de isolamento, benchmark e teste do cofre nativo.
