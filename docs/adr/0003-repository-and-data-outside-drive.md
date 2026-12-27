<a href="0003-repository-and-data-outside-drive.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0003-repository-and-data-outside-drive.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0003: Repository and development data outside a synced folder

- **Status:** accepted (user, 2026-12-17)

## Context
The original spec was in a folder synced by Google Drive Desktop. The spec forbids an active SQLite in folders synced by third parties; `target/` and `node_modules/` generate tens of thousands of files that Drive would try to sync.

## Decision
- Repository on a local disk, outside any synced folder (git, branch `main`). The original file on Drive remains untouched.
- Synthetic database and benchmark artifacts in `%LOCALAPPDATA%\MailFlow-dev\`, outside the repository.

## Consequences
Code backup through a git remote (to be defined by the user), not through Drive.
