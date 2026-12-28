<a href="0019-server-actions.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0019-server-actions.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0019: Actions on the server: mark, archive, Trash and restore

- **Status:** accepted (user decisions on 2026-12-24), implemented (Phase 4, items 4.5 and 4.10). Tested with GreenMail 2.1.8 and in the app window with a fictional account; not tested on a real account.

## Context
Until now MailFlow only read from the server (ADR 0010). Item 4.5 asks for marking as read, archiving, moving and deleting to the Trash, without breaking priority 1: not losing emails.

## Alternatives
| Question | Options | Choice |
|---|---|---|
| When to run | right away, with the window waiting; **queue in the database** | Queue: works offline and survives closing the app |
| How to move | COPY + `\Deleted` + EXPUNGE; **UID MOVE (RFC 6851)** | Only MOVE. Without it the action is refused, because EXPUNGE can delete someone else's messages |
| Undo | move back (the UID changes); **wait 10 s before sending** | Wait. After that, "Back to the Inbox" in the Trash folder |
| Opening marks as read | **automatic**; only through the menu | Automatic, on the server too (user decision) |
| Archiving in the list | hide by the server state; **app mark** | App mark. By the server state, about 8,500 of the 9,493 real conversations would disappear at once |
| Flags changed on another device | reread everything; **CONDSTORE** | CONDSTORE; without it, only the last 500 in the Inbox |

## Decision
- `server_actions` table (migration 0013): one row per exact target (folder, UIDVALIDITY, UID).
- Write commands in the code: `UID STORE ±FLAGS.SILENT (\Seen)` and `UID MOVE`. There is no EXPUNGE, CLOSE, DELETE or `\Deleted`. The sync still uses `EXAMINE`.
- Different UIDVALIDITY: the action fails (`stale_target`) and the screen goes back.
- The Trash requires the local `.eml` intact, with the hash checked, because many servers empty the Trash by themselves.
- A dropped connection returns the action to the queue, with a wait of 60 s × 2ⁿ up to 1 h. On the retry it first checks whether the UID is still in the folder.
- Gmail: one command per message (X-GM-MSGID), not per label. Archiving is moving from the Inbox to "All Mail".
- POP3 account: refused with an explanation.
- Restored backup: pending actions become cancelled.
- **Archiving takes it off the list** (`archived_through`, migration 0014). The conversation stays in the folders, in the search and in the "Archived" filter, and comes back by itself when a new message arrives.
- **Deleting one message** (the message's "...") uses the same queue; the conversation only disappears when no message is left outside the Trash.
- **Flags from outside (4.10):** each folder stores the `HIGHESTMODSEQ` and asks only for what changed. A local change still in the queue wins over the server's. On Gmail only "All Mail" is read; Gmail without CONDSTORE: nothing is read.
- Coming back from the Trash on Gmail also uses `UID COPY` to put the Inbox label back.
- **Fix made together:** "only in Spam or Trash" now looks at where the message is now. Before, it counted folders the message had already left, and a deleted conversation stayed in the list.

## Consequences and limits
- Archiving on another device does not hide the conversation here.
- Messages of a POP3 account or imported ones cannot be moved or deleted on the server. Marking as read in a POP3 account applies only in MailFlow.
- Restoring takes everything to the Inbox, including sent messages.
- A server that does not say which folder is the Trash or the Archive (SPECIAL-USE): action refused, with a notice. Letting the user choose the folder is missing (backlog 4.11).

## Evidence
- GreenMail: `actions_touch_only_the_chosen_message_and_can_be_undone` and `actions_never_guess_the_target` (neighbor intact, undo, restore, changed UIDVALIDITY, repeated MOVE, damaged `.eml`, wrong password). Flags with and without CONDSTORE, deleting a message and archiving have their own tests. Engine: 21/21; protocol: 5/5.
- Unit tests: Gmail rules, a new decision in place of the pending one, resuming after a crash. Backup: `restored_server_actions_never_run`.
- Copy of the real database (counts only): 14,673 messages, 0 visibility changes; grouping query from 235 to 247 ms (median of 5). Migrations 13 and 14: 7 ms, `quick_check` ok. List 0.18 ms before and after; "Archived" 8.43 ms; checking flags of 14,658 messages 119 ms.
- App window (development build, GreenMail, fictional account): opening marks as read; archive and undo; delete one message, undo and delete for good, with the message checked in the server's Trash. GreenMail does not advertise the Trash, so the folder's role was set in the test database; without that, the refusal with a notice appeared as expected.
- **Not tested:** real Gmail (no write was made on it) and memory with the change.

## Addendum (2026-12-26): star and move to a server folder
- A star is `\Flagged`, through the same queue. Marking puts the star on the most recent message; removing clears the whole conversation. Star and read do not cancel each other.
- Moving to a folder: the user chooses from the list of the account's own folders and has 10 s to undo. On Gmail the other labels stay.
- Evidence: GreenMail `star_and_move_to_a_server_folder`; unit test `gmail_move_keeps_other_labels_and_star_does_not_cancel_read`. **Not tested** on real Gmail.

## Addendum (2026-12-28): several conversations at once
- The same queue and the same exact targets, one batch per conversation. A failure does not stop the others, and the count is shown.
- While the selection enters the queue, nothing leaves (`not_before` one hour ahead). The 10 seconds to undo start when all of it is ready, and undo covers the whole selection.
- "All" uses the ids of the list in use, up to 5,000, including conversations not loaded on the screen. Deleting more than one asks first.
- Each IMAP command carries at most 200 messages.
- Evidence: GreenMail test (`bulk_actions_reach_every_selected_conversation_and_can_be_undone`) and the release app on Windows with 1,500 fictional conversations: marking took 2.3 s and deleting 3.3 s until the list changed; undo brought all of them back; after the time limit the server had the same as the app. Not tested with real accounts.
