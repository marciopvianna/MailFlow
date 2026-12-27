<a href="../TEST_PLAN.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="TEST_PLAN.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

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
| 2 | Protocolo (unitário) | POP3 e SMTP contra servidores falsos em memória: dot-stuffing, limites, UIDL, queda antes/depois do DATA, timeout, RCPT recusado |
| 2 | Integração | GreenMail 2.1.8 em Docker (`tests/greenmail/compose.yaml`, **só teste**): `mailflow-mail` 5 testes, `mailflow-engine` 8 testes (sem duplicar, queda entre `.eml` e localização, UIDVALIDITY, POP3, fila, SMTP ambíguo, senha errada) |
| 2 | Conta real | Gmail de teste autorizado pelo usuário, só leitura + envio para o próprio endereço; feito pela UI, senha digitada pelo usuário |
| 3 | Threading/ics | fixtures MIME e .ics (fusos, recorrência, CANCEL, SEQUENCE, malformados) |
| 4 | Backup | interrompido, manifesto ausente, corrupção, chave errada, quota |
| 4 | Retenção | GreenMail e servidores falsos (`retention_*`): só o alvo sai; cópia danificada, pasta renumerada, estrela nova e queda no meio seguram a mensagem |
| 5 | Sync | 2–3 dispositivos, fora de ordem, duplicados, relógios diferentes |
| 6 | Android | Emulador 15 com GreenMail: receber com o app fechado, congelado e aberto no meio (ADR 0027) |
| 7 | Acessibilidade | `scripts/acessibilidade.mjs`: axe-core e foco do teclado no app real |
| 3+ | Segurança | XSS, CSS exfil, pixel de rastreio, IPC a partir do conteúdo, path traversal |

## Fixtures
`tests/fixtures/`: somente sintéticas ou anonimizadas. Nunca e-mails pessoais.

## CI (`.github/workflows/ci.yml`, Fase 1)
Runners Windows e Linux separados: svelte-check, vitest, build do frontend, fmt, clippy `-D warnings`, `cargo test`; job de `pnpm audit --prod` e `cargo audit`. Linux não valida Windows nem Android. No Linux, um passo sobe o GreenMail e roda os testes de integração da Fase 2. Ficam fora do CI (exigem desktop, cofre real ou conta real): autoteste de isolamento, benchmark, teste do cofre nativo e conta Gmail.
