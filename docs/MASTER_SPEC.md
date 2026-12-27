<a href="MASTER_SPEC.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/MASTER_SPEC.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# MailFlow: master prompt for Claude Code

> This is a translation. The [Portuguese original](pt-BR/MASTER_SPEC.md) is the authoritative text.

**Version:** 1.0 · Product, architecture and execution specification  
**Platforms:** Windows and Linux at first; Android at a later stage  
**Initial language:** Brazilian Portuguese (pt-BR), prepared for internationalization

---

## 1. Main instruction to Claude

Act as a senior software architect, Rust engineer, and specialist in desktop/mobile applications, email protocols, security, UX/UI, databases, distributed synchronization and quality.

Your mission is to **plan, start and develop MailFlow**, an original email client that is extremely lightweight, conversation-oriented and local-first. The experience must be as natural as chatting in a modern messenger, without losing compatibility with conventional email.

I do not want a copy of Thunderbird, Outlook, Teams or WhatsApp. Use the idea of conversations as an interaction reference, creating your own visual identity, navigation, components and language.

Before changing any code:
1. Inspect the working folder, environment, dependencies, tools and existing files; preserve the work already done.
2. Read the project instructions (CLAUDE.md, AGENTS.md, documentation and compatible skills, when they exist). If there are reference screenshots, examine them; they serve as visual direction, not for copying third-party interfaces.
3. Identify risks, pending decisions and incompatibilities. Consult the current official documentation of Tauri, Svelte, Rust, IMAP/POP3/SMTP, SQLite, OAuth, Google Drive and Android before deciding version-dependent details.
4. Create initial documentation and a backlog by phases.
5. Build the performance proof of concept (Phase 0). Then start the MVP based on the results and the priorities defined in this document.
6. Deliver functional, testable and executable code in each increment; do not use simulated data to claim real integrations.
7. Do not make destructive implementations on real accounts, do not delete emails, do not request or write secrets in the code, and do not publish anything without authorization.
8. If a decision blocks development (e.g. choice of the OAuth provider, unavailable platform or compromised budget), explain the options and ask for an objective decision. For reversible choices, adopt the simplest alternative, record the hypothesis and proceed.

The project must not depend on a server of its own to work. Avoid unnecessary complexity and distributed architecture in the client. Do not implement the whole scope at once. The delivery sequence is part of the requirement.

## 2. Product vision

**Official name:** MailFlow (not FlowMail or MailTalk).  
**Positioning:** Your emails. Your conversations. Your data.

- Turn received and sent emails into a timeline of messages in context.
- Preserve the classic email features inside the conversations, without reproducing traditional navigation.
- Offer multiple accounts, user-created folders, search, offline organization and optional sync.
- Keep received and sent emails in original `.eml` files, accessible independently of the application.
- Allow IMAP or POP3 configuration, with explicit server retention policies.
- Allow backup and sync with Google Drive, without requiring Google Drive Desktop to be installed.
- Support light, dark and automatic themes.
- Prepare the architecture for continuity between Windows, Linux and Android.
- Prioritize speed, privacy, portability, accessibility and memory use comparable to or lower than Thunderbird.

**MVP non-goals:** full calendar, meetings, proprietary chat, real-time collaboration, local AI, MailFlow Cloud server, iOS, extensive enterprise automations, Teams integration. These capabilities can be studied later, without bloating the core.

## 3. Proposed architecture and stack

| Layer | Technology / decision |
|---|---|
| Application | Tauri 2; desktop first |
| Shared core | Rust, independent of the Tauri layer |
| Frontend | Svelte 5 + TypeScript + Vite |
| Styling | Native CSS + design tokens; Tailwind optional if justifiable |
| Local database | SQLite + FTS5, versioned migrations |
| Original source of content | Individual .eml files in the filesystem |
| Internal communication | Tauri IPC: typed commands, compact events |
| Concurrency | Tokio, asynchronous operations, bounded queues, cancellation |
| Network and protocols | IMAP, POP3, SMTP, TLS; per-provider adapters |
| Authentication | OAuth 2.0 when required; credentials in the OS vault |
| Backup / sync | Google Drive API adapter; independent local storage |
| Mobile | Tauri Android with a shared Rust core; validate plugins and native Android integrations |
| Distribution | Windows/Linux installers; portable Windows and a portable Linux alternative when feasible |

Tauri uses the system's WebViews; do not confuse executable size with total memory. The 150 MB target is not guaranteed by the choice of framework. If the proof of concept fails persistently, compare a native solution (Qt/C++ or Slint/Rust, considering licenses and effort) and present a decision before consolidating the UI. Do not go back to Electron automatically.

Forbidden in the default runtime: unnecessary local HTTP server, Docker, Redis, auxiliary Node.js, auxiliary Python, resident processes without purpose, WebGL and continuous animations. Node may be used in the build environment.

Architecture: **modular monolith, local-first, offline-first, event-driven**. The UI consumes paginated DTOs; it does not directly manipulate the database, credentials or protocols. Dependencies point to the domain through traits; adapters implement infrastructure. Do not create a crate for every file: separate responsibilities according to real complexity, keeping testable boundaries.

Candidate libraries (validate versions, maintenance, licenses, vulnerabilities, size and Android support): tokio, async-imap or a maintained alternative, lettre, mail-parser, mail-builder, rusqlite or a suitable SQLite alternative, rustls, serde, reqwest, oauth2, keyring, ammonia, uuid, sha2, tracing, a Svelte virtualization library and lightweight icons. POP3 must have a tested adapter; if there is no suitable library, plan an implementation based on the protocol and rigorous tests. Do not choose an abandoned crate for convenience. Check feature flags and transitive dependencies.

### 3.1 Layer flow

