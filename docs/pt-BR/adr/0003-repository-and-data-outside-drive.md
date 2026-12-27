<a href="../../adr/0003-repository-and-data-outside-drive.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0003-repository-and-data-outside-drive.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0003 — Repositório e dados de desenvolvimento fora de pasta sincronizada

- **Status:** aceita (usuário, 2026-12-17)

## Contexto
A spec original estava em uma pasta sincronizada pelo Google Drive Desktop. A spec proíbe SQLite ativo em pastas sincronizadas por terceiros; `target/` e `node_modules/` geram dezenas de milhares de arquivos que o Drive tentaria sincronizar.

## Decisão
- Repositório em disco local, fora de qualquer pasta sincronizada (git, branch `main`). O arquivo original no Drive permanece intocado.
- Banco sintético e artefatos de benchmark em `%LOCALAPPDATA%\MailFlow-dev\`, fora do repositório.

## Consequências
Backup do código via git remoto (a definir pelo usuário), não via Drive.
