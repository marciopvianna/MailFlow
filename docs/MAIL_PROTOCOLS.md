<a href="MAIL_PROTOCOLS.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/MAIL_PROTOCOLS.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# Mail protocols

Status: **implemented in Phase 2** (ADR 0010), measured against GreenMail 2.1.8. Real Gmail account: tested at the gate. Normative rules: spec §5 and §9.

## What exists
| Part | Where | State |
|---|---|---|
| TLS (system or pinned certificate), STARTTLS with no fallback to plaintext | `crates/mailflow-mail/src/tls.rs` | tested (GreenMail; refusal when STARTTLS is missing tested) |
| IMAP: LIST, EXAMINE, UID SEARCH, UID FETCH `BODY.PEEK[]`, APPEND | `imap.rs` | tested |
| Own POP3: CAPA, USER/PASS, STAT, UIDL, LIST, RETR, STLS | `pop3.rs` | tested (GreenMail only with implicit TLS; STLS only in a unit test) |
| SMTP: sending classified as accepted/failed/uncertain | `smtp.rs` | tested (GreenMail 465; fake server for drops). **587 + STARTTLS on the happy path: not tested** |
| MIME: header summary and plain text assembly | `mime.rs` | tested |
| Incremental sync and send queue | `crates/mailflow-engine` | tested |

## IMAP
- Identity: (account, mailbox, UIDVALIDITY, UID). A UIDVALIDITY change marks the old locations as `gone` and downloads again; SHA-256 deduplication prevents a new copy on disk.
- Read-only sync: `EXAMINE` and `BODY.PEEK[]` (does not mark as read). Virtual folders (`\All`, `\Flagged`) are not downloaded, to avoid downloading everything again. **Exception on Gmail** (server with `X-GM-EXT-1`): "All Mail" is synced last and only downloads what is not stored yet, linking the rest by `X-GM-MSGID` + size.
- Batches of 50 messages or an estimated 16 MiB.
- User actions (ADR 0019): `UID STORE` of `\Seen`, `UID MOVE` and, only on Gmail, `UID COPY` to put a label back, through a queue; without the MOVE extension, moving is refused.
- Flags changed on another device: `HIGHESTMODSEQ` and `CHANGEDSINCE` (CONDSTORE); without the extension, the last 500 in the Inbox.
- IDLE: while the app is open, one connection per account waits for a change notice in the Inbox and brings the sync forward ([ADR 0028](adr/0028-new-version-portable-and-accessibility.md)). Without the feature, or with the connection down, the sync every 15 min applies. QRESYNC is not used.
- Remote removal: only through the retention policy, off by default ([ADR 0022](adr/0022-retention-policy.md)). IMAP: `UID EXPUNGE` of the exact UIDs, only with UIDPLUS; never plain `EXPUNGE`. POP3: `DELE` and `QUIT` with a response, only with reliable UIDL. Blocked on Gmail.

## POP3
- UIDL mandatory; repeated or invalid → account marked `pop3_uidl_reliable=0` and repeated messages are always downloaded again (deduplication absorbs them). No `DELE`.

## SMTP
- Persistent queue (`outgoing_queue`): `queued → sending → accepted | failed | uncertain`; `cancelled` by user decision.
- Failure before `354`: new attempt with a backoff of 60 s × 2ⁿ, up to 5. 4xx/5xx after the final dot: failed. Any other failure after `354`: **uncertain**, no automatic resend. Resending or discarding is an explicit decision (with an extra confirmation).
- "Accepted by the server" is never shown as "delivered".
- Copy in Sent: `ServerSaves` (Gmail), `Append` (IMAP, with `\Seen`) or `None`.

### Signature (Phase 3)
- One per account (`AccountSettings.signature`, account JSON, no migration; old accounts read as empty). Plain text, up to 2000 characters, line breaks normalized to `\n`, no other control characters.
- Added in `enqueue`, before the `.eml` is assembled, after the standard delimiter `\n\n-- \n` (RFC 3676 §4.3): the stored `.eml` is exactly what was transmitted. Email readers recognize the delimiter, and MailFlow's timeline cuts from it onward.
- **HTML** (user request: signature pasted from a generator): `AccountSettings.signature_html`, up to 64 KiB. On save, the engine cleans it with ammonia (`html::sanitize_signature`): active content goes away (script, handlers, form, frame, object, SVG, `javascript:`); tables, inline styles, http/https/mailto/tel links and images by URL stay. With HTML, the message goes out as `multipart/alternative`: text (body + `-- ` + text version derived from the signature) and HTML (escaped body + `<div class="mailflow_signature">`). Images stay at their original addresses, as Gmail and Outlook do: the recipient's reader loads them.
- Preview in the form through the isolated viewer (`mfview /signature-preview/<n>`, document in memory only); remote images appear blocked, because the WebView has no network.
- Tested: unit tests (normalization, limit, old JSON, position, cleanup, text version, multipart) and GreenMail (the recipient gets text with the signature and HTML with the formatted signature, without the active content). The user's real signature was checked locally, outside the repository: 10 images, 8 links, 12 tables and 67 styles preserved.

### Reply and forward (Phase 3, ADR 0012)
- Derived from the original `.eml` in the backend: recipients, subject `Re:`/`Enc:`, `In-Reply-To`/`References` (up to 20, including the root), quote in text (`> `) and in HTML (`<blockquote>`, cleaned HTML). Forwarding does not thread and can carry the original's attachments.
- Bcc only in the SMTP envelope, never in the headers; without To or Cc, `To: undisclosed-recipients:;` (ADR 0015).
- Cc in the SMTP envelope; attachments up to 25 MiB in total; `multipart/mixed` when there are attachments.

### Invites (Phase 3, ADR 0014)
- Read from `text/calendar` or from an `.ics` attachment: REQUEST, CANCEL, REPLY and PUBLISH.
- iTIP REPLY response (RFC 5546/6047) with `PARTSTAT` ACCEPTED, TENTATIVE or DECLINED, only to the organizer, through the SMTP queue and only after the user's click.

## Transport and authentication
- Password or app password, stored only in the OS vault (key `<account uuid>:password`, without the address).
- OAuth 2.0 + PKCE: **postponed** (user decision). Microsoft accounts do not work without it.

## Providers
| Provider | Configuration | State |
|---|---|---|
| Gmail | imap.gmail.com 993, pop.gmail.com 995, smtp.gmail.com 465, app password | **tested** (IMAP + SMTP 465; 14,559 messages, no duplicates). POP3 not tested; "All Mail" linked by X-GM-MSGID |
| GMX | imap.gmx.com 993, mail.gmx.com 587 STARTTLS, copy through APPEND | preset ready; not tested |
| Outlook.com / Microsoft 365 | requires OAuth | not supported |