```mermaid
flowchart TD
    UI["Svelte: desktop / mobile"] --> IPC["Tauri IPC / native bridge"]
    IPC --> APP["Application services"]
    APP --> DOMAIN["Rust core: domain and contracts"]
    APP --> MAIL["Mail Engine / Provider sync"]
    APP --> THREAD["Thread Engine"]
    APP --> STOR["Storage Engine"]
    APP --> BACK["Backup Engine"]
    APP --> SYNC["Device Sync Engine"]
    MAIL --> SERV["IMAP / POP3 / SMTP"]
    STOR --> DB["SQLite + FTS5"]
    STOR --> EML["EML files"]
    BACK --> EML
    BACK --> DR["Google Drive (backup)"]
    SYNC --> DB
    SYNC --> DR2["Google Drive (sync)"]
```

Each device has an independent local database. No device may directly access another's SQLite database.

### 3.2 Initial repository organization

```text
MailFlow/
  apps/
    desktop/
      src/
        components/
        features/
          conversations/
          composer/
          accounts/
          folders/
          search/
          settings/
          backup/
          sync/
        stores/
        services/
        styles/
      src-tauri/
    mobile/                # later stage; do not block the MVP
  crates/
    mailflow-core/         # entities, use cases, contracts, errors
    mailflow-mail/         # IMAP, POP3, SMTP, MIME, authentication
    mailflow-storage/      # EML, SQLite, migrations, recovery
    mailflow-threading/    # grouping, conversation projections
    mailflow-search/       # indexing and querying
    mailflow-sync/         # sync between devices
    mailflow-backup/       # backup, manifests, restore
    mailflow-security/     # secrets, HTML policy, encryption
  packages/
    ui/
    design-system/
    contracts/
  tests/
    fixtures/
    integration/
    security/
    performance/
    e2e/
  benchmarks/
  docs/
    adr/
  scripts/
  Cargo.toml
  package.json
  README.md
  CLAUDE.md
```

Organize as a Cargo workspace and a frontend workspace. The paths are an initial proposal; document changes. Platform APIs (filesystem, vault, notifications, lifecycle) must be encapsulated so as not to tie the core to the desktop.

## 4. UX/UI: conversational experience

### 4.1 Desktop layout

Build an original interface, a balanced Spatial UI, with discreet panels, system typography, soft borders, smart use of space and purple as the initial accent.

```text
┌───────────────────────────────────────────────────────────────────────────────┐
│ MailFlow      Search people, conversations and messages     Account ⚙  ─ □ × │
├──────────────────┬──────────────────────────┬─────────────────────────────────┤
│ + New message    │ Conversations  [Filters] │ Intelix Project       ⋯         │
│                  │                          │ 3 participants                  │
│ Conversations    │ ● Intelix Project  10:32 │ ─────────────────────────────── │
│ Contacts         │   Here is the docum...   │       Today                     │
│                  │                          │                                 │
│ FOLDERS      +   │   Sales            09:25 │ Customer · 09:15                │
│ Projects         │   Revised proposal       │ [We need the integration...]    │
│   Intelix        │                          │                                 │
│ Customers        │   Finance      Yesterday │                     You · 09:32 │
│ Finance          │   Closing                │      [Let's look at the API.]   │
│ Personal         │                          │                                 │
│                  │                          │ Customer · 10:32                │
│                  │                          │ [Here is the documentation.]    │
│                  │                          │ [PDF  Documentation.pdf  ↓]     │
│ Settings ⚙       │                          │ ┌─────────────────────────────┐ │
│ Sync ●           │                          │ │ Reply...          📎   Send │ │
│                  │                          │ └─────────────────────────────┘ │
└──────────────────┴──────────────────────────┴─────────────────────────────────┘
```

Side and list panels resizable/collapsible, optional conversation context on the right (participants, files and information). Do not open a WebView or window for each message. Prioritize reading and composing.

**Non-negotiable UX rule:** do not show Sent, Archived, Starred, Unread, Important, Inbox, Spam, Trash or other classic mailboxes as fixed side navigation. The side menu contains Conversations, Contacts, custom folders and Settings/Accounts; it may include a discreet sync indicator. Classic actions and states remain available in contextual filters, search, menus and advanced account management. The user must be able to recover archived items, check spam/trash and undo actions without turning the main navigation into a conventional client.

### 4.2 Conversation list and organization

- Show conversation subject/title, avatar/initials, sender or participants, last message, time, unread count and useful indicators.
- Unified conversations, with a selector for all accounts or a specific account; never mix data/identities incorrectly.
- Sorting by recent activity, quick filters in the list (not in the side menu), global search and scope by folder.
- Keyboard navigation, virtualized scrolling, multiple selection, context menu, empty states, connection error and non-blocking loading.
- Custom folders/subfolders: create, rename, reorganize, delete with confirmation when necessary; drag a conversation to a folder, provide a keyboard/menu alternative and an undo option.
- Distinguish local/logical folders (which can gather accounts without moving emails on the server) from synced IMAP folders (real changes on the server). Do not move messages between accounts silently. When moving a conversation with messages spread across folders, define the scope and show a preview of the effects.
- Allow pinning a conversation, marking for follow-up, marking read/unread, archiving, deleting and restoring through contextual actions.
- Keep access to drafts and the outbox without creating a side menu of classic mailboxes.

### 4.3 Timeline

- Received messages aligned to the left and sent ones to the right, with date separators, sender, time, sending state and account indication.
- Show attachments as small cards with name, size, type, download, export and safe opening.
- Message actions: reply, reply to all, forward, copy text/link, mark read/unread, view headers, view original, export .eml and delete.
- Conversation actions: move, archive, categorize, mark, participants, search inside and view attachments.
- Collapse quote blocks and repeated signatures only in the presentation. Never delete information from the .eml; offer expansion and the sanitized original.
- Grouping of consecutive messages when useful, without hiding differences in participants or recipients.
- Old messages paginated; preserve the scroll anchor when loading history. Do not pre-render hundreds of HTML emails.

