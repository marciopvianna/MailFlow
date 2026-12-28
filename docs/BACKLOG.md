<a href="BACKLOG.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/BACKLOG.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# Backlog

Priority: P0 = blocks the phase gate; P1 = expected in the phase; P2 = nice to have. Relative size: S/M/L.

## Phase 0: Feasibility
| # | Item | Prio | Size |
|---|---|---|---|
| 0.1 | Repository, CLAUDE.md, initial docs, ADRs 0001–0004 | P0 | M |
| 0.2 | Cargo workspace: `mailflow-core` (DTOs) and `mailflow-storage` (schema, migrations, synthetic data, queries, FTS) | P0 | L |
| 0.3 | Tauri 2 + Svelte 5 app: rail (collapsible), list, timeline, context, persisted theme/density | P0 | L |
| 0.4 | Virtualized lists (conversations and timeline with cursor pagination and anchoring) | P0 | M |
| 0.5 | Custom folders (create/rename) and filters with the More menu | P1 | S |
| 0.6 | FTS5 search in the UI | P1 | S |
| 0.7 | Synthetic calendar: List, Month, expanded calendar with a transition; invite card and confirmation lines | P1 | M |
| 0.8 | Windows benchmark script (process tree, start, idle, scenarios) + SQLite microbench | P0 | M |
| 0.9 | Linux script written (not run here) | P2 | S |
| 0.10 | Rust/TS unit tests, clippy, fmt, svelte-check | P0 | M |

## Phase 1: Foundation
| # | Item | Prio | Size | State |
|---|---|---|---|---|
| 1.1 | Durable EML storage: journal, publishing without overwriting, deduplication, fast/full recovery (ADR 0007) | P0 | L | done; real crash tested at the 5 points |
| 1.2 | Profile: default/portable/chosen/variable folder, refusal of network/removable/synced, instance lock (ADR 0006) | P0 | M | done; no data migration (pending until there is real data) |
| 1.3 | OS vault (`mailflow-vault`, ADR 0008) | P0 | M | done on Windows (real vault tested); Linux only compiles in CI |
| 1.4 | Isolated viewer + WebView without network + self-test in WebView2 (ADR 0009) | P0 | M | done; WebKitGTK not tested |
| 1.5 | IPC events (`storage_recovered`, `storage_warning`) and storage/vault/app commands | P1 | S | done |
| 1.6 | Settings screen (Appearance, Accounts, Storage, Security, About) | P1 | M | done |
| 1.7 | Automated contrast test (real tokens, 2 themes) | P1 | S | done; 2 focus problems fixed |
| 1.8 | Windows/Linux CI + dependency audit | P1 | M | written; **first run depends on the push** |
| 1.9 | App icons generated from the logo | P1 | S | already done in Phase 0 |
| 1.10 | Migration 0002 (`eml_objects`, `storage_journal`) | P0 | S | done |

Left out of Phase 1 on purpose: Contacts (Phase 3, needs real accounts); migrating the data folder with copy/verification; HTML sanitizer (Phase 3).

## Phase 2: Mail Core
| # | Item | Prio | Size | State |
|---|---|---|---|---|
| 2.1 | Validated account model (`mailflow-core`) | P0 | S | done |
| 2.2 | TLS with a system or pinned certificate; STARTTLS without fallback | P0 | M | done; tested |
| 2.3 | Read-only IMAP, own POP3, SMTP with an uncertain result, MIME | P0 | L | done; SMTP 587 STARTTLS without a happy-path test |
| 2.4 | Schema v3 and repository | P0 | M | done |
| 2.5 | Idempotent incremental sync (IMAP and POP3) | P0 | L | done; tested on GreenMail |
| 2.6 | Send queue with backoff, recovery and user decision | P0 | M | done; tested |
| 2.7 | Accounts in the UI (setup, test, pinning, sync, test message, disconnect) | P0 | M | done; tested in the UI against GreenMail |
| 2.8 | Test on a real Gmail account | P0 | S | done: 14,559 messages, 0 duplicates, 2nd sync with nothing new, message accepted |
| 2.11 | Gmail: download "All Mail" without downloading again (`X-GM-MSGID`) | P0 | M | done in Phase 3 (item 3.1) |
| 2.9 | OAuth 2.0 | P2 | L | postponed by user decision |
| 2.10 | CONDSTORE, IDLE and flag sync | P2 | M | Done (items 4.10 and ADR 0028), tested on GreenMail. QRESYNC not needed: CONDSTORE already avoids rereading the flags |

