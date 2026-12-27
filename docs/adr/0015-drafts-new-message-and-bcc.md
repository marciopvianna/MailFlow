<a href="0015-drafts-new-message-and-bcc.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0015-drafts-new-message-and-bcc.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0015: new message, drafts and Bcc

Status: accepted (2026-12-19). Backlog 3.7. Completes ADR 0012.

## Context
The composer only replied and forwarded, and the draft existed only while the app was open.

## Alternatives
- **Where to store the draft:** (a) in the server's Drafts folder; (b) as a local `.eml`; (c) in a database table. Chosen (c). (a) requires writing and deleting messages on the server at each pause in typing, which the policy of not removing anything remotely does not allow yet. In (b), `.eml` files are immutable and a draft changes all the time.
- **Draft attachments:** (a) copy the files; (b) store the path. Chosen (b): no hidden copies. If the file disappears, the app says so when reopening.
- **Bcc:** (a) `Bcc` header in the stored copy; (b) only in the SMTP envelope. Chosen (b): the transmitted copy and the stored one are the same bytes, and a forgotten `Bcc` would expose people.

## Decision
- `drafts` table (migration 0010). It saves 0.5 s after the last key, when switching screens and when closing the window with the app's button. A draft without content is deleted.
- The draft stores mode, message replied to and recipients. When reopening, the stored ones apply, not the mode's defaults: a reply to one person does not come back addressed to everyone.
- The writes follow a queue. The draft is written in full before sending, and the backend only deletes it after the message is in the queue with the `.eml` written. If sending fails, the draft remains.
- A conversation shows its most recent draft. All of them are in More, Drafts (the sidebar gets no new item).
- A new message takes the place of the conversation and uses the same send queue. With more than one account, the From field chooses who sends.
- To, Cc and Bcc go into the envelope, each address once. With only Bcc, the `To` header carries `undisclosed-recipients:;`.
- Before sending, the app asks if the text mentions an attachment and there is none, and if the new message has no subject.

## Consequences and limitations
- Drafts belong to this computer: they do not appear on the phone or in webmail, and the ones from there do not appear here.
- Closing with Alt+F4 can lose up to 0.5 s of typing.
- Whoever received it in Bcc does not appear in the sent message; the information stays only in the local send queue.
- Plain text message. Formatting of the typed text does not exist.

## Evidence
- Unit tests: saving, limits, write queue (nothing is written after sending), Bcc outside the headers.
- GreenMail `bcc_is_delivered_and_never_shown`: the message reaches whoever is in To and in Bcc, once each, without the hidden address in any of the copies.
- Interface with fictional data: write, close, reopen, fail, resend and switch conversations with a reply to one person.
- **Not tested:** sending a new message and with Bcc from a real account.
