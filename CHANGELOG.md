# Changelog

Formato baseado em [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/). Versões seguem [SemVer](https://semver.org/lang/pt-BR/) a partir da primeira versão pública.

## [Não lançado]

### Licença

- Projeto licenciado sob GPL-3.0-only (`LICENSE`, ADR 0005). Gate da Fase 0 aprovado em 2026-12-18.

### Fase 0: viabilidade

- Regras permanentes do projeto (`CLAUDE.md`) e documentação técnica inicial em `docs/`, com ADRs 0001 a 0004.
- Workspace Rust: `mailflow-core` (contratos e validação) e `mailflow-storage` (SQLite com WAL, FTS5, migrations versionadas e gerador sintético determinístico).
- App desktop Tauri 2 + Svelte 5: lista e linha do tempo virtualizadas, pastas personalizadas, filtros, busca, Agenda de convites `.ics` (lista, mês e modo ampliado), cartão de convite, tema e densidade.
- Identidade visual "Cobalto e limão" e logotipo avião de papel (`packages/design-system`).
- Segurança: CSP restritiva, capability mínima (`core:default`), erros de armazenamento não expostos à interface.
- Benchmarks: `mailflow-sqlbench` (consultas), `scripts/bench-windows.ps1` (memória da árvore de processos, início, CPU), `scripts/bench-linux.sh` (escrito, não executado) e referência do Thunderbird sem contas.
- WebView2 iniciado com `--js-flags=--optimize-for-size`, que reduziu a memória ociosa medida em cerca de 35 MB.
