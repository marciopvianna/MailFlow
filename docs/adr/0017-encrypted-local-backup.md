<a href="0017-encrypted-local-backup.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0017-encrypted-local-backup.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0017: Encrypted local backup and restore

- **Status:** accepted
- **Date:** 2026-12-19
- **Phase:** 4

## Context
Spec §10 asks for incremental, compressed, client-side encrypted backup, with the manifest published last, verification, the user's own key and restore in a separate area. The project forbids inventing cryptography and prioritizes not losing emails.

## Alternatives
- **Own format with XChaCha20-Poly1305 and Argon2:** fewer dependencies, but we would be the ones designing the container, nonces and derivation. Discarded.
- **ZIP with AES:** opens anywhere, but exposes names and sizes and does not authenticate the whole. Discarded.
- **Embedded restic/rustic:** mature, but it is another repository with an index, locks and a lot of code for what we need. Discarded.
- **`age` + zstd + tar:** open format, with independent tools. Chosen.
- **Password chosen by the user:** easier to remember, but the copy is only as strong as the password, and the folder may end up in a public place. A random key, stored in a file, was chosen.
- **Whole database per point or exporting metadata:** the whole database brings everything back (folders, pinned, drafts, sync state) without a second format to maintain. Chosen, without the search index, which is rebuilt.

## Decision
- Crate `mailflow-backup`, with the `Destination` contract (write, open, list, remove) and the local folder as the first implementation. Format in docs/BACKUP_RESTORE.md.
- Post-quantum `age` key: the copy may be kept for years, and `age` itself recommends this type for new keys.
- The `age` format does not say who wrote the file. The manifest carries an HMAC with a key derived from the recovery key and contains the hash of everything it points to.
- Each pack is read back and opened before it counts.
- Restore never touches the profile in use. The switch uses the data folder pointer that already existed (ADR 0006).

## Consequences
- Losing the key means losing the copy. The app insists until it is confirmed.
- New dependencies: `age`, `zstd` (C, embedded), `tar`, `hkdf`, `hmac`. `age` in Rust is still version 0.x, and its authors call it beta; we found no published audit of the whole crate. The risk is contained by checking each pack and by it being an open format, which the reference tool in Go should open (not tested).
- Each point stores a copy of the database. The cleanup keeps 10 points and one per month.
- Extra space of up to one pack is used in `<profile>/backups/tmp` during the run, besides the database copy.

## Evidence
Measured on 2026-12-19, Windows 10, with a copy of the database and the `.eml` files of a real profile (14,602 messages, 3.9 GB), destination on another drive (NTFS, internal), by the engine in release and without the interface:

| Stage | Time | Result |
|---|---:|---|
| First copy | 138.3 s | 2,016 MB written, 0 problems |
| Second copy, no new messages | 1.6 s | 11.8 MB written |
| Full verification | 7.4 s | 125 packs, 0 damaged |
| Restore | 41.0 s | 14,602 of 14,602 byte-for-byte equal to the original |

Peak private memory of the process: 31 MB (samples every 3 s).

Automatic tests in `crates/mailflow-backup/tests/backup.rs`: round trip, incremental copy, nothing readable in the folder, wrong key, changed file, damaged pack, disconnected destination, interruption at each write, cancel and continue, send queue.

Not tested: opening the copy with the external `age` tool; USB or network drive; Linux.