### 4.4 Composer

- Reply inline, similar to a messenger, without requiring a modal to be opened.
- New conversation: choose account/sender, recipients (To/CC/BCC), subject, text, attachments and signature.
- Allow headers and formatting tools to be expanded progressively; a lightweight editor that generates plain text and sanitized HTML when necessary.
- Explicit/configurable send shortcuts; Enter for a new line by default, to reduce accidental sends.
- Autosave of drafts to disk; persistent offline send queue; sending/sent/failed/uncertain state; cancel or edit before transmission when feasible.
- SMTP does not guarantee delivery to the recipient. Do not show delivery/read receipts that do not exist. On an ambiguous failure after SMTP DATA, do not resend automatically without a reconciliation strategy/user decision.
- Confirmation if a mentioned attachment is missing, for an external recipient or another configured rule; do not promise infallible detection.

### 4.5 Themes and Design System

Light, dark and automatic theme (following the OS), real-time update, preference persisted locally and optionally synced. Do not duplicate the interface. Use semantic CSS custom properties.

| Token | Dark | Light |
|---|---|---|
| background | #111119 | #F1F3F8 |
| surface | #191923 | #FFFFFF |
| message-received | #292936 | #F0F1F5 |
| message-sent / initial accent | #8054DC | #8054DC |
| text-primary | #F4F4F8 | #20212B |
| text-secondary | #A0A0B2 | #646575 |
| border | #2C2C38 | #E1E3EB |

Validate WCAG AA contrast for text, focus and controls; adjust accent variants if necessary, including custom colors. Do not use color alone to convey state. Native font, support for DPI scaling, zoom, reduced motion and keyboard navigation. Offer compact/normal/comfortable density, font size, animations and customizable accent. Short CSS transitions through transform/opacity; transparency/blur off by default. Email HTML has three modes: conversational, adapted when safe/readable, and isolated view of the original formatting. Do not change the EML.

### 4.6 Settings

- Accounts and identities: add, edit, disable, test connection, discover parameters when feasible, signature, protocol, SMTP, OAuth, certificates, retention policy.
- Appearance: light/dark/system modes, density, font, color, motion.
- Storage: path, space used, export, cache, migration.
- Backup: local destination/Google Drive, frequency, scope, encryption, history, verification, restore.
- Devices and sync: mode, device list, state, last sync, revoke device, conflicts, bandwidth limit.
- Privacy and security: external content, links, logs, notifications.
- Diagnostics: version, memory, pending operations, diagnostics export with removal of secrets/personal data.

### 4.7 Onboarding and Android

Desktop: set up the first account, import EML/MBOX/Thunderbird, restore a local or Drive backup. Android: its own single-screen layout with the conversation, back navigation, a collapsible menu for folders, touch actions, keyboard and native sharing; equivalent themes. Do not simply shrink the three desktop panels. Prepare shareable components and tokens; implement Android in a later phase.

## 5. Mail Engine: protocols and accounts

Implement independent accounts with a stable identity that can be shared between devices, and senders and aliases explicitly configured. Do not use the typed address as the only universal key of an account.

### IMAP
- List folders, discover special folders, sync headers, full bodies, flags, changes, deletions and sent messages according to capabilities.
- Use the UID associated with the folder and UIDVALIDITY; handle reset/reindexing. An isolated UID does not identify messages globally.
- IMAP IDLE when supported, reconnection, keepalive and polling with backoff as a fallback. CONDSTORE/QRESYNC, MOVE, UIDPLUS, SPECIAL-USE when advertised and tested; define a safe fallback.
- Manage concurrency and operations per account; do not monopolize the IDLE connection for incompatible tasks.
- SMTP for sending; after sending, persist the EML and sync a copy to the sent folder when necessary. Check the provider's behavior to avoid a duplicate APPEND.
- Standard IMAP keeps messages on the server. Local-only archive mode is an advanced and explicit option, with safety controls and without confusing remote deletion with local deletion.
- Gmail can have multiple labels/locations for the same message. Do not replicate physical content just because of multiple locations. Handle the provider's archive/trash semantics.

### POP3
- Receive complete messages; use UIDL when available for incremental downloads and reconciliation.
- Policies: keep a copy on the server (default), delete after N days, or local only with removal after persistence and protection.
- POP3 does not sync flags/email folders, nor sent messages. SMTP is separate.
- POP3 deletion through DELE/QUIT according to the protocol; handle disconnection, aborted session and uncertain state. If UIDL is not reliable/available, restrict automatic deletion and explain the limitations.
- With several devices, define a primary receiving device per account in the MVP. The others consume messages through sync, and can send through authenticated SMTP. Changing the primary must be explicit, with prevention of double deletion. If the primary is off, new POP3 emails may not appear until it returns; explain this in the UI. Do not simulate instant sync.

### Transport security and resilience
- TLS with normal certificate validation, without silent fallback to plaintext and without accepting an invalid certificate by default.
- OAuth 2.0 with authentication in the external browser and PKCE/state where applicable; requirements vary by provider and platform. Gmail/Microsoft: validate permissions, scopes, approval and possible verification requirements before offering real support. Do not capture credentials in a login WebView.
- SMTP, IMAP and POP configurable; optional discovery through supported mechanisms and hostname/port confirmation.
- Typed and friendly errors; retries with jitter/backoff; timeouts, concurrency limits and offline state. Cancel long tasks safely.
- Do not expose passwords, tokens, bodies, sensitive subjects or recipients in normal logs.

## 6. Thread Engine: conversation semantics

Group emails by thread respecting:
1. Provider thread IDs, when available and within the scope of the account.
2. Message-ID, In-Reply-To and References, careful normalization and handling of missing/duplicated/malformed headers.
3. Normalized subject and participants as a conservative heuristic suggestion, with a time window and rules to avoid joining unrelated generic subjects.

