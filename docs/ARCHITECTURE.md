<a href="ARCHITECTURE.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/ARCHITECTURE.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# Architecture

Modular monolith, local-first, offline-first, event-driven. No server of its own. Status: confirmed at the Phase 0 gate (ADR 0001); Phase 1 implemented.

## Layers
```mermaid
flowchart TD
    UI["Svelte 5 (apps/desktop/src)"] --> IPC["Tauri IPC: typed commands + compact events"]
    IPC --> APP["Application services (src-tauri)"]
    APP --> CORE["mailflow-core: entities, DTOs, contracts, errors"]
    APP --> STOR["mailflow-storage: SQLite+FTS5, migrations, profile, durable EML"]
    APP --> VAULT["mailflow-vault: OS vault"]
    APP --> ENG["mailflow-engine: synchronization and send queue"]
    ENG --> MAIL["mailflow-mail: TLS/IMAP/POP3/SMTP/MIME"]
    ENG --> STOR
    APP -.Phase 3.-> THREAD["mailflow-threading"]
    APP --> BACK["mailflow-backup"]
    APP -.Phase 5.-> SYNC["mailflow-sync"]
```
Dashed lines: crates not created yet (created only in the phase where they gain a real responsibility).

## Boundaries
- **UI** never accesses the database, the data filesystem, credentials or the mail network. It receives minimal, paginated DTOs.
- **Commands** validate input (size limits, opaque cursors) and return stable errors `{code, message, action}` without sensitive content.
- **Core** doesn't depend on Tauri: it can be tested with plain `cargo test` and reused on Android.
- **Storage** is the only one that opens SQLite (single writer + readers; WAL on a local disk).

## Phase 0 — what exists
| Piece | Where | Role |
|---|---|---|
| `mailflow-core` | crates/mailflow-core | DTOs (`ConversationSummary`, `MessageItem`, `Folder`, `Invite`, `Page<T>`, `Settings`), opaque cursor |
| `mailflow-storage` | crates/mailflow-storage | schema + migrations, deterministic synthetic generator, paginated queries, FTS5 |
| Tauri app | apps/desktop/src-tauri | commands, state (connection pool), memory diagnostics |
| UI | apps/desktop/src | approved layout, virtualized lists, Calendar, theme |

## Phase 1 — what was added
| Piece | Where | Role |
|---|---|---|
| profile | `mailflow-storage/src/profile.rs` | data folder, refusal of unsafe locations, instance lock (ADR 0006) |
| durable EML | `mailflow-storage/src/eml.rs` | journal, publishing without overwriting, recovery (ADR 0007) |
| `mailflow-vault` | crates/mailflow-vault | OS vault through keyring-core (ADR 0008) |
| viewer | `src-tauri/src/viewer.rs` | `mfview` protocol, response CSP (ADR 0009) |
| self-test | `src-tauri/src/selftest.rs` | TCP spy + IPC canary (only with `MAILFLOW_SELFTEST`) |

## Phase 2 — what was added (ADR 0010)
| Piece | Where | Role |
|---|---|---|
| account model | `mailflow-core/src/account.rs` | validated, normalized configuration |
| `mailflow-mail` | crates/mailflow-mail | protocol adapters, no database |
| `mailflow-engine` | crates/mailflow-engine | idempotent synchronization, send queue, `Secrets` trait |
| repository | `mailflow-storage/src/mail.rs` | accounts, mailboxes, locations, queue (schema v3) |
| commands | `src-tauri/src/mail_cmds.rs` | bridge UI ↔ engine ↔ vault; background loop every 60 s |

Commands: `mail_accounts`, `mail_certificate_probe`, `mail_account_check`, `mail_account_add`, `mail_account_update`, `mail_account_remove`, `mail_mailboxes`, `mail_sync`, `mail_send`, `mail_outgoing`, `mail_outgoing_decide`. Events (counts and codes only): `mail_sync_progress`, `mail_sync_done`, `mail_queue_done`, `mail_outgoing_recovered`, `mail_accounts_changed`. The password crosses the IPC only when an account is added or the password is changed, on its way to the vault.

New commands in Phase 1: `app_info`, `storage_status`, `storage_set_location {path}`, `storage_reset_location`, `vault_status`, and the self-test ones (`selftest_info`, `selftest_canary`, `selftest_finish`; inert without `MAILFLOW_SELFTEST`).

Events: `storage_recovered` (recovery counts, no file names) and `storage_warning` (`recovery_failed`). Recovery runs on a thread of its own, off the window thread.

## IPC contracts (Phase 0)
| Command | Input | Output |
|---|---|---|
| `conversations_list` | `{cursor?, filter, folder_id?, limit≤100}` | `Page<ConversationSummary>` |
| `messages_page` | `{conversation_id, before?, limit≤100}` | `Page<MessageItem>` (newest first) |
| `folders_list` / `folder_create` / `folder_rename` | — / `{name, parent_id?}` / `{id, name}` | `Folder[]` / `Folder` |
| `search` | `{query, cursor?, limit≤50}` | `Page<SearchHit>` |
| `invites_list` | `{month}` | `Invite[]` |
| `invite_respond` | `{invite_id, response}` | `Invite` (Phase 0: only changes the synthetic state; nothing is sent) |
| `settings_get` / `settings_update` | — / `Settings` | `Settings` |
| `dataset_info` | — | counts and the "synthetic" notice |

Events (Phase 0): none besides the Tauri lifecycle. From Phase 1 on: `conversation_updated`, `sync_status`, etc. (spec §14).

## Runtime data
See docs/STORAGE.md (folder resolution order, portable mode, control files).
