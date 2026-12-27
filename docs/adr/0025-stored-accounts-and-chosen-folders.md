<a href="0025-stored-accounts-and-chosen-folders.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0025-stored-accounts-and-chosen-folders.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0025: stored accounts and chosen folders

- **Status:** accepted (2026-12-26). Revises the sentence "Removing an account only disconnects it" of ADR 0010 and closes the pending item about the local account in ADR 0018.

## Context
Disconnecting an account keeps the messages. When connecting the same mailbox again, MailFlow created another account, downloaded everything again and repeated each conversation in the list. There was also no way to take what was imported off the list. And, when the server does not say which folder is the Trash or the Archive, deleting and archiving were refused with no way out.

## Alternatives
- **Repeated conversations:** joining the two accounts afterwards would require moving files and redoing identities. Chosen: the same mailbox (protocol, server and user) goes back to the same account.
- **Removing imported messages:** deleting the files goes against priority 1, because it may be the only copy. Chosen: take off the list, reversible.
- **Trash without an indication:** guessing by name ("Trash", "Lixeira") goes wrong in another language and moves email to the wrong place. Chosen: the user chooses it.

## Decision
- Connecting a mailbox that has already been here reactivates the account, with folders, pinned conversations and signature. A mailbox already connected does not come in twice.
- On return, whatever was waiting in the server queue is cancelled, and stopped sending becomes "failed", for the user to decide. Automatic removal from the server remains off.
- `conversations.hidden` becomes a mask: 1 = only Spam or Trash; 2 = account off the list. It applies to disconnected accounts and to imported messages. Off the list is also out of the search and contacts. Importing more brings the imported messages back to the list.
- `mailboxes.user_role` (migration 0016) stores the choice. What the server says takes precedence. The Inbox and folders with another role cannot be chosen.

## Consequences
- Changing the server address or the protocol creates another account, with repetition. Taking the old one off the list solves it.
- There is no way to delete from disk through the interface.
- Conversations that are only in the folder chosen as Trash leave the list.

## Evidence
Tests on GreenMail, which does not report roles: account reconnected without downloading anything, old deletion that does not go out, a choice that survives the sync, archive and delete to the chosen folders. Database and import tests for the rest. Not tested on a real account.