Keep a stable, syncable internal ID for conversations; do not derive it from a mutable title. Support references that arrive out of order, branched threads, partial deletion, reindexing and manual join/split operations with a record. Do not leak messages between accounts because of equal Message-IDs. Allow an aggregated view of accounts without losing the origin of the message and the reply identity.

Each message keeps its envelope, headers and original file. Build replies with appropriate In-Reply-To/References and correct recipients. Simplified quotes in the timeline do not mean that the SMTP reply has to discard necessary context.

Create tests with anonymized real messages or synthetic fixtures: chained replies, forwards, encodings, multilingual subjects, nonexistent IDs, inline attachments, MIME calendars and multiple locations.

## 7. Storage Engine: EML as the original source

**Central requirement:** received and sent messages must be preserved as complete .eml files, with headers, body and MIME parts/attachments, in an interoperable format (RFC 5322/MIME). The user can copy the files for backup and open them with another client.

- On desktop, by default store complete EML files of the synced messages according to the account policy. For a very long initial sync, use a download queue with explicit progress; do not declare the message fully stored while only the header exists.
- On Android, download the complete EML on demand according to the offline policy; history may exist as metadata until download. Do not call a partial preview a complete EML.
- For sent messages, persist the final bytes built and transmitted, preserving the necessary local metadata (including BCC without exposing it to the recipients). Reconcile the server's sent version if it exists; avoid reserialization that alters a received original.
- Use safe IDs as file names, not subject, sender or paths supplied by the content. Separate by account and year/month, with the possibility of additional sharding for huge directories. Do not physically separate received/sent; keep that characteristic in metadata.
- Streaming write to a temporary file on the same partition, size/sha-256 computed by blocks, flush/fsync when necessary, atomic publication and durability according to the OS, state record in the database and reconciliation of orphans after a crash. Do not claim a single atomic transaction between the filesystem and SQLite; implement a journal/outbox and tested recovery.
- .eml files are immutable after being persisted. Reprocess metadata, do not change bytes. Do not rely on Message-ID alone as a deduplicator; content hash by scope/account and server locations.
- Do not store large binaries/attachment BLOBs in SQLite. Extract attachments on demand to a limited cache, clean up safely, avoid unnecessary physical duplication.

### 7.1 Directories and portable mode

```text
MailFlow/
  MailFlow.exe
  data/
    database/
      mailflow.sqlite3
    accounts/
      <account-uuid>/
        messages/
          2026/
            12/
              <message-uuid>.eml
        drafts/
        metadata/
    cache/
      attachments/
      thumbnails/
      avatars/
    metadata/
    backups/
    config/
    logs/
```

Allow storage next to the installation/executable (`MailFlow/data`) in portable mode, or in an installation folder chosen by the user if writable. In a conventional installation, do not write to Program Files or /usr without permissions; use per-user directories (Windows: LOCALAPPDATA; Linux: XDG_DATA_HOME or ~/.local/share/mailflow). Explicit option to choose a data folder on a local disk. Android: private app storage and export through the Storage Access Framework/native integration, according to the available APIs.

Detect permissions and free space; offer safe migration of the directory (pause operations, copy, verify, switch the reference, keep the origin until confirmation). Updating, uninstalling and reinstalling must not delete data without explicit authorization. Portable does not mean portable credentials: require new authentication if the vault is not transferable. Define instance/profile locking and do not support an active SQLite in folders synced by third parties, on a network or on removable media without specific validation.

Export: message, conversation, folder or all accounts, .eml keeping the bytes, with a manifest option. Non-destructive EML/MBOX/Thunderbird import. Detect repetition, show a summary, preserve origin and dates.

## 8. SQLite + FTS5

The database works as an index, projections, configuration and MailFlow metadata; prefer the normalized text needed for search, do not duplicate all the HTML. Use WAL on a supported local disk, foreign keys, indexes, short transactions, a single writer or a tested concurrency strategy, busy timeout, migrations and consistent backup with the SQLite Backup API or an equivalent mechanism.

Initial model:
- accounts, identities, account_capabilities
- folders, folder_mappings, conversations, conversation_folders, conversation_members
- messages (id, account_id, message_id_header, conversation_id, hash, eml_relative_path, size, availability, dates, flags)
- message_locations (account, mailbox, uidvalidity, uid, flags, provider identifiers)
- message_recipients, message_headers/index metadata, attachments
- contacts, tags, conversation_tags, notes, drafts
- sync_state (IMAP/POP3), operation_queue, outgoing_queue
- devices, sync_events, sync_cursors, sync_conflicts, tombstones
- backup_jobs, backup_objects, backup_manifests, settings
- messages_fts (FTS5; index subject, senders and extracted text according to availability)

Document the schema and constraints; define indexes by real queries, relations and deletion policy. Paginate by cursor and load minimal DTOs. Do not send all headers or bodies to the UI. Recover the index from the EML and restore local folders, notes and preferences from versioned metadata/manifests; if metadata is missing, explain what cannot be rebuilt automatically. Do not copy an open SQLite/WAL naively. Check integrity and schema compatibility during restore.

## 9. Retention policy and loss prevention

Configuration per account:
- Keep a copy on the server (safe default).
- Remove after a configurable period.
- Keep exclusively local (advanced mode with explicit confirmation and warning).

If Drive backup is enabled and there is a removal policy, **require a verified backup before deleting** by default. If storage fails, the disk fills up, the EML is incomplete, the hash does not match, the backup is unavailable, the quota is exceeded, the token expires or the state is uncertain, keep the remote message and reschedule. For local mode without backup, require explicit consent and a persistent risk alert; never enable it automatically. Protect the remote copy until durable local persistence and the configured conditions are confirmed.

