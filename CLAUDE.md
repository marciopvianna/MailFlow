<a href="CLAUDE.md"><img src="docs/images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="CLAUDE.pt-BR.md"><img src="docs/images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# MailFlow: permanent project rules

Official specification: [docs/MASTER_SPEC.md](docs/MASTER_SPEC.md). In case of conflict, the decisions recorded in [docs/adr/](docs/adr/) take precedence over the spec (e.g. ADR 0002 replaces the tokens of §4.5; ADR 0004 revises the calendar non-goal).

## Priorities (in this order)
1. Do not lose emails. No remote removal without the conditions of the retention policy (spec §9) met and tested.
2. Do not expose data: no secrets, bodies, subjects or recipients in logs, IPC events, commits or fixtures.
3. Do not confuse backup with sync (separate modules, formats and folders).
4. Do not reintroduce classic navigation: the sidebar contains **only** Conversations, Contacts, Calendar (.ics invites), custom folders and Settings/Accounts, plus a sync indicator. Inbox, Sent, Archived, Spam, Trash, Drafts, Outbox, Starred, Unread and Important live in filters, menus and search.
5. Lightness before visual effect. Target: ≤ 150 MB of total RAM (all processes, including the WebView) in normal use.
6. Do not claim support, integration or performance without an executed test. Always distinguish: measured, mock, not tested, blocked.

## Process
- Work by phases (docs/ROADMAP.md). **Do not start the next phase without a gate approved by the user.**
- Each delivery ends with: objective and scope; changes and decisions (with alternatives); commands; tests executed and real result; performance measurements, limitations and risks; criteria completed/pending; next step.
- Reversible decision: choose the simplest option, record the hypothesis and move on. Blocking decision: present options and ask for a decision.
- Architecture decisions become ADRs in `docs/adr/NNNN-title.md` (context, alternatives, decision, consequences, status, evidence).
- Documentation exists in English (default) and Portuguese (`docs/pt-BR/`). A change goes into both languages in the same commit; `node scripts/docs-idiomas.mjs` checks the pairs and the links.
- Consult current official documentation before version-dependent decisions (Tauri, Svelte, IMAP/POP3/SMTP, SQLite, OAuth, Google Drive, Android).
- Small, coherent commits; no critical TODO, placeholder sold as a feature or silent error.

## Stack (ADR 0001, status in the ADR itself)
- Tauri **2.x stable** (do not use 3.x alpha), Rust core independent of Tauri, Svelte 5 + TypeScript + Vite, native CSS with tokens, SQLite + FTS5 (rusqlite `bundled`).
- Forbidden at runtime: local HTTP server (single exception: the return of the Google OAuth sign-in on 127.0.0.1, only during sign-in; ADR 0021), Docker, Redis, auxiliary Node/Python, resident processes without purpose, WebGL, continuous animations. Node only in the build.
- Do not go back to Electron. If the memory target fails persistently, an ADR comparing Slint/Qt before consolidating the UI.

## Architecture
- Local-first modular monolith. The UI consumes DTOs paginated by cursor through typed commands; it never accesses the database, credentials or protocols.
- Crates in `crates/` only when there is a real responsibility (do not create an empty crate). Dependencies point to `mailflow-core` (traits); adapters implement infrastructure.
- Never send complete bodies, attachments or base64 through the IPC. Events are summaries/diffs.

## Storage and email
- Complete `.eml` files are the original source and **immutable** once persisted: reprocess metadata, never rewrite bytes.
- Writing: temporary file on the same partition → hash/size by blocks → fsync → atomic rename → database record; orphan recovery tested.
- File name = UUID; never a subject/sender/path coming from the content. No attachment BLOBs in SQLite.
- IMAP: identity = (account, mailbox, UIDVALIDITY, UID). No sweeping EXPUNGE. POP3: UIDL; no automatic deletion if UIDL is not reliable.
- SMTP does not guarantee delivery: never show a nonexistent receipt; an ambiguous failure after DATA is not resent automatically.
- .ics invites: only iTIP reading/response (REPLY). No CalDAV in the MVP.

## Security
- Email HTML is always untrusted: sanitize, view isolated without IPC, block scripts, navigation and remote resources; external images only with confirmation.
- Email content only through the `mfview` protocol in an iframe with `sandbox=""` (without `allow-scripts`/`allow-same-origin`): without the sandbox the iframe receives Tauri's IPC (ADR 0009). The release WebView runs without network; a confirmed remote resource is fetched by the backend. Run `scripts/selftest-isolation.ps1` after changing the viewer, the CSP or WebView2.
- Credentials only in the OS vault; never in plaintext, code, logs or backups.
- Minimal Tauri capabilities, restrictive CSP, devtools off in the release.
- Never run destructive tests against real/personal accounts; only authorized test accounts.

## Performance
- Virtualized lists and timeline; cursor pagination; original HTML only on demand; LRU caches limited by bytes.
- Measure before/after each relevant dependency. Report median, p95 and peak, including the WebView's child processes. Never hide an overrun.

## Development environment (Windows)
- Repository on a local disk, outside folders synced by third parties such as Google Drive, OneDrive or Dropbox (ADR 0003). Dev/benchmark data in `%LOCALAPPDATA%\MailFlow-dev`, never in the repo.
- Tools: Rust stable MSVC (`%USERPROFILE%\.cargo\bin`), VS Build Tools 2022 (C++), Node 22, pnpm 10 (`%APPDATA%\npm`).
- Commands: see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md). Linux and Android are not available on this machine: do not invent results for them.

## Design (ADR 0002, docs/DESIGN_SYSTEM.md)
- Cobalt and lime palette through CSS custom properties in `packages/design-system/tokens.css`; light/dark/system without duplicating the UI.
- Solid cobalt navigation rail, active tab merged with the list, adjoining panels with thin lines. No decorative shadows, gradients, floating cards, blur or transparency by default.
- Lime (#D4EC5A) only for what asks for attention (unread, main action, unanswered invite); text on lime always graphite.
- Atkinson Hyperlegible Next font embedded locally (no network). Logo: paper plane (`packages/design-system/brand/`).
- Short animations through transform/opacity/grid-template-columns, off with `prefers-reduced-motion`.
