<a href="0010-mail-core.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0010-mail-core.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0010: Mail Core: libraries, safety rules and tests

- **Status:** accepted (Phase 2, 2026-12-18). Measured against GreenMail 2.1.8 (Docker) on Windows. Real Gmail: tested (gate approved). Linux: CI only.

## Context
Phase 2 needs to receive (IMAP and POP3) and send (SMTP) without losing or duplicating messages, store passwords only in the vault and never delete anything on the server (spec §5 and §9). OAuth was left for later (user decision): only a password or app password.

## Alternatives considered
| Part | Options | Choice |
|---|---|---|
| IMAP | async-imap 0.12; imap (synchronous, not actively maintained); own implementation | **async-imap** (tokio), only with read commands |
| SMTP | lettre; mail-send 0.7 | **mail-send**: exposes the stages (EHLO, MAIL, RCPT, DATA) and allows separating a failure before and after DATA; with lettre the ambiguous result cannot be distinguished |
| POP3 | existing crates (poorly maintained, without STLS or without limits) | **own implementation** (`pop3.rs`), with line and message limits and protocol tests |
| MIME | mail-parser 1.0 + mail-builder 2.0 | same family as mail-send, no C dependencies |
| TLS | rustls 0.23 + tokio-rustls + rustls-platform-verifier; native-tls | **rustls** with the `ring` provider (no extra C compiler on Windows) |

