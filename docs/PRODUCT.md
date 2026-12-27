<a href="PRODUCT.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/PRODUCT.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# MailFlow — Product (PRD)

**Positioning:** Your email. Your conversations. Your data.
A lightweight, local-first email client that presents received and sent mail as conversations, while keeping every message as an original `.eml` you can open outside the app.

## Personas and scenarios
| Persona | Main scenario | What matters |
|---|---|---|
| Freelancer/consultant | Follows projects and clients by email across 2–3 accounts | Seeing the history of a topic as a conversation; a folder per client; losing nothing |
| User with legacy POP3 | Provider with a small mailbox; has to download and delete from the server | Safe retention, backup verified before deleting |
| Privacy-minded person | Wants email in files of their own, with no mandatory cloud | Portable `.eml`, no telemetry, tracker blocking |
| User with a modest laptop | Heavy clients eat too much RAM | ≤ 150 MB in normal use, startup < 2 s |

## Requirements (summary; details in the spec)
- Unified conversations from several accounts, without mixing identities.
- Sidebar: Conversations, Contacts, Calendar, custom folders, Settings/Accounts, sync indicator. Classic mailboxes only in filters/menus.
- Timeline: received on the left, sent on the right, attachments as cards, quotes collapsed in the presentation only.
- Inline composer; Enter = new line; Ctrl+Enter sends (configurable).
- IMAP and POP3 + SMTP; OAuth when required; credentials in the OS vault.
- Complete, immutable `.eml`; non-destructive export/import.
- Offline FTS5 search.
- Local and Google Drive backup (verified and restorable); sync between devices kept separate from backup.
- Light/dark/system themes; configurable density, font and motion.
- **Invitation calendar (ADR 0004):** meetings received by email (`text/calendar`/.ics) as a list or a monthly calendar, with an invitation card in the conversation and Accept/Maybe/Decline answers sent as iTIP REPLY.

## MVP non-goals
Full calendar (CalDAV, event creation, OS reminders), meetings/video calls, proprietary chat, real-time collaboration, local AI, a MailFlow Cloud server, iOS, extensive business automation, Teams integration.

> Recorded revision: the original spec listed "full calendar" as a non-goal. The invitation calendar is a restricted subset (only invitations received by email and the answers to them), approved by the user on 2026-12-18 — see ADR 0004.

## Acceptance criteria for the desktop MVP
See spec §15 (12 criteria). In addition: .ics invitations displayed and answered correctly with anonymized real fixtures (Phase 3).