```mermaid
flowchart TD
    A["Receive complete message"] --> B["Save EML and verify local integrity"]
    B --> C["Record transaction / persisted state"]
    C --> D{"Policy allows removal?"}
    D -->|No| K["Keep on the server"]
    D -->|Yes| E{"Backup required?"}
    E -->|Yes| F["Publish backup and manifests"]
    F --> G{"Verified and recoverable?"}
    G -->|No| K
    G -->|Yes| H["Record removal authorization"]
    E -->|No, explicit consent| H
    H --> I["Delete the exact target according to the protocol"]
    I --> J["Reconcile confirmation / uncertain state"]
```

IMAP: make sure that UIDVALIDITY/UID are still valid; delete only the desired target; do not use a sweeping EXPUNGE if it could delete messages from other operations. If there is no safe way, block automatic removal. Do not confuse a local archiving policy with the intent to delete history. POP3: DELE and QUIT; confirm/reconcile. Idempotent operations, auditable without revealing content; no destructive tests against personal accounts.

## 10. Backup Engine: local and Google Drive

Backup is historical recovery; **it is not the same as sync**. Implement independent modules and structures. Adapters with a generic contract for future OneDrive, S3/MinIO, WebDAV and NAS options.

### Google Drive
- Direct integration with the official API, without Google Drive Desktop, without a mandatory service of our own; desktop/mobile OAuth, minimum necessary scope (evaluate an app-created folder and drive.file; explain restrictions and check consent/production requirements).
- Do not share third-party tokens between devices. Keys/refresh tokens in the OS vault.
- Allow enabling/disabling per account; choosing a destination supported by the authorization; manual and periodic backup; scope of messages, metadata, settings and already embedded attachments.
- Individual .eml files for export/direct access (if the user chooses no encryption and accepts exposure); incremental backup by compressed and encrypted objects/batches as the recommended default. Do not duplicate attachments already inside the EML.
- Versioned manifest containing hashes, sizes, object IDs, account, dates, format version, identified key/algorithm (without the secret) and snapshot dependencies. Publish the manifest only after the objects are present/validated. A retention policy cannot remove objects referenced by preserved backups.
- Streaming upload, resumable upload where supported, connection/bandwidth limits, retry/backoff for quotas, cancellation and resumption. Google Drive allows repeated names; use IDs and content identifiers, do not trust names/folder as uniqueness.
- Local SHA-256 + validation of the remote copy with the provider's mechanisms when available; if it does not supply a reliable checksum, validate by reading back. With encryption, check the stored object and the authentication/integrity of the restored plaintext. Periodic restore test.
- Authenticated client-side encryption, audited libraries, key management/rotation, recovery through the user's own secret and recovery confirmation before allowing remote removal. Never invent a cryptographic algorithm; do not store the key together with the encrypted files, passwords or tokens inside the backup. Document the consequence of losing the key. Open and documented format, with a planned recovery/export tool.
- Configurable and protected retention; a backup is deleted only by an audited action/policy. Synced deletion of an email does not immediately delete historical backups.

```text
Google Drive / MailFlow/
  backups/
    <profile-id>/
      objects/
      manifests/
      snapshots/
  sync/
    <profile-id>/
      accounts/
      objects/
      events/
        <device-id>/
      snapshots/
      devices/
```

It is a logical structure, which can be adjusted to API restrictions. Separate backup and sync even when they share the upload mechanism. Do not use Drive as an SQL database or a mounted filesystem for access to the DB.

### Restore
Selective or complete restore in a staging area; check version, size, manifests, hashes, keys and space; reindex, restore metadata and keep the previous profile until confirmation. Forbid path traversal, uncontrolled expansion, unexpected executable files and unsafe overwrites. Require accounts to be authenticated again when necessary. Restore data between Windows and Linux and, where applicable, Android. Tests include an interrupted backup, missing manifest, corruption, incorrect key, quota failure and lost device recovery.

## 11. Device Sync Engine: Windows, Linux and Android

### 11.1 Modes

| Mode | Source of messages | MailFlow organization |
|---|---|---|
| Local without sync | Provider + local EML | Local SQLite |
| Traditional IMAP | IMAP server as the authority for the provider's messages/flags/folders | Local |
| IMAP + Drive metadata | IMAP for messages still on the server | Drive sync for local folders, notes, specific state |
| Full Drive sync | Provider + EML objects on Drive for local/removed messages and sent ones when necessary | Drive sync |
| Optional future cloud | Sync service defined later | Real-time events |

When an account keeps IMAP on the server, the devices connect directly to the provider; do not duplicate all EML files in the sync channel just to reproduce IMAP. Backup remains optional/independent. For POP3/local-only, the cloud is the remote source of the messages that have already been removed from the server, while the core keeps a local copy. Require verifiable protection and sync publication before removal when full sync is enabled.

Each device has an ID, linked profile, database, its own credentials, last checkpoint, persistent queue and cache policy. Android can read metadata and load messages on demand, without downloading tens of GB of history.

### 11.2 Sync protocol

Do not sync the SQLite file, WAL or live directory. Use immutable EML objects, consistent metadata snapshots and **immutable action events** in batches per device.

Envelope example (illustrative, version the final contract):
```json
{
  "schema_version": 1,
  "event_id": "019c7f81-a901-7000-8000-000000000001",
  "device_id": "windows-001",
  "device_sequence": 42,
  "profile_id": "profile-uuid",
  "account_id": "account-uuid",
  "event_type": "conversation.folder.changed",
  "entity_id": "conversation-uuid",
  "logical_clock": 121,
  "occurred_at": "2026-12-17T22:45:00Z",
  "payload": {
    "folder_id": "folder-uuid"
  }
}
```

Events: message.received/sent/read/deleted, conversation.folder.changed/status.changed/note.updated/thread.merge/thread.split, folder.created/renamed/deleted, draft.updated, contact.updated, settings.updated. Do not sync logs, tokens or strictly local preferences. Stable IDs and profile/account scope. Message events reference an object published/verified before the event; out-of-order arrival must generate a pending item, not corruption.

