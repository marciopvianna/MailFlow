<a href="0012-reply-and-forward.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0012-reply-and-forward.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0012: reply, reply to all and forward

- **Status:** accepted (Phase 3, 2026-12-18). Tested on GreenMail; **not tested** yet on the user's real account (sending depends on them).

## Context
The conversation composer had been disabled since Phase 0. Replying needs to keep the conversation together for the recipient too. That requires the `In-Reply-To` and `References` headers and the quote that readers expect. Forwarding carries the original's attachments. By the project's rules, the UI does not access the database or files, and attachment bytes do not go through the IPC.

## Alternatives
1. The UI builds headers and quote from what it already displays: it does not have the full text, the HTML or the IDs, and we would be trusting data coming from the screen.
2. No quote, like a chat: the recipients (Gmail, Outlook) see a loose reply, without history. That departs from the formal format requested.
3. **The backend derives everything from the original `.eml`** (chosen). The UI sends only the source message, the mode, the edited recipients, the subject, the text and the attachment identifiers.

For attaching: `<input type=file>` would send the bytes through the IPC; the dialog plugin exposed to the UI would give it arbitrary paths. **Chosen:** the dialog is opened by the backend (`tauri-plugin-dialog`, called in Rust). The UI receives an identifier, name and size; the path stays in the backend, and no plugin permission is granted to the UI.

## Decision
- `mailflow_mail::compose::prepare(raw, mode, me)`:
  - **recipients:**
    - Reply goes to Reply-To, or to From. If the message was sent by me, it goes to whoever received it.
    - Reply to all adds To and Cc in Cc, without the own address and without repeats.
    - Forward starts without recipients.
  - **subject:** `Re:` or `Enc:`, without stacking prefixes (accepts `RES:`, `Fwd:` etc.);
  - **threading:**
    - `In-Reply-To` = Message-ID replied to;
    - `References` = the original's chain plus that Message-ID, up to 20 (keeps the root);
    - Forwarding carries no threading headers (it becomes a new conversation, as in Gmail);
  - **quote:**
    - text: "Em dd/mm/aaaa hh:mm, Nome <e-mail> escreveu:" and lines with `> `;
    - HTML: the original cleaned by the same outgoing cleanup as the signature, inside a `<blockquote>`;
    - Forwarding uses the "---------- Mensagem encaminhada ----------" block with De, Data, Assunto, Para and Cc.
- Order when sending: typed text, signature, quote. With a quote or an HTML signature, the message is `multipart/alternative`; with attachments, `multipart/mixed`. Cc goes in the SMTP envelope. Sum of attachments up to 25 MiB.
- After sending, the conversations are reorganized as soon as the account is free (`spawn_index_soon`), so that the reply appears in the conversation. The timeline hides the quote: the text cleaner already cuts the history.
- UI (`Composer.svelte`):
  - Reply, Reply to all and Forward modes, also on each message;
  - To, Cc and Subject fields (the latter only when forwarding), attachments and the option to include the original's attachments;
  - Ctrl+Enter sends;
  - the sending state is shown without promising delivery ("accepted by the server", uncertain, failed, queued).

## Consequences
- Persistent drafts, new message and Bcc came later: ADR 0015.
- Inline images (`cid:`) of the original are not reattached in the HTML quote.

## Evidence
- `compose` unit tests (8): recipients, Reply-To, reply to own message, forward with an attachment, prefixes, clean quoted HTML and References limit. `mime::build` with Cc, In-Reply-To, References and an attachment.
- GreenMail `reply_threads_quotes_and_attaches`:
  - the sender receives `Re:` with the right `In-Reply-To`, the quote and the attachment;
  - in the account of whoever replied, original and reply are in a single conversation, and the preview shows only "Minha resposta".

## Addendum (2026-12-18): reply to all is the default
- User decision: writing in the conversation replies to everyone. "Reply" and "Forward" are in the "⋯" button next to the attachment and in the menu of each message, with the default indicated.
- Risk: a personal reply going to everyone by mistake. Containment: the mode and the recipients are in sight before sending (without them in sight, Send is disabled), and the session's draft keeps mode and recipients, not just the text.
