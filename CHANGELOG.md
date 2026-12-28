<a href="CHANGELOG.md"><img src="docs/images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="CHANGELOG.pt-BR.md"><img src="docs/images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# Changelog

Format based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow [SemVer](https://semver.org/) from the first public version on.

The notes for each version are in [docs/releases](docs/releases/).

## 0.7.0 (2026-12-28)

- Drag a conversation in the list: left deletes it, right marks it as read.
- Select several conversations, or all in the list, to delete, archive, mark as read or unread, star, pin, follow or move to a folder. Deleting and archiving can be undone.
- The list stays where it was after an action, instead of going back to the top.

## 0.6.0 (2026-12-28)

- Notices, newsletters and offers appear in the conversation as they were designed, fitted to the width of the screen. The "⋯" menu switches to text only.
- Links in these emails and in "View original" open in the browser, after the app shows the address.
- "Unsubscribe" opens the company's page, when the email provides one.
- **Fixed, important:** the app's confirmation questions did not appear, and the action went ahead. This covered disconnecting an account, deleting a folder or a draft, resending a message, sending without a subject and trusting a certificate.
- Fixed: on the phone, "View original" squeezed tables, one letter per line.

## 0.5.0 (2026-12-27)

- Android: import `.eml` and MBOX, export to a folder, save a message or all attachments, and back up to a folder, memory card or USB drive. A backup made on the phone opens on the computer.
- Fixed: with the app in English or Spanish, a subject equal to a text of the app, such as "Com anexos", appeared translated.
- Fixed: attachments of imported emails could not be saved.

## 0.4.2 (2026-12-27)

- Google accounts: adding an account and changing the password now show how to create the app password, with buttons that open the right pages. The app warns when the password typed is not an app password, and accepts the code with spaces.
- Windows: the app uses about 18 MB less memory, by drawing without the graphics card.
- Fixed: in a narrow window, the account details in Settings were squeezed.

## 0.4.1 (2026-12-27)

- Security, Linux only: updated the component that talks to the system password vault (`zbus`, RUSTSEC-2026-0724). Saved passwords keep working.

## 0.4.0 (2026-12-27)

- The app now speaks Portuguese, English and Spanish. It follows the system, and you can choose in Settings, Appearance.
- Windows installer in the three languages.
- Quotes and signatures of emails in Spanish are recognized, and search accepts Spanish operators.
- Fixed: the account selector could appear empty at the top of the list.
- Documentation in English and Portuguese.

## 0.3.0 (2026-12-27)

- Computer: the conversation details show each person's signature, with job title, company, phone, email and website, and a copy button. "View original" shows the signature as it was sent.

## 0.2.1 (2026-12-26)

- Android: Settings became a grouped list, with the status of each item. Each one opens on its own screen, and Back returns to the list.

## 0.2.0 (2026-12-26)

- Fixed: messages from POP3 accounts were downloaded but did not appear in the conversations.
- Sync of folders, flags and drafts between devices, through a folder or Google Drive.
- New messages within seconds while the app is open (IMAP IDLE).
- Star and move on the server too; delete folders; proposals for another time in invites.
- Android: receive with the app closed, notifications and backup to Google Drive.
- Windows: portable version. New version notice, off by default.
- Accessibility fixes for keyboard and screen readers.

## 0.1.2 (2026-12-26)

- Android with a permanent signature: the next versions install over it.
- Reconnecting an account no longer repeats the conversations.
- Choice of the Trash and Archive folders when the server does not say.
- Disconnected accounts and imported messages can leave the list without deleting anything.

## 0.1.1

- Android: MailFlow icon instead of the default one.

## 0.1.0

- First version for Windows, Linux and Android (preview).

## Before 0.1.0

### Phase 4: Protection

- Local backup in Settings → Backup: incremental, compressed and encrypted copy in a folder of your choice, every day, every week or manual, with each batch read back and checked (migration 0011, ADR 0017).
- Recovery key stored in the system vault and with the user, with confirmation; "Check everything" opens the whole copy.
- Restore to an earlier day or on another computer, always in a new folder, with a way back to the previous profile.
- Unread conversation counter in the sidebar.
- List filters in a button inside the search, with counts; folders and subfolders in the title menu. The last choice comes back when the app reopens, and search respects the filter in use.
- Import from EML, MBOX, Maildir and Thunderbird profiles in Settings → Import, into an account or a separate archive, without repeating what already exists (migration 0012, ADR 0018).
- Subfolders: "+" on each folder, up to five levels; opening a folder also shows what is in the ones inside it.

### Phase 3: Conversations

- Conversation engine over the real `.eml` files: extraction, grouping by Message-ID/In-Reply-To/References and FTS search, resumable (ADR 0011). Gmail "All Mail" without downloading twice (X-GM-MSGID, ADR 0010 addendum).
- Timeline with only the text written in each message, without quoted history or signature; "Show full text" when something was left out.
- "View original": opens the formal email (HTML sanitized with ammonia) in its own window, in the isolated viewer; external images blocked and counted (ADR 0009 addendum).
- Progress of the sync and of the organizing of conversations in the sidebar indicator, with a "Check for new emails" button.
- Reply, reply to all and forward in the conversation, with quoting, threading (In-Reply-To/References), Cc and attachments (ADR 0012).
- "Load images" and "Always load from this sender" in the original email and in the signature preview; the images are downloaded by the app and embedded, and the window still has no network.
- Signature per account (Settings → Accounts), in plain text or pasted HTML, with an isolated preview; with HTML the message goes out as text + HTML.
- Server folders and labels as filters in the list's "More" menu (Inbox, Starred, Sent, Spam, Trash, labels), with conversation and unread counts; the context panel shows where the conversation is on the server. Conversations only in Spam/Trash stay out of the default list and search (migration 0007, ADR 0011 addendum 2).
- Search in subject, sender, recipients, attachment names and text, with operators (`de:`, `para:`, `assunto:`, `anexo:`, `tem:anexo`, `antes:`, `depois:`, `"exact phrase"`), limited to the chosen account or folder and with the term marked in the snippet (migration 0008, ADR 0013).
- Fixed: searching for text with punctuation (email address, hyphenated word) never found anything.
- Message actions (Reply, Forward, Show full text, View original) in a "⋯" button next to the bubble, with a short transition and keyboard use.
- IMAP sync opens only the folders that changed: the state of all of them comes from one command (LIST-STATUS) or one STATUS per folder. In a changed folder, only the new UIDs are listed; the whole list is only compared when the count does not match. Times per step in `logs/sync.log` (numbers only).
- Composer redesigned: one box with tabs, recipients, text that grows with the content, attachments and a footer.
- Adjustable conversation list width by dragging the divider, with the arrow keys or with a double click for the default.
- The conversation list can be shrunk to a tile with only initials, time and unread count; the magnifier at the top expands it again.
- The conversation reply goes to everyone by default. The "⋯" button next to the attachment switches to Reply or Forward, and the draft keeps mode and recipients when switching conversations.
- Sync with nothing new on Gmail uses 1 command instead of 4, and "All Mail" is no longer always reopened (ADR 0010).
- Real `.ics` invites in the conversation and in the Calendar: new versions, cancellations, all day, time zone and recurrence. Accept, Maybe and Decline send the response by email to the organizer and show the result of the sending (migration 0009, ADR 0014).
- Settings in sections (Accounts, Appearance, Storage, Privacy, About), with the state of each one in the list and one editor at a time in each account. Changing the password tests the connection first.
- No Windows title bar: minimize, maximize and close are inside the window; the headers drag the window and a double click maximizes it.
- New message, Bcc and drafts saved automatically on the computer, in More, Drafts (migration 0010, ADR 0015).
- Contacts from messages, with search, conversations of each person and suggestions while typing recipients (ADR 0016).
- Pin, follow up and move conversations to app folders, by right click, through the conversation's "⋯" or by dragging to the folder, with Undo. Only on this computer: nothing changes on the server.
- Save one attachment or all of them, with a safe file name and the Windows internet origin mark. The conversation shows all the attachments of the message, not just the first.
- The list tile shows the initials of the person, not of the subject, and each person always has the same color.
- Forwarding no longer drops attachments marked as "inline" that are not images (common in Apple Mail).
- The engine's integration tests no longer collide when they start at the same instant (temporary folder and user by UUID).

### Phase 2: Mail Core (gate approved on 2026-12-18)

- Real IMAP or POP3 + SMTP accounts with a password or app password, in Settings → Accounts, with Gmail and GMX presets, connection test and certificate pinning (ADR 0010).
- Crates `mailflow-mail` (TLS, IMAP, own POP3, SMTP, MIME) and `mailflow-engine` (incremental sync and send queue).
- Nothing is deleted on the server; messages that disappear are marked, never removed locally.
- Sending with accepted, failed and uncertain states; uncertain is never resent without a user decision.
- Migration 0003 (schema v3). `.eml` deduplication only against an intact twin on disk (fixes a possible loss with a corrupted twin).
- WebView2 data inside the profile (`cache/webview`).
- Integration tests against GreenMail in Docker, also in the Linux CI.
- Validated on a real Gmail account: 14,559 messages without duplicates, second sync with nothing new, message accepted.
- Fixed: button stuck on "Syncing…" after the automatic sync.

### Phase 1: foundation (gate approved on 2026-12-18)

- Data profile: default folder, portable mode (`portable` file), folder chosen in Settings (new or empty, applies at the next start) and `MAILFLOW_DATA_DIR`; refusal of network drives, removable media and synced folders; instance lock (ADR 0006).
- Durable `.eml` storage with a journal, publishing without overwriting, deduplication and fast/full recovery; migration 0002 (ADR 0007).
- OS vault in the `mailflow-vault` crate (ADR 0008).
- Isolated viewer (`mfview`, sandboxed iframe, response CSP) and WebView without network in the release; self-test in the real WebView2 (ADR 0009).
- Settings screen (Appearance, Accounts, Storage, Security, About); events `storage_recovered` and `storage_warning`.
- Automated contrast test of the tokens; focus on the cobalt rail now uses lime; new token `--mf-control-line`.
- CI on GitHub Actions (Windows and Linux) with a dependency audit.

### License

- Project licensed under GPL-3.0-only (`LICENSE`, ADR 0005). Phase 0 gate approved on 2026-12-18.

### Phase 0: feasibility

- Permanent project rules (`CLAUDE.md`) and initial technical documentation in `docs/`, with ADRs 0001 to 0004.
- Rust workspace: `mailflow-core` (contracts and validation) and `mailflow-storage` (SQLite with WAL, FTS5, versioned migrations and a deterministic synthetic generator).
- Tauri 2 + Svelte 5 desktop app: virtualized list and timeline, custom folders, filters, search, Calendar of `.ics` invites (list, month and expanded mode), invite card, theme and density.
- "Cobalt and lime" visual identity and paper plane logo (`packages/design-system`).
- Security: restrictive CSP, minimal capability (`core:default`), storage errors not exposed to the interface.
- Benchmarks: `mailflow-sqlbench` (queries), `scripts/bench-windows.ps1` (process tree memory, start, CPU), `scripts/bench-linux.sh` (written, not run) and a Thunderbird reference without accounts.
- WebView2 started with `--js-flags=--optimize-for-size`, which reduced the measured idle memory by about 35 MB.
