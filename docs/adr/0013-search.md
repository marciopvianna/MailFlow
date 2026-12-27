<a href="0013-search.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0013-search.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0013: search over real messages

Status: accepted (2026-12-18). Backlog 3.8.

## Context
The Phase 0 search covered title, sender name and body. With real emails, addresses, recipients and attachment names were missing; the active filter was ignored; the snippet came only from the 200-character preview. Text with punctuation (`nome@dominio`) was glued into a single word and never found anything.

## Alternatives
- **Snippet:** (a) store the text in the database and use FTS5's `snippet()`, which would duplicate the text already present in the `.eml` files; (b) read the `.eml` only of the displayed results. Chosen (b).
- **Order:** relevance (`bm25`) or recency. Recency kept, which allows a stable cursor and is what is expected in an email client.
- **Syntax:** expose that of FTS5 or own operators. Own operators: nothing typed becomes FTS5 syntax.

## Decision
- Migration 0008 recreates `messages_fts` with `title, sender, recipients, files, body` and reindexes from the `.eml` files.
- `mailflow-storage::search` interprets the text. All terms are required and the last word matches by prefix. Operators in Portuguese and English: `de/from`, `para/to`, `assunto/subject`, `anexo/filename`, `tem:anexo`, `antes/before` (exclusive), `depois/after` (inclusive), quotes for a phrase. Dates: `31/12/2025`, `2025-12-31`, `12/2025`, `2025`, in the local day.
- The search applies to the chosen account, local folder and server folder. Spam and Trash only come in when the folder is chosen.
- Snippet: if the preview does not show the term, the command reads the `.eml` outside the database lock, for at most 250 ms per page; whatever is left over keeps the preview. The result goes in pieces `{text, hit}`, and the interface marks them without interpreting HTML.
- While there are messages outside the index, the screen says how many are missing.

## Consequences
- The term may be in the quoted history or in the signature, which the conversation leaves out: "Show full text" displays it.
- Only the first 64 KiB of text are searchable. Attachment content is not.
- If the term only appears in the recipient or sender, the snippet is the preview, without a mark.
- No exclusion (`-word`) and no `OR`.

## Evidence
- Unit tests: query, operators and dates, snippet and marking, attachment name, scope by folder.
- GreenMail: address with punctuation in `de:` and `para:`, and attachment name.
- Copy of the real account's database (release, 14,593 messages, only times and counts):
  - full reindexing in 22.0 s (files in the system cache);
  - query with a median of 5.6 to 34.5 ms; the worst case, a single letter (`a`), 71.8 ms (p95 74.8);
  - reading `.eml` files for the snippets of a page of 50: up to 76 ms.
