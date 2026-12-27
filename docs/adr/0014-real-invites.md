<a href="0014-real-invites.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0014-real-invites.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0014: real invites and iTIP response

Status: accepted (2026-12-19). Backlog 3.9. Details ADR 0004.

## Context
The Phase 0 Calendar and invite card used synthetic data. What was missing: reading the `text/calendar` of the `.eml` files, deciding which version of each event is valid and sending the response.

## Alternatives
- **Reading the `.ics`:** (a) generic iCalendar library; (b) own reader, restricted to what the screen shows or the response needs. Chosen (b): the content is untrusted, the subset is small and the limits are explicit. Dates use `chrono`.
- **Time zone:** (a) embed the IANA database; (b) use the `VTIMEZONE` rules of the file itself. Chosen (b). Without a rule, the time assumes the computer's time zone and the card says so.
- **Invite state:** (a) table maintained per received event; (b) projection recalculated from the messages. Chosen (b): the arrival order does not matter and everything can be redone from the `.eml` files.

## Decision
- `mailflow-mail::ical` reads REQUEST, CANCEL, REPLY and PUBLISH. Limits: 1 MiB per file, 200 participants, texts of 500 characters.
- `calendar_parts` stores what came in each `.eml`; `invites` is the projection, one row per message (migration 0009). `EXTRACT_V = 3` rereads each `.eml` once.
- An event is (UID, occurrence, **organizer**). A message with the same UID and another organizer becomes another event: it does not change or cancel the original.
- The highest `SEQUENCE` wins; a tie is decided by `DTSTAMP` and date. A new version asks for a response again.
- A participant's response only counts if the sender of the email is that participant.
- Responding sends `multipart/alternative` (text + `text/calendar; method=REPLY`) to the organizer, through the normal queue, with `In-Reply-To`. No signature. The card shows the real result of the sending: accepted by the server, queued or uncertain. Refused by the server does not count as a response.
- Nothing is sent without a click. The card shows the destination address before the click. There is no read confirmation or automatic response.
- Received and sent responses appear as a compact line; the email text opens in "View message".
- Only an open invite, not cancelled, not replaced and not over, asks for a response.

## Consequences and limitations
- Of a series only the next occurrence appears, recalculated when the conversations are organized. RDATE and frequencies below a day are not read. Exceptions inside the same file are ignored (those sent in their own message count).
- The response applies to the event or the whole series of the message, not to a chosen date.
- COUNTER (proposal of another time) appears as a notice in the conversation, with who proposed it and the time; it does not change the event or respond. ADD, REFRESH and DECLINECOUNTER are ignored without a notice; the message remains in the conversation and in the original.
- The email sender is not authenticated by the app (SPF/DKIM are up to the provider). Whoever forges the organizer's address can change the invite, as in other readers.
- Invites in conversations only in Spam or Trash do not appear in the Calendar.
- No CalDAV: accepting here does not create the event in Google Calendar or in another calendar.

## Evidence
- Unit tests: reading, time zones, recurrence, limits, versions, forged cancellation and response, screen rules.
- GreenMail: the invite arrives, appears in the Calendar, the response goes out through the queue, enters the same conversation and reaches the organizer with the correct UID, SEQUENCE, PARTSTAT and In-Reply-To.
- Interface with fictional data: accepted, uncertain, refused by the server, cancelled, replaced, over, all day; light and dark.
- Copy of the real account's database (release, only times and counts): 14,597 `.eml` files reread in 11.5 s (files in the system cache), 0 unreadable, conversations and messages the same before and after; 412 invites, 327 in the current version, 24 marked as cancelled. 406 of the 409 messages that mention `text/calendar` had the calendar read; the other 3 have no UID, without which it is not possible to track or respond.
- **Not tested:** response sent from a real account and acceptance of the response by Google Calendar and Outlook.
