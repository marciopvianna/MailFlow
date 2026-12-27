<a href="0022-retention-policy.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0022-retention-policy.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0022: Retention policy: remove from the server with a proven backup

- **Status:** accepted, implemented (Phase 4, item 4.6). **Tested only on GreenMail and a fake server.** No real account was used. Blocked on Gmail.

## Context
Spec §9 asks for a policy per account: keep on the server (default), remove after a period or keep only locally. It is the first MailFlow function that deletes something permanently, and the project's priority 1 is not losing emails.

## Alternatives
| Question | Options | Choice |
|---|---|---|
| Without a backup | allow with extra consent (spec §9); **do not offer** | Do not offer. Stricter than the spec: a defect or a broken disk would take the only copy. It can be revisited |
| "Verified and recoverable" | trust the local record; check the size at the destination; **read the copy back** | Read: the pack is opened with the key from the vault and the hash of each message is checked in the same round as the removal |
| IMAP command | `EXPUNGE`; move to the Trash; **`UID EXPUNGE`** | `UID EXPUNGE` (RFC 4315), only with the exact list. Without UIDPLUS, it blocks |
| Gmail | treat as ordinary IMAP; move to the Trash; **block** | Block: the effect of deleting depends on an account option, and GreenMail does not simulate that |
| Counting the period | message date; **when it was stored here** | Stored here: it does not depend on a forgeable header and works the same on POP3 |

## Decision
**Turning it on** requires a completed backup on another disk or on Google Drive, the key confirmed and in the vault, and a confirmation on the screen that shows how many messages the period covers. Periods: 30, 90, 180 and 365 days, or "only on this computer" (0). The first removal only happens a day later; shortening the period restarts that wait.

**Always stay on the server:** unread, starred, drafts, Trash, Spam, messages that another program marked as deleted and those with a user action in the queue.

**Each round** (one per hour, up to 200 messages and 4 packs):
1. Syncs. Any error ends the round.
2. Chooses the messages with a copy in a completed restore point.
3. Reads the copies back. A damaged pack marks the backup with an error and nothing leaves.
4. Rereads the policy and checks the hash of the local `.eml`.
5. On the server: same UIDVALIDITY, current flags and same size; if the size differs, compares the bytes. On POP3, reliable UIDL.
6. Writes the authorization in `retention_removals`, without content.
7. IMAP: `\Deleted` and `UID EXPUNGE` on the exact UIDs. POP3: `DELE` and `QUIT` with a response.
8. Asks the server what left. What stayed loses the `\Deleted` flag.

**Crash in the middle:** the authorization stays "in progress", and the next round checks on the server before anything else, even with the policy already off.

**Nothing changes here:** the message remains in the conversation, in the search and in the folder it was in (`retired_at`).

**These turn the policy off:** disconnecting the account, changing server, user or protocol, and restoring a backup. A restored profile never removes on its own.

## Consequences
- With Google Drive, each round with removals downloads up to 4 packs (about 32 MB each).
- A message refused by some check is only reevaluated after a week.
- "Mark as unread" has no effect on a message that has already left the server.
- "Same disk" compares the drive letter on Windows: two partitions of the same disk pass as different disks.

## Evidence
- `crates/mailflow-engine/tests/greenmail.rs` (`retention_*`), with a real backup in a folder: only the target leaves; the message that another program marked as deleted stays; a star added after the sync holds the message; a damaged backup or local copy holds it; the policy turned off after the plan is respected; a renumbered folder is not touched; a crash in the middle is resolved in both directions; POP3 deletes only what has a copy.
- Fake server without UIDPLUS and fake server with Gmail extensions: no `STORE`, `MOVE` or `EXPUNGE` sent.
- `mailflow-storage` (`retention.rs`): each condition, alone, prevents the choice.
- **Not tested:** real provider, Gmail, proof through the real Google Drive, duration on large mailboxes.
