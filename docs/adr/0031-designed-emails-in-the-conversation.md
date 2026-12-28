<a href="0031-designed-emails-in-the-conversation.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0031-designed-emails-in-the-conversation.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0031: Designed emails in the conversation

Status: accepted on 2026-12-27. The user chose option A of the mockup ("Montado na conversa").

## Context
In automatic notices, newsletters and offers, the design is part of the content. The conversation showed only their text, and "View original" squeezed the tables on the phone, one letter per line. Links did not open anywhere in the app.

ADR 0009 rules stay: iframe with `sandbox=""`, no scripts, no network and nothing from the HTML through the IPC. Without scripts, the app does not know the height of the content nor that someone clicked a link.

## Which emails
Two signs are required: an **automatic sending** header (`List-Unsubscribe`, `List-Id`, `Feedback-Id`, `Precedence`, `Auto-Submitted`) or a `no-reply` address, and **tables or images** outside the quoted history. Discussion lists and replies need three tables or more, because people's signatures also have tables. When in doubt, the message stays as text. The choice is made when reading the `.eml`, with nothing new in the database, and "⋯" switches between the design and the text.

## How to know the height
| Option | Assessment |
|---|---|
| `allow-scripts` or `allow-same-origin` | weakens the isolation of ADR 0009 |
| Fixed height with its own scroll | two scrolls on the phone |
| **CSS queries** (`@container`) | chosen: an element with the size of the content has about 200 height ranges, and only one applies. It asks for an image at `/height/<view>/<px>`, and the backend learns the height |

If the measurement does not come, the email scrolls inside its own frame. At most 12 measurements are accepted for each opening, against an email whose height follows the height of the frame.

## Links
- Each `http`/`https` link becomes `/link/<view>/<number>`. The address does not go in the document. Other schemes (`file:`, `javascript:`, `mailto:` and so on) are removed.
- The click is a request to the viewer itself, answered with 204: the frame does not navigate. The window gets an event with numbers only.
- The window asks the backend for the address, shows the site and the full address, and only opens the browser after a yes. The backend reads the address again from the `.eml`; the window never sends one.
- "Unsubscribe" opens the company's page (`List-Unsubscribe`, HTTPS only), also after asking. Nothing is sent by the app.

## The CSP changed
`img-src` now allows, besides `data:`, the `/height/` path of the viewer. The path accepts only numbers and does not reach the network.

## Confirmations
Testing the question about links showed that the app's confirmations had not appeared since 2026-12-18: the Tauri dialog plugin replaces `window.confirm` with an asynchronous function, and `if (confirm(…))` was always "yes". This covered deleting a folder or a draft, disconnecting an account, resending an uncertain message, sending without a subject and pinning a certificate. They now use a question of the app itself (`lib/ask.ts`), and a test refuses the browser's `confirm`.

## Consequences
- Each designed email on the screen is one more document in the WebView, so memory goes up while it is visible.
- The background is the email's, usually white, also in the dark theme.
- An email with fixed widths that do not shrink scrolls sideways inside the frame.

## Evidence and limits
Windows, 0.6.0 build, fictional emails, WebView2 with real clicks:
- A CI notice and a shop offer appeared as designed, at the exact height, at 1280 px and with the conversation at 334 px. The offer opened cut at 480 px, with its 2 remote images blocked.
- A link opened the right address in the browser only after the yes. Cancel opened nothing. Same question in the "View original" window.
- A hostile email (`javascript:`, `file:`, forged measurements, `<meta refresh>`, script) stayed inside its frame, with 420 px and its own scroll.
- A person's message with a signature in tables stayed as text.
- Disconnecting an account, discarding a draft and sending without a subject asked again; Cancel kept everything.
- `scripts/selftest-isolation.ps1` passed: 0 requests and 0 IPC calls with the isolation, 19 and 1 in the control.
- App with the conversation and the "View original" window open: 118 MB of private memory (a single reading, not a benchmark).

Android, x86_64 build in the emulator: the notice and the offer fit the width at the right height, the offer opened cut, the hostile email stayed contained and the personal one stayed as text. Links and "Unsubscribe" asked first and opened Chrome. The Back button counts as Cancel, and also leaves the conversation. The first test had shown the card narrow and cut on the right; it now uses the whole width.

Not tested: real emails, Linux, a physical phone.
