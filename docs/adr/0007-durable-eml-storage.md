<a href="0007-durable-eml-storage.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0007-durable-eml-storage.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0007: Durable `.eml` storage with a journal

- **Status:** accepted (Phase 1, 2026-12-18)

## Context
Complete `.eml` files are the original and immutable source (spec §7). There is no atomic transaction between the file system and SQLite; the spec asks for a journal/outbox and tested recovery, with fault injection at each point.

## Alternatives
1. Write the file and then the database, without a journal: a crash between the two leaves untracked orphans.
2. BLOB in SQLite: forbidden by the spec (no attachment BLOBs, interoperable `.eml`).
3. **Journal in SQLite + temporary file on the same partition + atomic publication + idempotent recovery** (chosen).

## Decision
Writing (`Store::eml_persist`):
1. Row `storage_journal(state='writing')`.
2. Stream to `accounts/<account>/messages/.tmp/<uuid>.part`, SHA-256 and size in 64 KiB blocks; limit of 256 MiB (refuses, never truncates); `fsync`.
3. The journal becomes `synced` with hash and size. If the account already has the same hash: deletes the temporary file and returns the existing one (deduplication by account + SHA-256; Message-ID is not a criterion).
4. Publication in `YYYY/MM/<uuid>.eml` **without overwriting**: `MoveFileExW(MOVEFILE_WRITE_THROUGH)` without `REPLACE_EXISTING` on Windows; `rename` + folder `fsync` on Unix.
5. Transaction: inserts `eml_objects(availability='complete')` and deletes the journal.

Recovery (`Store::eml_recover`): fast at each start (journal + orphan `.part` files); **full** when the `.running` mark of the last start still exists (unclean shutdown): it also reindexes `.eml` files without a record, removes a copy that is byte-for-byte identical to an intact record, marks absent ones as `missing` and restores the ones that come back. A file changed outside the app is counted (`hash_mismatch`) and **never deleted**. Names outside the pattern `YYYY/MM/<uuid>.eml` are ignored and preserved.

## Consequences
- A message is only "stored" after step 5. Until then, the origin (server) is still the valid copy: the retention policy (Phase 4) must require `availability='complete'` and a verified hash before any remote removal.
- `synchronous=NORMAL` in WAL: in a power failure, the last transactions may roll back; the published file without a record is reindexed by the full recovery. A real power failure was **not** simulated (only abrupt process termination).
- A full scan costs O(n) files; it only happens after an unclean shutdown. Not yet measured with many files (there are no real `.eml` files before Phase 2).

## Evidence
`crates/mailflow-storage/tests/eml_durability.rs`: child process (`mailflow-crashtest`) **aborted** with `std::process::abort()` at each of the 5 points; in all of them, recovery leaves an empty journal, no `.part`, no lost file (published → recorded with identical bytes; not published → discarded), is idempotent, and rewriting the same message does not duplicate it. Also: I/O error injected at each point, orphans, twins, absent, restored, `publish` refusing an existing destination.