- Outbox persisted in the transaction of the local changes; idempotent upload, per-device cursor, replay, validation and deduplication. Do not use only a timestamp for uniqueness/ordering. Logical clock + per-device sequence, deterministic tie-break and per-entity policy. Persist changes and cursor in the same transaction.
- Use the Drive changes API if supported and suitable for the scope, incremental polling/backoff; handle an invalid cursor and re-bootstrap. Do not depend on atomic file creation by name, nonexistent distributed locks or instantaneous consistent reads.
- Define authority per field: the server for IMAP flags/locations when connected, MailFlow for logical folders/notes, the device for cache/local preferences. Avoid loops between server, events and remote actions.
- Conflicts: last logical operation for simple states; tags/folders with explicit set or single-folder semantics; notes/drafts with concurrent versions preserved and visible resolution; destructive operations with a tombstone and scope confirmation. Do not resurrect items deleted by late events. Do not delete tombstones/snapshots without a policy that considers old offline devices and re-bootstrap.
- Do not promise exactly-once on the network; obtain an idempotent effect at the receiver. Do not trigger SMTP merely on receiving a sent-message event. If devices edit the same draft, avoid duplicate sending and ask for conflict confirmation.
- Deletions: distinguish clearing the cache, removing from the device, taking out of the folder, archiving locally, deleting from the server and deleting on all devices. The historical backup does not take part in automatic propagation.
- Link a device through Google's own authentication and profile confirmation; optional pairing QR code with a temporary secret, authentication and expiration. Do not put passwords, refresh tokens, open keys or sensitive data in a QR code. Revoke a session/device and state that revocation does not delete copies already downloaded; consider key rotation.
- Content sync depends on quota, network and authentication. Sync through Drive is eventual, not a promise of real time. State/progress and conflicts must appear in the settings.

### 11.3 Android

- Shared Rust core. Native adapters as needed: private storage/SAF, Android Keystore, OAuth redirect, background task, notifications, sharing and lifecycle.
- Validate Tauri compatibility of plugins/targets; do not require a desktop library to work on Android without adaptation.
- Use Android-compatible background tasks (e.g. WorkManager) and battery policies; intervals are preferences, not guarantees. Sync in the foreground and a manual refresh button. Avoid a constant foreground service, wake locks and aggressive polling. Instant push notifications without a backend are not guaranteed.
- Wi-Fi for large transfers, limits on mobile networks, offline history chosen by the user, cache cleanup without remote loss, attachments on demand.
- If the EML contains attachments, do not promise separate download of parts of a single Drive object without a suitable range/index/object mechanism. In the MVP, download the whole EML to view the full content and make the size clear; IMAP can fetch parts selectively when supported.
- For POP3, the primary desktop device may be off; messages already published remain on Drive, new messages depend on being received by the primary. Evaluate promoting Android or an optional service in a future phase.
- Configure SMTP independently on Android. Sent messages published in the sync when enabled; preserve a verified copy on the originating device until upload.

## 12. Security and privacy (mandatory)

Prepare a threat model and review each boundary: EML file, HTML, attachments, URLs, IPC, database, OAuth, Drive, restore, updates.
- Content coming from email is never trusted code. Sanitize HTML, remove JavaScript, active forms, iframes/objects/plugins, handlers, dangerous URLs, CSS that exports data, unauthorized navigation and external resources.
- Original view means safe visual fidelity, not running HTML without sanitization. Display it in an isolated/sandboxed context without IPC capabilities, without access to local files or secrets and without a privileged origin; block scripts, navigation and remote resources. Validate the real behavior in WebView2 and WebKitGTK. Do not consider CSP or a sanitizer sufficient in isolation.
- Block tracking pixels and external images by default; explicit load confirmation; avoid automatic remote DNS/prefetch. Open external links through the system with protocol validation and risk warnings. Do not inject email strings as HTML in the UI.
- Attachments: sanitized names, controlled relative paths, no automatic execution; open externally only by user action; limit decompression bombs and giant content; downloads in staging.
- Minimal Tauri capabilities/allowlist, validated commands, events without secrets, restrictive CSP, devtools disabled in the release according to strategy. Do not expose privileged commands to isolated content.
- OS vault (Windows, Linux Secret Service and Android Keystore/own integration), safe fallback if the vault is unavailable (ask for unlock/authentication, never a plaintext password). Restricted local permissions. Backup encryption recommended by default, optional encryption of local storage without sacrificing the documented portability of the EML files. Explain the trade-off; plaintext EML requires OS protection.
- Validate DTOs, parameterized queries and size/resource limits. Errors do not leak sensitive content.
- Telemetry disabled by default. If added in the future, opt-in and without email data. Rotating logs with redaction.
- Signed builds/updates, origin verification, version control and rollback when supported. Audit dependencies with applicable tools; SBOM and licenses before distributing.
- Do not add AI to the core now. In a future phase, opt-in per feature/provider, consent before sending content and without resident clients or implicit training.

## 13. Performance: lightness as an architecture criterion

**Central target:** up to 150 MB of RAM in normal use on desktop, comparable to or lower than Thunderbird in equivalent conditions. Desired target 80–120 MB, not a guarantee. Measure the memory of all processes including WebView2/WebKitGTK, child processes and attributable overhead. Do not measure only the Rust executable. The normal target must be distinguished from stress/transient peaks; record the worst peak, duration and recovery. Do not hide an overrun.

