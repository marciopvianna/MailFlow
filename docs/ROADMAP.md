<a href="ROADMAP.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/ROADMAP.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# Roadmap

| Phase | Scope | Exit gate | Status |
|---|---|---|---|
| 0 — Feasibility | Tauri+Svelte, approved layout, virtualized lists, Calendar (synthetic), synthetic SQLite/FTS5, Windows benchmark | Measurements + ADR 0001 confirmed or decision pending | **done, gate approved by the user on 2026-12-18** (see PERFORMANCE.md) |
| 1 — Foundation | IPC/events, full design system, config, data path/portable, vault, durable EML storage, migrations, contrast tests | Navigable UI, durable files, isolation tested | **done, gate approved by the user on 2026-12-18** (see BACKLOG.md, Phase 1) |
| 2 — Mail Core | IMAP/POP3/SMTP, MIME, OAuth/credentials, incremental sync, send queue | Real receive/send on a test account without loss/duplication | **done, gate approved by the user on 2026-12-18** (GreenMail and a real Gmail account; ADR 0010) |
| 3 — Conversations | Thread engine, composer, attachments, reply/forward, search, folders, drag/drop, filters, **.ics invitations + real Calendar + REPLY** | Conversational experience with real test data | **done, gate approved by the user on 2026-12-19** (see BACKLOG.md, Phase 3) |
| 4 — Protection | Local/Drive backup, encryption, restore, EML/MBOX/Thunderbird import, retention | Restore proven; conditional removal tested | **implemented; gate not approved.** Backup, restore, import, server actions, Drive, retention and export (ADRs 0017 to 0023). Tests with real accounts are missing |
| 5 — Sync | Events, conflicts, snapshots, Drive sync, POP3 primary | Convergence between 2 desktops | **implemented; gate not approved** (ADR 0026). Convergence proven with simulated devices and two windows on the same computer; two computers and the real Drive are missing |
| 6 — Android | Mobile build, its own UI, background, vault | Windows/Linux ↔ Android | **implemented; gate not approved** (ADRs 0024 and 0027). Tested only on the emulator; import and export don't exist on the phone |
| 7 — Release | Signing, installers, portable, update, a11y, languages, final benchmarks | Validated build + limitations | **implemented, except Windows signing; gate not approved** (ADRs 0028 and 0029). Signing depends on buying a certificate |

**Authorization of 2026-12-26:** the user asked to finish the open phases and publish a version without waiting for the gates, with the tests recorded in [PENDING_TESTS.md](PENDING_TESTS.md). The gates of Phases 4 to 7 close when those tests are done and approved by the user.

Phases 1–4 = desktop MVP. No phase starts without the previous gate approved by the user.
