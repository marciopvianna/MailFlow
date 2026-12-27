<a href="0016-contacts-from-messages.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0016-contacts-from-messages.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0016: contacts from messages

Status: accepted (2026-12-19). Backlog 3.10.

## Context
The Contacts screen and suggestions while typing a recipient were missing.

## Alternatives
1. Import from Google (People API): requires OAuth, postponed, and sends data outside.
2. Editable address book: one more thing to maintain, not requested by the user.
3. **Projection of the stored messages** (chosen): nothing is typed, nothing leaves the computer and everything can be redone.

## Decision
- `contacts` (migration 0010) is fully rebuilt after each organizing of the conversations. It includes whoever wrote to the user and whoever received from them. People who only appear in third-party copies, the user's own accounts and conversations only in Spam or Trash are left out.
- Name: the one the person used in the most recent email; without it, the one used when writing to them. A name that contains `@` is discarded, because it could be used to disguise the address. Control and invisible characters are removed.
- "People I talk to" (has received something from the user) is the default; "All" includes newsletters and automatic notices.
- Suggestions, up to 8: first the people the user writes to.

## Consequences and limitations
- The same person with two addresses appears twice.
- No photo, phone, editing or groups.

## Evidence
- Unit tests: counting, names, exclusions, filter, pagination, suggestions.
- Copy of the real account's database (release, only counts and times): 14,595 messages, 1,810 contacts, 742 in "People I talk to"; rebuilding everything 63 ms (median of 5); first page 0.1 ms; suggestion 0.3 ms; conversations of the most frequent contact 75 ms. Conversations and messages the same before and after.
