<a href="0023-export-and-partial-restore.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0023-export-and-partial-restore.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0023: Export `.eml` and restore just a part

- **Status:** accepted, implemented (Phase 4, item 4.7).

## Context
The restore of ADR 0017 builds a whole profile. Whoever lost one conversation does not want to switch profiles. And the emails need to be able to leave MailFlow in an open format (spec §7).

## Alternatives
| Question | Options | Choice |
|---|---|---|
| Partial restore | temporary profile for the user to compare; **add to the profile in use** | Add only what is missing, through the same path as the import (ADR 0018) |
| File names | subject; **date and identifier** | Date and identifier: nothing from the content becomes a file name. The subject goes in the list |
| Format | MBOX; ZIP; **a folder with one `.eml` per message** | `.eml`: original bytes, open in any program |

## Decision
- **Export** a message, a conversation, a MailFlow folder, an account or everything. The bytes are the stored ones, with the hash checked one by one. It goes to a new folder, with `lista.csv` (file, date, account, sender, subject, SHA-256). Fields that a spreadsheet would read as a formula get an apostrophe. Spam and Trash only come in when requested one by one.
- **Partial restore:** the database of the chosen point is opened in a temporary copy, deleted at the end and when the app starts. The user chooses the account and, if they want, searches for the conversation. Only the necessary packs are read.
- The messages go back to the same account; if it no longer exists, to the one with the same address; otherwise, to the local archive. What already exists does not come in again. Nothing is sent to the server.

## Consequences
- The exported folder is not encrypted. The screen says so.
- A message that is in MailFlow's Trash counts as existing: it does not reappear in the list.
- Pin, folder and follow-up do not come back in the partial restore; in the full one, they do.

## Evidence
- `crates/mailflow-engine/tests/export.rs`: identical bytes; a damaged file is left out and counted; an existing folder is never overwritten; with all the files lost, a conversation comes back from the backup, and repeating does not duplicate.
- `crates/mailflow-backup/tests/backup.rs`: partial reading, and damaged pack reported.