## Phase 3: Conversations
| # | Item | Prio | Size | State |
|---|---|---|---|---|
| 3.1 | Gmail: "All Mail" linked by `X-GM-MSGID` (from 2.11) | P0 | M | done; validated on the real account (14,558 linked, 21 downloaded, 0 duplicated) |
| 3.1b | Sync progress visible on any screen (sidebar indicator). User suggestion | P1 | S | done |
| 3.2 | Conversation engine over the real `.eml` files (Message-ID, In-Reply-To, References) | P0 | L | done (ADR 0011); real account: 9,422 conversations in ~110 s |
| 3.3 | List and timeline with real data; server folders/labels as filters and folders | P0 | L | Done: filters in the "More" menu (system folders and labels, with counts), "On the server" in the context panel, Spam/Trash-only conversations hidden outside the filter (ADR 0011 addendum 2). Moving/marking on the server: Phase 4 |
| 3.4 | HTML sanitizer + display in the isolated viewer; external images only with confirmation | P0 | L | Done: sanitizer, "Load images" and "Always load from this sender" (images downloaded by the backend; ADR 0009 addenda) |
| 3.5 | **View original email**: an action on each message of the conversation that opens the formal HTML in its own window (as in Gmail), with the same isolation as the viewer (sandbox, no network, no IPC). User request on 2026-12-18 | P1 | M | Done (ADR 0009 addendum) |
| 3.6 | **Signature per account** in Settings → Accounts, applied to every message sent (text and formal HTML). User request on 2026-12-18 | P1 | M | Done: plain text (after `-- `) or pasted HTML (sent as multipart/alternative, derived text version, isolated preview) |
| 3.7 | Composer: reply, reply to all, forward, attachments, drafts | P0 | L | Done (ADR 0012 and 0015). New message and Bcc tested only against GreenMail |
| 3.8 | FTS search over real messages | P0 | M | Done: operators, scope by account/folder, snippet with the terms marked (ADR 0013) |
| 3.9 | Real `.ics` invites, real Calendar and REPLY (ADR 0004) | P1 | L | Done (ADR 0014). Response tested only against GreenMail; notice of another proposed time (COUNTER) done |
| 3.10 | Contacts from messages | P2 | M | Done (ADR 0016) |
| 3.11 | Pin, follow up and move conversations to app folders, also by dragging | P1 | M | Done; local only. Moving and marking on the server: Phase 4 |
| 3.12 | Save received attachments | P0 | S | Done. Opening straight from the app: left out on purpose, the user saves and opens |
| 3.13 | Settings redesigned. User request on 2026-12-19 | P1 | M | Done |
| 3.14 | Window buttons inside the app, without the Windows title bar. User request on 2026-12-19 | P1 | S | Done and tested on Windows 10; Linux not tested |
| 3.15 | Unread conversation counter next to "Conversations", as in the Calendar. User request on 2026-12-19 | P1 | S | Done: same count as the "Unread" filter, all accounts; "999+" above that |
| 3.16 | Subfolders, up to five levels; the folder also shows what is in the ones inside it. User request on 2026-12-19 | P1 | M | Done |
| 3.17 | List filters in a button inside the search and folders in the title, always on one line; the last choice is remembered. User request on 2026-12-19 | P1 | M | Done (idea C of the mockup) |
| 3.18 | Delete a custom folder (the conversations remain) | P2 | S | Done; the subfolders go with it, with a warning first |
| 3.19 | Notices, newsletters and offers shown as designed inside the conversation, with links and unsubscribe (ADR 0031). User request on 2026-12-27 | P1 | M | Done, tested with fictional emails |
| 3.20 | Drag a conversation in the list: left deletes, right marks as read. Finger or mouse; with the mouse, dragging to a folder still moves. User request on 2026-12-28 | P1 | S | Done |
| 3.21 | Select several conversations, or all of them, and delete, archive, mark, star, pin, follow or move. User request on 2026-12-28 | P1 | M | Done; up to 5,000 at a time. Not available in search results |

Validation: with the user's real Gmail account (authorized by them on 2026-12-18), read-only; checked by counts and in the interface itself, without copying content to the repository.

