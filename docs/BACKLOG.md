# Backlog

Prioridade: P0 = bloqueia o gate da fase; P1 = esperado na fase; P2 = desejável. Tamanho relativo: P/M/G.

## Fase 0 — Viabilidade
| # | Item | Prio | Tam |
|---|---|---|---|
| 0.1 | Repositório, CLAUDE.md, docs iniciais, ADRs 0001–0004 | P0 | M |
| 0.2 | Workspace Cargo: `mailflow-core` (DTOs) e `mailflow-storage` (schema, migrations, sintético, consultas, FTS) | P0 | G |
| 0.3 | App Tauri 2 + Svelte 5: faixa (recolhível), lista, timeline, contexto, tema/densidade persistidos | P0 | G |
| 0.4 | Listas virtualizadas (conversas e timeline com paginação por cursor e âncora) | P0 | M |
| 0.5 | Pastas personalizadas (criar/renomear) e filtros com menu Mais | P1 | P |
| 0.6 | Busca FTS5 na UI | P1 | P |
| 0.7 | Agenda sintética: Lista, Mês, calendário ampliado com transição; cartão de convite e linhas de confirmação | P1 | M |
| 0.8 | Script de benchmark Windows (árvore de processos, start, idle, cenários) + microbench SQLite | P0 | M |
| 0.9 | Script Linux escrito (não executado aqui) | P2 | P |
| 0.10 | Testes unitários Rust/TS, clippy, fmt, svelte-check | P0 | M |

## Fase 1 — Fundação (rascunho)
Storage EML durável com journal e recuperação (P0, G) · caminho de dados configurável + portátil + lock de perfil (P0, M) · cofre do SO via keyring (P0, M) · eventos IPC (P1, P) · ícones do app gerados do logo (P1, P) · teste de contraste automatizado (P1, P) · CI Windows/Linux (P1, M).

## Fases 2–7
Ver ROADMAP.md; detalhar ao fim do gate anterior.