## Decision
- Crate `mailflow-mail` (protocol adapters, no database) and crate `mailflow-engine` (sync and queue, uses storage and a `Secrets` trait). The Tauri app only connects both to the vault and the UI.
- **Read-only on the server:** IMAP uses `EXAMINE` and `BODY.PEEK[]`; there is no `STORE`, `EXPUNGE`, `MOVE` or `DELETE` in the code. POP3 has no `DELE`. The only remote write is the `APPEND` of the sent copy, when the account asks for it.
- **Identity:** IMAP (mailbox, UIDVALIDITY, UID); POP3 by UIDL, marked as unreliable if it comes repeated or invalid (in that case the account will never have remote removal). `.eml` deduplicated by SHA-256, and only against an intact twin on disk.
- **Write order:** durable `.eml` first (ADR 0007), location afterwards. A crash between the two only causes a new download that deduplication absorbs (tested).
- **Disappearance on the server** becomes `remote_state='gone'`; a UIDVALIDITY change marks the old locations as `gone` and downloads again (deduplicated). Nothing local is deleted.
- **SMTP result:** failure before `354` → can be repeated (backoff 60 s × 2ⁿ, up to 5 attempts); explicit 4xx/5xx after the final dot → failed; any other failure after `354` → **uncertain**, no automatic resend until the user decides. An item in `sending` when the app starts becomes `uncertain`.
- **Certificate:** system trust or explicit pinning by the certificate's SHA-256, confirmed by the user. There is no "accept invalid" mode. No fallback to plaintext: STARTTLS not advertised → `starttls_unavailable` error.
- **Privacy in the protocol:** EHLO with `[127.0.0.1]` instead of the machine name; 60 s timeout (mail-send's default is 1 h); IPC events only with counts and codes.
- **Removing an account** only disconnects it (`removed_at`) and deletes the secret from the vault; `.eml` files and the index remain.
- **WebView2 data** moves to `cache/webview` inside the profile: two instances with different browser arguments (dev and release) cannot share the same folder (error 0x8007139F observed in the self-test).

## Consequences and risks
- `rustls::crypto::ring::default_provider` has been **obsolete since rustls 0.23.48** (no post-quantum key exchange). Used with `#[allow(deprecated)]`. Switching to `aws-lc-rs` requires CMake/NASM in the Windows build; reevaluate before Phase 7.
- Without CONDSTORE/QRESYNC: flags of already downloaded messages are not updated, and each sync lists all the UIDs of the folder (the cost grows with the folder size).
- A message above 256 MiB fails the folder's batch (`too_large` error) and blocks its progress until there is per-message handling.
- ~~Gmail: "All Mail" is not downloaded~~: fixed in the addendum below.
- Uncertain items only appear in Settings → Accounts until Phase 3.
- OAuth postponed: Outlook.com and Microsoft 365 accounts do not work; Gmail only with an app password (requires 2-step verification).

## GreenMail 2.1.8 findings (affect the tests, not the product)
- `RFC822.SIZE` counts only the body; the advertised size is treated as an estimate throughout the code.
- It does not advertise STARTTLS in any protocol (used to test the refusal).
- It removes the final CRLF before the dot when storing; recreating a folder in the same second repeats the UIDVALIDITY (that is why the test simulates the change in the database).
- async-imap's `DELETE` loses the connection against it (the raw command works). The product does not use `DELETE`.

## Evidence
- `cargo test -p mailflow-mail --test greenmail -- --ignored --test-threads=1`: 5/5.
- `cargo test -p mailflow-engine --test greenmail -- --ignored --test-threads=1`: 8/8 (≈147 s). Covers: two syncs without duplicates, a crash between `.eml` and location, UIDVALIDITY change, POP3, single send with a copy, a server that drops after DATA (uncertain, no resend) and before DATA (retry with backoff), wrong password.
- Real Gmail account (the user's own, authorized by them; 2026-12-18; development build; only counts checked, without opening content): first sync with 14,559 `.eml` files (3.75 GB) in 17 folders, 29,491 locations (10,904 messages in more than one label, stored once), 0 files with repeated content, 0 missing; second sync with 0 new; test message accepted, no resend. Memory during the sync: about 129 MB, observed peak 149 MB.
- Manual test of the release UI against GreenMail (2026-12-18): setup with a pinned certificate, 12 messages in 2 folders, second sync with nothing new, message accepted with exactly 1 copy in the recipient's mailbox, disconnect without leaving a credential in the vault and keeping the 13 `.eml` files.

## Addendum (Phase 3, 2026-12-18): Gmail's "All Mail"
- Problem: the `\All` folder was skipped; a message archived without a label had no local copy.
- Decision: if the server advertises `X-GM-EXT-1`, each location stores the `X-GM-MSGID` (migration 0004; the old ones are filled in with `UID FETCH (UID X-GM-MSGID)`, metadata only). "All Mail" is synced last. A new message there is only **linked** to an existing `.eml` if the `X-GM-MSGID` matches **and** the reported size equals that of the intact file; when in doubt it is downloaded, and content deduplication decides.
- Alternatives: download everything again and deduplicate (≈ 3.8 GB more on the test account); link by Message-ID (not an identity: different messages can repeat the header).
- Other servers with `\All` still skip the folder.
- Evidence: unit tests (`split_linkable`, `gmail_ids_link_only_to_intact_eml_of_the_same_account`, `should_sync`); GreenMail without regression (5/5, 8/8). GreenMail does not implement X-GM-EXT-1. **Real Gmail account (2026-12-18, counts only):** 29,493 old locations filled in with the X-GM-MSGID; "All Mail" with 14,579 messages, of which 14,558 linked without downloading and 21 downloaded (archived without a label); 0 files with repeated content, 0 X-GM-MSGID pointing to more than one file, 0 missing. Outside "All Mail" there were only 2 from the Trash (Gmail does not include them there) and the local `.eml` of the test message.

## Addendum (2026-12-18): sync only what changed
**Context.** Each sync opened all the folders and listed all the UIDs. On the real Gmail account, a sync with almost nothing new took 356 s between the first and the last of the 18 folders, about 21 s per folder, including the empty ones. The network does not explain it (179 ms per command before login) and neither does the local database (less than 5 ms per query). The cause on the server side was not determined.

**Decision.**
- Before opening folders, ask for MESSAGES, UIDNEXT and UIDVALIDITY of all of them: one LIST-STATUS (RFC 5819) or, without it, one STATUS per folder.
- Skip the folder only when UIDVALIDITY and UIDNEXT are equal to those of its last complete sync **and** the number of messages on the server equals the number of stored present locations. Any missing or different value opens the folder.
- Opened folder: list only the UIDs from the last UIDNEXT on. If stored + new does not match the total, compare the whole list as before, which notices removals and missing records.
- Inbox first, "All Mail" last.

**Discarded alternative.** CONDSTORE/QRESYNC: it would also bring flag changes, but it requires storing MODSEQ and handling VANISHED; left for Phase 4, with flag sync.

**Consequence.** Flags changed on another device are still not updated (it was already like that).

**Evidence.** `only_a_provably_identical_mailbox_is_skipped` (10 cases); GreenMail `sync_opens_only_changed_mailboxes` (new, removed, swapped with the same count, lost location); fake server in Gmail's format: with nothing new, 4 commands and no folder opened.

### Continuation (2026-12-19): why each Gmail command took 10 s
**Measured.** On the real account, login takes less than 1 s and every following command takes about 10.2 s, whether LIST, CAPABILITY, EXAMINE or SEARCH; LOGOUT hit our 5 s limit. Sending the command whole or in pieces changes nothing (177 and 179 ms before login).

**Probable cause, not confirmed.** Google publishes a limit of [2,500 MB per day of download through IMAP](https://knowledge.workspace.google.com/admin/gmail/gmail-bandwidth-limits). The first load downloaded 4,028 MB in 90 minutes, and the pace dropped from 1,295 to 83 messages every 10 minutes after some 4 GB. It is confirmed if the delay disappears on its own without new large downloads.

**Decision.** Since the cost is per command, ask for less:
- `LIST ... RETURN (SPECIAL-USE STATUS (...))` brings folders, roles and state at once. Without the extensions, or if no special folder comes marked, the previous path applies.
- The server's extensions are remembered while the app is open.
- LOGOUT waits at most 1 s.
- On Gmail, the "All Mail" summary differs from the opened folder, and it was always reopened. Now the summary seen in a complete sync stays in memory: if it comes back identical and what is stored is also the same, the folder is skipped. The full check comes back at each app opening and every 6 h.

**Evidence.** `gmail_idle_sync_asks_once_and_opens_nothing`: with nothing new, 1 command plus LOGOUT (it was 4). `sync.log` gained `a_toa`, with the numeric difference between the summary and the opened folder.

**Pending.** The first load of a large mailbox can still exceed the daily limit.