| Desktop reference scenario | Proposed target |
|---|---|
| No accounts, at rest | ≤ 100 MB |
| 1 account, 1,000 emails | ≤ 120 MB |
| 3 accounts, 50,000 emails on disk | ≤ 150 MB in normal use |
| Conversation with 500 messages | ≤ 150 MB in normal use |
| Search over 100,000 indexed messages | ≤ 150 MB in normal use |
| Tray, without an active WebView when technically possible | ≤ 60 MB |
| CPU at rest after sync | 0–1% as a target, define normalization |
| Warm start to usable UI | < 2 seconds as a target |
| 24h run | No persistent growth; compare baseline after operations |
| Windows installer without embedded WebView2 | < 25 MB as a secondary goal |

Reproducible benchmark protocol:
- Release builds, real Windows and Linux, versions of the OS, WebView, hardware, RAM, dataset, accounts and conditions documented.
- Windows: account for associated processes, private working set and another useful documented metric; Linux: PSS/RSS according to availability, avoid double counting of shared memory; state which shared services were included. Compare equivalent metrics on the same OS.
- Measure cold/warm start, stabilized idle, scrolling, opening, search, HTML rendering, initial/incremental sync, large attachments, simultaneous backup, restore, tray, reconnection and a 24h test. Report median, p95, peak, CPU, I/O, disk and latency, with series when useful.
- Repeat scenarios with a deterministic synthetic dataset and compare Thunderbird with the same accounts/dataset, conditions and configuration. Do not claim numbers without running tests.
- Android: establish a separate budget after the prototype (RAM, battery, data, disk, opening time); do not apply desktop numbers automatically.

Techniques:
- Virtualization of the lists and timeline; start with the last 20 messages, small prefetch; paginate by cursor.
- Render simplified text; original HTML only on request, with a reusable view; release resources on exit.
- No large body/attachment in the global store. Limits on buffers/queues and LRU caches by total bytes, not just count. Streaming for parsing/writing/backup/hash/extraction when the library supports it; impose limits and measure when it does not.
- Incremental sync, connections limited per account and globally; backpressure, scheduling of indexing and backup for idle time when possible; configurable concurrency.
- Avoid indiscriminate images, large thumbnails, expensive visual effects, multiple WebViews and global re-rendering. Do not send base64 files through the IPC.
- System tray: when supported, destroy/recreate the UI to free memory while keeping the sync/notification core; measure the real release. Offer to quit completely and do not start with the OS by default without a choice.
- Indexed SQLite queries, tuned cache, small transactions and EXPLAIN QUERY PLAN for critical points; without loading the whole index into RAM.
- Measure before/after each significant dependency and establish a budget per module.

If the proof of concept exceeds 150 MB at rest/total normal use, identify the cause, reduce UI/dependencies, measure again; if it persists, record an ADR comparing native alternatives. Do not declare a target met without evidence, nor cut essential security features to save RAM.

## 14. Application contracts

Define typed commands, versionable DTOs and compact events. Proposal:
- accounts_list/create/update/test/disable/remove; credentials through a dedicated flow.
- conversations_list(cursor, filter, account, folder), conversation_get, messages_page, message_preview, message_original_safe, message_export.
- composer_save_draft, send_message, retry_pending, cancel_pending, attachments_add/download/export.
- folders_list/create/rename/move/delete, conversation_move, mark_read, archive, delete, undo when feasible.
- search(query, scope, cursor), sync_status/start/pause, storage_status/migrate/export/import.
- backup_configure/run/status/verify/restore_preview/restore_confirm.
- devices_list/link/revoke, device_sync_configure, conflicts_list/resolve.
- settings_get/update, theme_changed, diagnostics_export.

Events: conversation_updated, message_persisted, send_status, operation_progress, sync_status, backup_status, auth_required, storage_warning, conflict_detected. Emit limited diffs/summaries, not complete content. Pagination and cancellation. Stable errors with a code, suggested action and correlation without secrets. Permissions validated in the backend, not only in the UI.

## 15. Tests, engineering and definition of done

- Rust, Svelte/TypeScript unit tests; property tests for threading/merge/idempotency when useful.
- Integration with test email servers and Drive mocks/proxies; varied MIME fixtures; real tests only with authorized test accounts. Do not use production.
- E2E: add account, send/receive, reply/forward, folder drag and drop, search, themes, attachments, export, backup/restore, offline and reconnection.
- Crash/fault injection at each EML/SQLite/upload/removal write point (kill, full disk, permission error, interrupted network, ambiguous SMTP, changing UIDVALIDITY, lost cursor, Drive quota, revoked token).
- Sync: 2–3 devices, concurrent events, duplicates, out of order, different clocks, offline devices, late deletion, primary POP3 account off, revocation, re-bootstrap.
- Security: XSS in email, dangerous links, IPC attempt from the content, tracking pixel, CSS exfiltration, attachments/path traversal, malicious MIME, tampered restore and decompression bomb.
- Accessibility: focus, tab, keyboard, contrast, enlarged text, screen reader, DPI, reduced motion; dark/light screenshots with error/loading/empty states and long conversations.
- CI: cargo fmt --check, clippy with agreed rules, cargo test, typecheck, lint, build, dependency/secret/license audit, smoke tests and release artifacts. Use runners per OS, without claiming that Linux validates Windows/Android. Do not require unavailable tools without documenting it.
- Record real results with logs/reports and artifacts; distinguish mock, integration, untested environment and blocker.
- Review small changes and coherent commits. Do not leave critical TODOs in production, hardcoded user data, placeholders presented as features or silent errors.

Minimum acceptance criteria for the desktop MVP:
1. Installs and opens on supported Windows and Linux, without a server of its own.
2. IMAP or POP3 and SMTP account configurable, secure authentication, real receiving/sending/replying/forwarding in a test environment.
3. Correct chronological conversations, conversational look, functional classic actions and **no classic mailboxes fixed in the sidebar**.
4. Local folders, management and drag/drop; clear distinction from IMAP folders.
5. Complete EML of received/sent messages locally; export, index recovery and retention policy tested without loss.
6. Light/dark/system mode and persistent preferences.
7. Local and Google Drive backup with verification and tested restore; separation of sync/backup.
8. FTS5 search and offline navigation, reliable queues.
9. Security demonstrated by the tests; data never deleted automatically without the conditions being met.
10. Benchmarks comparable to Thunderbird, 150 MB target validated or deviation explicitly documented and accepted before claiming performance.
11. Configurable and portable data path; updates preserve data.
12. Core and contracts prepared for Android/sync, without claiming that an Android app exists before the respective phase.

