<a href="DATABASE.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/DATABASE.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# Database (SQLite + FTS5)

Configuration: `journal_mode=WAL`, `foreign_keys=ON`, `synchronous=NORMAL`, `busy_timeout=5000`, one writer. Versioned migrations in `crates/mailflow-storage/migrations/NNNN_*.sql`, applied in a transaction and recorded in `schema_migrations`.

## Phase 0 schema (implemented)
| Table | Main columns | Notes |
|---|---|---|
| `accounts` | id, name, address, color | synthetic |
| `folders` | id, parent_id, name, kind (`local`/`imap`), position | hierarchy |
| `conversations` | id, account_id, title, last_at, last_preview, unread, pinned, follow_up, has_attachment, folder_id, msg_count | projection for the list |
| `messages` | id, conversation_id, account_id, sender, is_sent, sent_at, body_text, has_attachment, attachment_name, attachment_size | `body_text` only in Phase 0 (synthetic text). In Phase 1 the body comes from the `.eml` and only the indexable text stays in the FTS |
| `invites` | id, conversation_id, message_id, title, starts_at, ends_at, location, organizer, attendees, my_response | projection of the invites; see schema v9 |
| `settings` | key, value | theme, density, collapsed rail |
| `messages_fts` | FTS5(subject, sender, body) `content=''`… | see below |

### Indexes (by real query)
- List: `conversations(last_at DESC, id DESC)` and `(folder_id, last_at DESC, id DESC)`; the unread filter uses a partial index `WHERE unread > 0`.
- Timeline: `messages(conversation_id, sent_at DESC, id DESC)`.
- Calendar: `invites(starts_at)`.

### Pagination
Opaque cursor = base64 of `(last_at, id)` (keyset). Never `OFFSET`.

### FTS5
`messages_fts(title, sender, body, tokenize='unicode61 remove_diacritics 2')`, external content over `messages` (rowid = `messages.rowid`). Prefix search with `*`; `bm25` ranking.

## Schema v2 (Phase 1, migration `0002_eml_storage.sql`)
| Table | Columns | Notes |
|---|---|---|
| `eml_objects` | id (UUID = file name), account_key (UUID), rel_path (unique), sha256, size, availability (`complete`/`missing`), stored_at | unique on (account_key, sha256): deduplication |
| `storage_journal` | id, account_key, tmp_path, final_path, state (`writing`/`synced`), sha256, size, created_at | a row exists only during a write; see docs/STORAGE.md |

`eml_objects` is not linked to `messages` (synthetic) yet. The link comes in Phase 3 (real conversations).

## Schema v3 (Phase 2, migration `0003_mail_core.sql`)
| Table | Main columns | Notes |
|---|---|---|
| `mail_accounts` | id, settings_json, enabled, created_at, removed_at, last_sync_at, last_error, pop3_uidl_reliable | password never here (vault); removing only fills `removed_at`; `last_error` is a stable code |
| `mailboxes` | id, account_id, name, delimiter, role, selectable, sync_enabled, uid_validity, uid_next, present, last_sync_at | unique on (account_id, name); a folder that disappears gets `present=0` |
| `message_locations` | (mailbox_id, uid_validity, uid) PK, eml_id, flags, internal_date, first_seen_at, remote_state | `WITHOUT ROWID`; `gone` only records, nothing local is deleted |
| `pop3_messages` | (account_id, uidl) PK, eml_id, first_seen_at, remote_state | `WITHOUT ROWID` |
| `mail_messages` | eml_id PK, account_id, message_id, in_reply_to, subject, from_addr, from_name, sent_date, has_attachments | summary that can be reprocessed from the `.eml` (basis of Phase 3) |
| `outgoing_queue` | id, account_id, eml_id, envelope_json, state, attempts, next_attempt_at, last_error, last_code, sent_copy | states `queued/sending/accepted/failed/uncertain/cancelled` |

Foreign keys to `eml_objects` use `ON UPDATE CASCADE`: when a corrupted twin is replaced, the object's id changes and the references follow.

## Schema v6 (Phase 3, migration `0006_image_senders.sql`)
- `image_senders(address COLLATE NOCASE PRIMARY KEY, added_at)`: senders whose external images the user asked to always load ("Always load from this sender"). Only the address and the date.

## Schema v7 (Phase 3, migration `0007_hidden_conversations.sql`)
- `conversations.hidden` (0/1): 1 when all messages of the conversation are only in Spam or Trash. It stays out of the default list and of search; it appears when filtering by the server folder. Index `conversations_visible(hidden, last_at DESC, id DESC)`.
- The server folder filter uses `message_locations` (`mailbox_id`, `remote_state = 'present'`) linked to `messages.eml_id`; "Starred" (virtual on Gmail, not synced) uses bit 4 of `message_locations.flags` in any folder of the account.

## Schema v8 (Phase 3, migration `0008_search.sql`)
- `messages_fts(title, sender, recipients, files, body)`, without a copy of the content (`content = ''`, `contentless_delete = 1`). `title` = subject of the message itself; `sender` and `recipients` = names and addresses; `files` = names of up to 100 attachments; `body` = up to 64 KiB of text.
- The migration discards and recreates only the index, which is derived from the `.eml` files. Real messages go back to `indexed = 0` and are reindexed when the app opens.

