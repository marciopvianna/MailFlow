<a href="0004-ics-invite-calendar.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0004-ics-invite-calendar.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0004: Calendar of invites received by email (.ics)

- **Status:** accepted (user, 2026-12-18)

## Context
The spec lists "full calendar" as an MVP non-goal. The user receives meeting invites as `.ics` attachments / `text/calendar` parts and wants to see them in a Calendar in the sidebar, with the confirmation appearing in the conversation.

## Alternatives
1. Ignore .ics (just a generic attachment): does not meet the request.
2. Full calendar with CalDAV: goes against the non-goal and bloats the core.
3. **Calendar only of invites received by email**, with an iTIP response: chosen.

## Decision
- **Calendar** item in the side rail (it is not a classic mailbox; allowed).
- Views: **List** (upcoming, by day) and **Month** (grid), with an **expanded calendar** that hides the conversation.
- `text/calendar` parser (METHOD REQUEST, CANCEL, REPLY, COUNTER ignored with a notice); respect `UID` + `SEQUENCE` (the highest replaces), `DTSTART/DTEND` with `TZID`.
- Response: iTIP REPLY email (RFC 5546) with `PARTSTAT` ACCEPTED/TENTATIVE/DECLINED, sent through the normal SMTP queue and persisted as `.eml`.
- Received REPLYs update the participant's state and appear as a compact line in the conversation.
- Out of scope: CalDAV, creating events, editing, OS reminders, full recurrence expansion (only the next occurrence + the text of the rule are shown).

## Consequences
- `calendar_events` table (docs/DATABASE.md); parsing crate to be chosen in Phase 3 (evaluate `icalendar`/`ical` for maintenance and license; or an own restricted and tested parser).
- Security: size limit, no URL from the invite opened automatically, text treated as untrusted.
- Phase 0: only the UI with synthetic invites (no sending).
