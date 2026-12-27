<a href="0006-data-profile.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0006-data-profile.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0006: Data profile: location, portable mode and instance lock

- **Status:** accepted (Phase 1, 2026-12-18; reversible decision made by the agent, see §Hypotheses)

## Context
The spec (§7.1) requires a configurable data folder, portable mode, an instance lock and refusal of an active SQLite in a network folder, removable media or synced folder. ADR 0003 already took the repository out of Google Drive; the same risk applies to the user's data.

## Alternatives
1. Fixed path per user: simple, does not cover portable mode or user choice.
2. **Resolution order with a pointer** (chosen): `MAILFLOW_DATA_DIR` → `portable` file next to the executable (`<exe>/data`) → `data-location.txt` pointer in the default folder → default folder.
3. Configuration in the Windows registry: not portable and OS-specific.

Instance lock: `File::try_lock` from the standard library (Rust ≥ 1.89, `LockFileEx` on Windows and `flock` on Unix), without a new dependency. Discarded alternative: Tauri's single-instance plugin (it does not protect against two different executables on the same profile, and does not serve the core without Tauri).

Detection of an unsafe location: drive type (`GetDriveTypeW`: network, removable), UNC path, volume label (`GetVolumeInformationW`: Google Drive for desktop appears as a **fixed** FAT32 disk with the label "Google Drive" on this machine), `OneDrive*` variables and known folder names (OneDrive, Google Drive, Meu Drive, Dropbox, iCloud Drive, Nextcloud, pCloud, MEGA).

## Decision
- Default folder `%LOCALAPPDATA%\MailFlow-dev` (Windows) or `$XDG_DATA_HOME/mailflow-dev` / `~/.local/share/mailflow-dev` while there is only synthetic data. In Phase 2, with real accounts, it becomes `MailFlow`/`mailflow`.
- Structure created on opening: `database/`, `accounts/`, `cache/{attachments,thumbnails,avatars}/`, `backups/`, `config/`, `logs/`.
- Unsafe location or profile already open: native warning (`MessageBoxW`) and shutdown, before opening the database.
- Choosing a folder through the interface: accepts only a **new or empty** folder, absolute, without `..`, writable and safe; applies at the next start. **There is no data migration in this phase**: old data stays where it is. Safe migration (pause, copy, verify, switch, keep the origin) is left for when there is real data (Phase 2/7).

## Hypotheses
- The list of synced names covers the common providers; others (e.g. Box, Sync.com) are not detected. A false negative is possible; a false positive is rare (exact folder name).
- Linux: volume type and free space are **not** checked in this phase (only folder names). No Linux test on this machine.

## Consequences
- The benchmark scripts keep using `MAILFLOW_DATA_DIR` ("environment variable" mode; the UI does not allow changing the folder in that mode).
- The old synthetic database `MailFlow-dev\mailflow-synthetic.sqlite3` from Phase 0 is no longer used; it can be deleted by hand.

## Evidence
`crates/mailflow-storage/src/profile.rs` (tests: resolution of the 4 sources, chosen folder empty/absolute/safe, detection of synced/network/removable/UNC, second lock refused). Manual test in release: the second instance shows "o perfil já está aberto em outra instância do MailFlow" (the profile is already open in another MailFlow instance) and the first stays open.
