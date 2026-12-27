<a href="STORAGE.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/STORAGE.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# Storage (EML)

Status: **implemented in Phase 1** (ADR 0006, ADR 0007). Normative rules in spec §7.

## Layout
```text
<data>/
  database/mailflow.sqlite3
  accounts/<account-uuid>/messages/<YYYY>/<MM>/<message-uuid>.eml
  accounts/<account-uuid>/drafts/
  cache/{attachments,thumbnails,avatars}/   (byte-limited, LRU)
  backups/  config/  logs/
```
- `<data>`, in order: `MAILFLOW_DATA_DIR`; `<exe>/data` if a file named `portable` exists next to the executable; the folder in the `data-location.txt` pointer (chosen in Settings); the default folder `%LOCALAPPDATA%\MailFlow-dev` (Windows) or `$XDG_DATA_HOME/mailflow-dev` / `~/.local/share/mailflow-dev` (Linux). The `-dev` suffix applies only to the development build; the release build uses `MailFlow-perfil` (Windows; `MailFlow` is the installed program's folder) and `mailflow`.
- Control files: `.mailflow.lock` (exclusive profile lock) and `.running` (exists while the app runs; if left behind, the next start performs the full recovery).
- Received and sent mail in the same directory; the direction is in the metadata.

## Durable write (implemented in `crates/mailflow-storage/src/eml.rs`)
1. Row in `storage_journal` (`writing`).
2. Stream to `accounts/<account>/messages/.tmp/<uuid>.part` (same partition), SHA-256 and size in 64 KiB blocks, 256 MiB limit; `fsync`; journal becomes `synced`.
3. Same hash already recorded for the account → deletes the temporary file and returns the existing one.
4. Publishes without overwriting (`MoveFileExW` with `MOVEFILE_WRITE_THROUGH` on Windows; `rename` + folder `fsync` on Unix).
5. Transaction: inserts `eml_objects` (`complete`) and deletes the journal row.
6. Recovery: a quick one on every start (journal, orphan `.part` files); a full one after an unclean shutdown (reindexes `.eml` files with no record, removes a copy identical to an intact record, marks `missing`, restores the ones that come back, counts and preserves files changed outside the app).

## Invariants
- `.eml` is immutable; names = UUID; never paths coming from the content.
- Deduplication by (account, SHA-256) + server locations; Message-ID is only an index.
- A profile lock (exclusive lock file) prevents two instances.
- Active SQLite on a network, removable media or a synced folder: refused with a warning.

## State in Phase 1
The database is at `<data>/database/mailflow.sqlite3`; conversations are still synthetic. The `.eml` storage is ready and tested, but only the tests write files: there are no real accounts until Phase 2. The old Phase 0 `MailFlow-dev\mailflow-synthetic.sqlite3` is no longer used.

Tests: `crates/mailflow-storage/tests/eml_durability.rs` (real crash with `abort()` at each point, I/O error at each point, orphans, twins, missing files).
