<a href="0026-device-sync.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0026-device-sync.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0026: Sync between devices

Status: accepted on 2026-12-26, with the user's authorization to advance from Phase 4 to 7 without waiting for the gates. **The Phase 5 gate was not approved**: use on two real computers and on the real Google Drive is missing (docs/PENDING_TESTS.md).

## Context
Spec §11 asks for immutable events, logical ordering, deterministic conflict resolution and a single primary device on POP3 accounts, without copying SQLite and without depending on a server of our own.

## Alternatives
| Point | Options | Choice |
|---|---|---|
| Transport | own server; peer to peer; **shared folder or Google Drive** | reuses the backup's `Destination`, requires no resident process or open port |
| Data | copy SQLite; CRDT library; **registers with the last logical operation** | the data is a few independent fields; it does not justify a dependency |
| Finding a local change | trigger in each command; **compare the screen with the last current value** | a new command that forgets the trigger does not lose a change; cost measured below |
| Draft edited in two places | the last one wins; **keep both** | text written by the user does not disappear |
| Key | the backup's; **its own** | whoever joins the sync does not get the whole backup |

## Decision
- Crate `mailflow-sync` (files and round) and `mailflow_storage::sync` (registers, conflicts and projection). Protocol in docs/SYNC_PROTOCOL.md.
- These travel: app folders; pinned, follow-up, archived and folder of each conversation; drafts; senders with images allowed; read and unread for POP3; who receives each POP3 account; device names; and, if turned on, the `.eml` files of POP3 accounts, imported ones and those sent through a POP3 account.
- These do not travel: passwords, accounts, appearance, draft attachments (the name appears, as missing) and `.eml` files of IMAP accounts, which each device fetches from the server.
- **POP3:** only the primary device downloads and only it can apply retention. Switching is one click on "Receive here". The other already knows the UIDLs, so it does not download again.
- **Retention (ADR 0022):** with sync on, an IMAP account removes nothing, because the others read from there. A POP3 account only removes with everything published, the last round successful and on this device. The backup conditions still apply.
- A sent message reaches the others as a stored message. It does not go through the queue: no event sends email.
- A restored database, or a copy of the profile in use, gets a new identity in the first round; repeating the numbering would make the others ignore the changes.

## Consequences and limits
- Removing a device is cooperative: it stops when it connects. It does not delete what is already on it or change the key. Lost device with the key in the vault: create another sync.
- The shared place only grows in messages; event batches are consolidated. Leaving does not delete the files there.
- A message sent through an IMAP account whose server did not keep a copy stays only where it was sent.
- With the composer open on a draft that arrives changed, saving afterwards writes over the received version.
- Response to an invite (`invite.responded`) does not travel as an event: the other device reads it from the response email, when it is on the server.
- A round every 2 minutes while the app is open; on Drive, one listing per round.

## Evidence
- `crates/mailflow-sync/tests/devices.rs`, 14 scenarios with 2 or 3 profiles: out of order, repeated, folder created twice, delete against rename, simultaneous draft, crash at each destination operation, file damaged or with another device's name, consolidation, late device, removed, restored database. Random work of 3 devices converged in 60 of 60 seeds.
- `mailflow-drive`: two devices through the **simulated** Drive, next to a backup, without one finding the other.
- Two real windows on Windows 10, with GreenMail and a local folder: create, refuse a wrong key, join, folder and pin in both directions, remove and leave.
- Looking for changes in a synthetic mailbox of 15 thousand conversations, with 5.9 thousand synced values: 224 ms the first time; with no change, median of 77 ms and worst of 92 ms (9 rounds, test build).
- **Not tested:** two different computers, network folder, OneDrive or Syncthing, real Google Drive, Linux and Android.