## Phase 4: Protection (in progress; Phase 3 gate approved on 2026-12-19)
| # | Item | Prio | Size | State |
|---|---|---|---|---|
| 4.1 | Local backup, incremental, compressed and encrypted; recovery key; automatic or manual; verification (ADR 0017) | P0 | L | Done |
| 4.2 | Full restore into a new profile, with a way back to the previous one | P0 | L | Done |
| 4.3 | Import from EML, MBOX, Maildir and Thunderbird (ADR 0018) | P0 | L | Done and tested with fictional files; a real Thunderbird profile is missing |
| 4.8 | Remove the local account of imported messages through the interface | P2 | S | Done as "Take off the list", without deleting files; also applies to disconnected accounts (ADR 0025) |
| 4.9 | Investigate the likely memory increase in Phase 4 | P1 | S | Measured: about 5 MB more than in Phase 3, 124 MB at rest in the small scenario. In 0.2.0 it was 119 MB, at the edge of the 120 MB target (PERFORMANCE.md). Cause not isolated. Reduced on Windows on 2026-12-27: the WebView draws without the graphics card, by the user's decision. The small scenario went from 121 to 103 MB at rest; the Calendar animation may stutter on a very large screen with a weak computer |
| 4.4 | Backup to Google Drive (OAuth, resumable upload, verification) | P0 | L | Done and tested against a simulated Drive (ADR 0021); validation with a real credential and account is missing |
| 4.5 | Actions on the server: mark as read, archive, move, delete to the Trash | P1 | L | Done, including deleting a single message; tested on GreenMail and in the window (ADR 0019). Star and move to a server folder or label: done, tested on GreenMail. Validation on a real account is missing |
| 4.10 | Bring in flags changed on another device, with CONDSTORE | P1 | M | Done for read and unread, tested on GreenMail; a real account is missing |
| 4.11 | Choose the Trash or Archive folder when the server does not say | P1 | S | Done in Settings, in the account; tested on GreenMail (ADR 0025) |
| 4.12 | An account removed and added again repeats the conversations in the list | P2 | M | Done: the same mailbox goes back to the same account (ADR 0025) |
| 4.14 | Messages of a POP3 account were downloaded and stored but did not appear in the conversations | P0 | S | Fixed; the GreenMail test now checks the conversation, not just the file. The ones already downloaded appear in the next organizing pass |
| 4.13 | Two corporate appearances, light and dark | P2 | S | Done: Graphite and ice, Pine and brass (ADR 0020) |
| 4.6 | Retention policy: remove from the server only with a verified backup and a confirmed key (spec §9) | P0 | L | Done, off by default, tested only on GreenMail (ADR 0022). Blocked on Gmail until there is a test account |
| 4.7 | Export open `.eml`; restore just one account or conversation | P2 | M | Done (ADR 0023) |

## Phase 5: Sync (started on 2026-12-26 by user authorization, without the gates)
| # | Item | Prio | Size | State |
|---|---|---|---|---|
| 5.1 | Immutable events, logical clock, cursors, deterministic conflicts | P0 | L | Done (ADR 0026); 60 random rounds with 3 simulated devices converged |
| 5.2 | Shared place: folder or Google Drive, encrypted | P0 | L | Done; local folder tested in two windows, Drive only in the simulator |
| 5.3 | One device receives each POP3 account; messages go to the others | P0 | M | Done |
| 5.4 | Retention waits for the sync | P0 | S | Done |
| 5.5 | Devices screen: start, join, key, remove, leave | P0 | M | Done |
| 5.6 | Two real computers and the real Drive | P0 | S | **Pending on the user** |

## Phase 6: Android (started on 2026-12-26 by user authorization, without the gates)

| # | Item | P | Size | State |
|---|---|---|---|---|
| 6.1 | Single-column screen, vault in the Keystore, attachments and certificates (ADR 0024) | P0 | L | Done |
| 6.2 | Receive with the app closed, frozen or off screen (ADR 0027) | P0 | L | Done, tested in the emulator |
| 6.3 | New message notifications, without the subject, off by default | P1 | M | Done, tested in the emulator |
| 6.4 | Backup and partial restore through Google Drive | P1 | M | Done; real sign-in and Drive not tested |
| 6.5 | Delete attachment copies that no draft uses | P2 | S | Done |
| 6.6 | Import, export and folder backup on the phone (ADR 0030) | P2 | M | Done, tested in the emulator with fictional data |
| 6.7 | Use on a real phone, with sync between it and the computer | P0 | S | **Pending on the user** |
| 6.8 | Settings as a grouped list. User's choice among three mockups, on 2026-12-26 | P1 | S | Done; tested in the Windows app at phone size, the device is missing |
| 6.9 | People's signatures in the conversation details panel, on the computer. User's choice among three mockups, on 2026-12-27 | P1 | M | Done; tested with fictional messages, real emails are missing |

## Phase 7: Release (started on 2026-12-26 by user authorization, without the gates)

| # | Item | P | Size | State |
|---|---|---|---|---|
| 7.1 | Windows and Linux installers, signed APK, checksums and automatic publishing (ADR 0024) | P0 | L | Done |
| 7.2 | Portable version for Windows (ADR 0028) | P1 | S | Done |
| 7.3 | New version notice, without installing by itself | P1 | S | Done |
| 7.4 | Accessibility: axe-core on all screens and colors, keyboard focus | P0 | M | Done; using real screen readers is missing |
| 7.5 | License list and CycloneDX SBOM | P1 | S | Done |
| 7.6 | Final benchmarks on Windows | P0 | M | Done (PERFORMANCE.md); the 24 h run is scripted (`scripts/bench-24h.ps1`), its result is missing |
| 7.7 | Windows digital signature | P1 | S | **Blocked:** requires a paid certificate |
| 7.8 | Tests with real accounts and devices (PENDING_TESTS.md) | P0 | M | **Pending on the user** |
| 7.9 | App in Portuguese, English and Spanish, with the option in Settings (ADR 0029). User request on 2026-12-27 | P1 | L | Done; native review of the translations is missing |
