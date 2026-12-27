<a href="0011-conversation-engine.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0011-conversation-engine.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0011: Conversation engine over the real `.eml` files

- **Status:** accepted (Phase 3, 2026-12-18). Tested with GreenMail and on the user's real Gmail account (counts only).

## Context
Phase 2 stores the messages (`.eml` + `mail_messages`), but the interface still read synthetic conversations. The Phase 0 interface already consumes `accounts`, `conversations`, `messages` and `messages_fts` with cursor pagination, filters and search, and was measured and approved that way.

## Alternatives
1. New tables and commands just for real conversations: duplicates queries, pagination, filters and search, and the UI would need another data source.
2. **Projection of the real messages into the existing tables** (chosen): the UI contract does not change; real rows are distinguished by `accounts.mail_account_id`, `conversations.thread_key` and `messages.eml_id`.
3. Group at query time: expensive on every scroll and impossible to paginate by cursor without materializing.

Grouping: (a) only by identifiers (Message-ID, In-Reply-To, References), the linking part of Zawinski's algorithm; (b) also by normalized subject, like Gmail. Chosen (a): an equal subject does not prove that it is the same conversation ("Hello", "Meeting"), and joining wrongly hides a message inside another conversation. The subject can come in later as a suggestion, never as an automatic join.

## Decision
- Crate `mailflow-threading`: pure function `thread(items) -> threads` with union-find. Conversation key = root cited by the oldest message (or its own Message-ID); stable when replies arrive.
- Migration 0005: links above, `messages.indexed`, and in `mail_messages` the extracted fields (refs, recipients, preview, first attachment, `extract_v`).
- `Engine::index_account`, in three resumable stages:
  1. extract from the `.eml`, read and checked by SHA-256 without holding the database;
  2. group the account and write the projection in one transaction (`threads_apply`), preserving pin, folder and follow-up by the key;
  3. index the text in the search (contentless FTS5, up to 64 KiB of text per message).