## 16. Incremental roadmap (execution order)

| Phase | Scope | Exit gate |
|---|---|---|
| 0: Feasibility | Setup, Tauri+Svelte, window/virtual panels with synthetic data, SQLite/FTS, Windows/Linux benchmark and a native alternative if necessary | Measurements and stack ADR; clear risks |
| 1: Foundation | Rust workspace, IPC, light/dark design system, navigation, config, vault, EML storage, migrations, tests | Navigable UI, durable files and tested isolation |
| 2: Mail Core | IMAP/POP3/SMTP, MIME, OAuth/credentials, incremental sync, recovery, send queue | Real test receiving/sending without known loss or duplication |
| 3: Conversations | Thread Engine, composer, attachments, replies, forwarding, search, folders, drag/drop, filters | Usable conversational experience with real test data |
| 4: Protection | Local/Drive backup, encryption, verification/restore, EML/MBOX/Thunderbird import, local-only retention | Restore proven and conditional removal tested; do not enable deletion before this gate |
| 5: Sync between devices | Event protocol, conflicts, snapshots, Drive sync, POP3 primary, test with 2 desktops | Eventual convergence, security and idempotency demonstrated |
| 6: Android | Mobile build, adaptive UI, background, vault, notifications, history on demand, linking | Windows/Linux ↔ Android test on IMAP and POP3/local-only |
| 7: Release | Signatures, installers, portable, updates, documentation, accessibility, final benchmarks | Validated build, report and list of limitations |
| Future | Optional/self-hosted MailFlow Cloud (Axum, PostgreSQL, S3/MinIO, WebSocket and FCM as needed), optional AI, iOS, new providers | Independent ADR and business decision |

Phases 1–4 make up the desktop MVP. Phase 5 must be tested on the desktop before moving on to Android. The Drive implementation can start with local backup and mocks, but only declare Drive support after a real integration. Define small milestones, dependencies, P0/P1/P2 priorities and relative estimates; avoid fictional schedules.

## 17. Documentation and mandatory deliverables

Create and maintain:
- README.md: purpose, stack, prerequisites and build/run/test instructions for Windows/Linux, Android when implemented.
- CLAUDE.md: permanent project rules, execution, quality, security, memory, EML, navigation and tests.
- docs/PRODUCT.md: PRD, personas/scenarios, requirements and non-goals.
- docs/ARCHITECTURE.md: layers, diagrams, contracts, boundaries.
- docs/UI_UX.md and docs/DESIGN_SYSTEM.md: flows, layout, states, tokens, accessibility.
- docs/STORAGE.md and docs/DATABASE.md: EML format, paths, schemas, indexes, recovery.
- docs/MAIL_PROTOCOLS.md: IMAP/POP3/SMTP, capabilities and policies.
- docs/BACKUP_RESTORE.md and docs/SYNC_PROTOCOL.md: formats, events, conflicts, encryption, version, recovery and limitations.
- docs/SECURITY.md: threat model, secrets, HTML/IPC, privacy and checklist.
- docs/PERFORMANCE.md: methodology, budgets, measurements, Thunderbird baseline and regressions.
- docs/TEST_PLAN.md: scenario matrix, fixtures, CI.
- docs/ROADMAP.md, docs/BACKLOG.md, docs/adr/, CHANGELOG.md.
- Executable scripts and tests, synthetic fixtures and migrations. Do not put secrets or personal emails in Git.
- Example configuration without credentials; .gitignore for data/, caches, targets/builds, tokens, dumps and backups.

Each ADR contains context, alternatives, decision, consequences, status and evidence. Documentation accompanies the code, without unnecessary duplication. Identify decisions not yet validated as proposals.

## 18. Expected first run of Claude

On receiving this prompt:

1. Analyze the environment and report what you can really run. Check Rust/Cargo, Node/pnpm or the chosen manager, OS-specific Tauri tools, WebView, compilers, SQLite and permissions. Do not install system dependencies or change global configuration without authorization when necessary.
2. Deliver an architectural summary, a short list of risks/decisions and a structured backlog, keeping MailFlow as the official name.
3. Record the decisions in the repository. Create the initial documentation and the minimum structure (not dozens of useless empty modules).
4. Implement Phase 0: a functional window with Svelte, a virtualized conversation list and a virtualized timeline, custom folders, appearance settings (light/dark/system), a deterministic synthetic SQLite/FTS5 database and minimal Rust commands/IPC. Simulate the UX without logins for now; clearly label the data as synthetic.
5. Add a benchmark script, run instructions per OS and capture the possible results. Do not invent Windows data if you are on Linux, nor Android if you have no SDK/emulator. Show peaks and child processes.
6. Run the tests, fix failures, record what is missing and present the exit gate: stack confirmed or decision pending.
7. Start the next phase only when the essential criteria of the proof of concept are met or I approve the exception. Propose the next concrete increment, with the planned files and tests.

Return format for each stage:
- Objective and scope accomplished.
- Changes and decisions (include relevant alternatives).
- Commands needed to run it.
- Tests executed and real result.
- Performance measurement (if applicable), limitations and risks.
- Acceptance criteria completed/pending.
- Next step.

**Permanent priorities:** do not lose emails, do not expose data, do not confuse backup with sync, do not reintroduce classic navigation, do not sacrifice lightness for visual effects, do not claim untested support or performance. Deliver an original, incrementally functional and easy to maintain product.

Start now with the inspection of the project and Phase 0.