## Schema v9 (Phase 3, migration `0009_calendar.sql`)
- `calendar_parts(eml_id PK, account_id, method, uid, event_json, reply_name, reply_status)`: the calendar of each `.eml`, reprocessable. `reply_*` only in responses.
- `invites` becomes a projection, one row per message with an invite, with `is_current`, `cancelled`, `all_day`, `recurrence`, `zone_assumed` and `reply_to`. The Calendar reads only `is_current = 1`. Rules in ADR 0014.
- `mail_messages` with an extraction version lower than 3 is read again once from the `.eml` files.

## Schema v10 (Phase 3, migration `0010_drafts_contacts.sql`)
- `drafts(id PK, account_id, eml_id, mode, to_text, cc_text, bcc_text, subject, body, include_original, attachments_json, updated_at)`: local drafts. `attachments_json` stores path, name and size, never the bytes. Rules in ADR 0015.
- `contacts(address PK, name, sort_key, search_key, sent_to, received, last_at)`: projection rebuilt after each organizing pass (ADR 0016).

## Schema v11 (Phase 4, migration `0011_backup.sql`)
- `backup_targets(id, kind, path, frequency, key_confirmed_at, last_ok_at, last_attempt_at, last_error, last_problems, last_verified_at, removed_at…)`: destination in use; to stop using it only fills `removed_at`. No key in the database.
- `backup_packs(target_id, name, size, raw_size)`, `backup_objects(target_id, sha256, pack)` and `backup_snapshots(target_id, name, created_at, objects)`: what is already at the destination. They are not included in the database copy; the restore rebuilds them from the manifest.

## Schema v12 (Phase 4, migration `0012_import.sql`)

- `mail_accounts.local`: 1 in the serverless account that holds imported messages. `mail_accounts()` does not return it: it neither syncs nor sends.
- `imported_messages`: messages that came from a file, with the source folder and the requested MailFlow folder (`NULL` once applied). They count as read. See [ADR 0018](adr/0018-file-import.md).
- `settings` (`ui`) also stores the filter, account and folders in use in the list; whatever no longer exists is ignored when read.

## Schema v13 (Phase 4, migration `0013_server_actions.sql`)
- `server_actions(batch, account_id, mailbox_id, uid_validity, uid, eml_id, op, target_mailbox_id, state, attempts, not_before, last_error…)`: queue for marking and moving on the server. Rules in [ADR 0019](adr/0019-server-actions.md).

## Schema v14 (Phase 4, migration `0014_archive_flags.sql`)
- `conversations.archived_through`: archived up to that date; newer activity brings the conversation back. It only affects the general list and the unread count.
- `mailboxes.modseq`: last `HIGHESTMODSEQ` read, to fetch only the flags that changed.

## Schema v15 (Phase 4, migration `0015_retention.sql`)
- `mail_accounts.retention_days` (`NULL` = keep on the server), `retention_since`, `retention_checked_at`, `retention_error`.
- `message_locations.retired_at` and `pop3_messages.retired_at`: left the server through the policy. The message stays in the folder for filters and search.
- `retention_removals`: authorization and result of each removal (`running`, `done`, `kept`, `uncertain`), without content. Rules in [ADR 0022](adr/0022-retention-policy.md).

## Schema v16 (Phase 4, migration `0016_folder_roles.sql`)
- `mailboxes.user_role`: folder chosen by the user as Trash or Archive; it only applies where the server does not say. Code that acts reads `role`, restored on every listing.
- `conversations.hidden` is a mask: 1 = only Spam or Trash; 2 = account left out of the list; 0 = visible. See [ADR 0025](adr/0025-stored-accounts-and-chosen-folders.md).

## Schema v17 (Phase 4, migration `0017_stars_pop3_counter.sql`)
- `server_actions.op` also accepts `star`, `unstar` and moving to a chosen folder.
- `pop3_messages.seen`: read or unread, local only, because POP3 has no flags.
- `calendar_parts` stores proposals for another time (`counter`, `counter_start`, `counter_all_day`).

## Schema v18 (Phase 5, migration `0018_sync.sql`)
- `folders.sync_id`: folder identity, the same on all devices.
- `sync_state` (one row), `sync_registers(type, entity, version, payload, applied)`, `sync_outbox` and `sync_cursors`. Rules in [ADR 0026](adr/0026-device-sync.md).

## Target schema (Phases 2–5, proposal)
identities, account_capabilities, folders, folder_mappings, conversations, conversation_folders, conversation_members, messages (hash, eml_relative_path, size, availability, flags), message_locations (mailbox, uidvalidity, uid, flags, provider ids), message_recipients, attachments, contacts, tags, notes, drafts, sync_state, operation_queue, outgoing_queue, storage_journal, devices, sync_events, sync_cursors, sync_conflicts, tombstones, backup_jobs, backup_objects, backup_manifests, settings, messages_fts. Invites: done in schema v9.

Rebuilding the index from the `.eml` files and restoring through the SQLite Backup API: Phase 1/4.