- Messages with some location outside Spam, Trash and Drafts, and those sent by the app, go into the conversations. The local copy of a sent message and the server's copy with the same Message-ID become a single message (the server's stays).
- `messages.body_text` stores only the preview (200 characters without quoted lines). The full text is read from the `.eml` when the conversation is opened (`messages_page`), outside the database lock. The formal HTML is left to the isolated viewer (ADR 0009).
- It runs after each sync and when the app opens (one per account at a time). The events `mail_index_progress` and `conversations_changed` carry only counts.
- With the first real account, the synthetic data is deleted (accounts, conversations, messages, invites, search entries and the generator's folders without a user subfolder). The generator only runs in a profile without a real account.

## Consequences
- A message that leaves the projection (went to the Trash) disappears from the list and the search; the `.eml` stays.
- Flags are not updated after the download (no CONDSTORE): "unread" reflects the state at download time.
- Messages without a Message-ID or references stay alone.
- Recalculating the whole account at each sync costs a read of `mail_messages` and a transaction; measure with large accounts.
- Participants are comma-separated text (a name with a comma splits in the context panel).

## Evidence
- Unit tests: `mailflow-threading` (6), conversation plan (4), projection and cleanup (2), MIME extraction (1).
- GreenMail: `conversations_from_synced_mail_are_grouped_and_stable` (2 conversations, 3 messages, my reply does not count as unread, preview without the quote, search, second run without changes).
- Real Gmail account (2026-12-18, release build, counts only):
  - **Volume and time:** 14,582 `.eml` files extracted, 9,422 conversations, 14,579 messages, all indexed in the search, in **about 110 s** (extraction ~95 s, grouping and writing < 10 s, search ~10 s).
  - **Distribution:** 8,220 conversations of 1 message, 609 of 2, 210 of 3, 98 of 4, 226 of 5 to 19 and 59 of 20 or more. The largest has 143 messages over 645 days, and all cite the same root.
  - **Lone replies:** 714 replies were left without a conversation because the cited message is not in the account. Gmail would join them by subject; here they stay alone, by decision.
  - **Checks:** 0 messages without a Message-ID, 0 dates in the future, 0 synthetic leftovers.
  - **Memory** after indexing: **98.5 MB** (7 processes, private working set).

## Addendum (2026-12-18): conversational text
User request: in the conversation, only the text that the person wrote, without a signature or email headers.
- `mailflow-mail::clean::conversational` removes link annotations, quoted history (De/Enviada/Para headers, "Em … escreveu:", "On … wrote:", "Mensagem original", forwards, `>` lines) and the signature (`-- `, closings, "Enviado do meu…", confidentiality notices, final contact lines and paragraph).
- When in doubt it keeps the text. A message that would become empty comes back whole. A forward without a comment shows the forwarded content.
- Used in the list preview (`EXTRACT_V` 2, automatic re-extraction) and in the conversation body. "Show full text" reads the `.eml` on demand (`message_full_text`); nothing is deleted.
- Measured on the real account (local diagnostics, counts only, 14,579 messages):
  - 76.7% cleaned; the displayed text dropped to 12.6% of the original characters;
  - leftovers detected: De/Para header 0.9%, "escreveu/wrote" 0.2%, `>` line 0.1%, link 0.1%, closing in the last 3 lines 1.1% and phone in the last 3 lines 2.9%;
  - no message became empty.

**Fix (2026-12-24): generator signature with icons.** In the text version, the icons turn into their names (`linkedinfacebook`, `mobilePhone`, `emailAddress`), and the signature appeared as conversation text. The cut now starts at the first `mobilePhone`/`emailAddress` alone on a line, or at the social network names right above it. Limit: if the template has no icons above the name, the name and job title remain visible, because there is no way to distinguish them from the person's text. `EXTRACT_V` 4 redoes the previews. When the text ends in the joined icons (`linkedinfacebook`), the cut is there. Evidence: unit tests with fictional data and the real account, counts only: of the 30 messages with an icon name in the preview, 23 became clean and 7 are only the signature, kept whole by the rule of never emptying.

## Addendum 2 (2026-12-18): server folders and labels as filters (backlog 3.3)
Project rule 4: Inbox, Sent, Spam, Trash etc. do not go in the sidebar; they stay in filters.

### Alternatives
- **Server folders in the sidebar, as in a classic client.** Discarded by rule 4.
- **Spam and Trash outside the conversations (as before), with the filter showing only what is already in them.** Discarded: filtering by Spam or Trash would always show nothing.
- **Chosen:** Spam/Trash messages go into the grouping. A conversation formed only by them gets `hidden = 1`: it disappears from the default list and search and appears when filtering by the folder.

### Decision
- In a visible conversation, a message that is only in Spam or Trash stays out of the timeline, as before. So deleting a reply on the server takes it out of the conversation.
- Folder filter (`ConversationQuery.mailbox_id`): conversations with some message present in that folder, combinable with the quick filters and the local folders.
- "All Mail" (`all`) does not appear in the menu, because it is equivalent to the default view.
- "Starred" (`flagged`) is virtual on Gmail and is not synced. It filters by the star flag recorded at download.
- Names: system folders appear in Portuguese. Labels are decoded from modified UTF-7 (RFC 3501 §5.1.3), without the `[Gmail]` container and with the levels joined by " › ". The raw name remains the identity.
- Commands `server_folders` (with counts, reloaded each time the menu opens) and `conversation_folders` (context panel, "On the server" line).

### Consequences
- Flags and folders reflect the state at download (no CONDSTORE or label reconciliation). Moving, archiving and marking on the server are left for Phase 4.
- Filtering by the Trash does not show the deleted reply of a conversation that is still visible. Its `.eml` remains stored.
- Messages only in Drafts remain outside the conversations (the composer will take care of them).

### Evidence
- Unit tests:
  - `decodes_modified_utf7_names` (including the RFC example);
  - `labels_mailboxes_for_display`;
  - `spam_only_threads_are_hidden_and_trashed_replies_leave_visible_threads`;
  - `server_folders_filter_and_hide_spam_only_conversations` (default list, filters by Spam, star and label, search, counts, conversation folders).
- GreenMail: `spam_only_conversation_is_hidden_until_filtered`, with a folder with an accented name coming from the server. The engine's 11 integrations passed 3 times in a row in parallel.
- Local copy of the real Gmail account's database (release build, counts only):
  - 9,431 conversations, 2 hidden (Trash only);
  - reindexing in 0.34 s;
  - folder menu (16 folders) in 38 ms median and 40 ms p95;
  - first filtered page between 0.1 and 12.4 ms median (the largest folder has 5,377 conversations);
  - default list in 0.1 ms;
  - folders of 50 conversations in 0.6 ms.
