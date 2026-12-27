<a href="0009-isolated-viewer.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0009-isolated-viewer.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0009: Isolated viewer and WebView without network

- **Status:** accepted (Phase 1, 2026-12-18). Validated in WebView2 (Windows); WebKitGTK **not tested**.

## Context
Email HTML is untrusted: no scripts, no navigation, no remote resources, no access to the IPC (spec §12). The Tauri 2 documentation does not say whether the IPC is injected into iframes; the spec asks for real validation in the WebView.

## Alternatives
1. Insert sanitized HTML into the main page: any sanitizer failure gives access to the IPC.
2. Separate window/WebView just for content: strong isolation, but one more rendering process (memory).
3. **Iframe with `sandbox=""` served by our own protocol (`mfview`) with a response CSP, plus a WebView without network** (chosen). The sanitizer (Phase 3) becomes an additional layer, not the only one.

## Decision
- `mfview` responds with `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src 'none'; media-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'; sandbox`, `nosniff`, `no-referrer`, `no-store`. The content never goes through the IPC.
- Iframe with `sandbox=""` (no scripts, forms, pop-ups, top navigation; opaque origin).
- **Release: the WebView runs without network** (`--proxy-server=http://0.0.0.0:1 --proxy-bypass-list=<-loopback>`). The UI only uses intercepted protocols (`ipc`, `asset`, `mfview`), which do not go through the network stack. Debug keeps the network because `tauri dev` loads the UI from Vite. For this, the window is now created in `setup` (`create: false`).
- External images confirmed by the user (Phase 3) must be fetched by the backend and served through `mfview`, never by the WebView directly.

## Findings of the real test (WebView2, 2026-12-18)
| Mode | Layers | Requests | Preconnections | IPC |
|---|---|---|---|---|
| `isolation` | sandbox + CSP + no network | 0 | 0 | 0 |
| `isolation-layers` | sandbox + CSP | 0 | **1** | 0 |
| `isolation-control` | none | 17 | 0 | **1** |

- Without the sandbox, an iframe on the `mfview` origin **receives Tauri's IPC and runs commands** (control). The `sandbox` is mandatory.
- With only sandbox + CSP, a nested `<iframe>` with a remote URL causes a Chromium **TCP preconnection** before the CSP (no HTTP request, but it reveals the IP and the moment of opening). Isolated by bisection: meta refresh, CSS, `@import`, images, `srcset`, prefetch, dns-prefetch, form and `_top` link do not open a connection. Blocking the network eliminates the preconnection.
- Consequence for Phase 3: the sanitizer must remove `iframe`, `frame`, `object`, `embed` and remote URLs, and the self-test remains mandatory at each WebView2 update.

## Evidence
`scripts/selftest-isolation.ps1` (fixture `apps/desktop/src-tauri/selftest/isolation.html`, local TCP spy and canary command). Result above. It does not run in CI (requires a desktop session).

## Addendum (Phase 3, 2026-12-18): "View original" and the sanitizer

**Context.** The user asked for, on each message of the conversation, a view of the formal email (HTML) in its own window, as in Gmail. The timeline still shows only the conversational text (ADR 0011).

**Alternatives.**
1. Show the HTML inside the timeline: each bubble with an iframe costs memory and breaks reading as a conversation.
2. Dialog inside the main window: simple, but it does not allow comparing with the conversation side by side or moving it to another monitor.
3. **One window per message (`original-<id>`), with the usual isolated iframe** (chosen). The window is the same page (`index.html?original=<id>`), with the same folder and the same WebView2 arguments as the main one (`webview_env`). This avoids error 0x8007139F and keeps the WebView without network in the release.

**Decision.**
- `mfview` serves `/message/<id>` through the **asynchronous protocol**. The database lock only fetches the path of the `.eml`; reading, checking the SHA-256 and sanitizing happen outside the window's thread. The response has the same CSP, `nosniff`, `no-referrer` and `no-store`.
- The sanitizer `mailflow_mail::html` (ammonia 4):
  - keeps basic tags plus `style`, `font` and `center`, and presentation attributes;
  - removes `href`, because links do not navigate in the isolated iframe;
  - converts `cid:` to `data:` from the MIME parts: only bitmaps (no SVG), up to 2 MiB per image and 12 MiB in total;
  - removes remote `src`/`srcset` and neutralizes `url()`, `image-set()` and `@import`, also inside `<style>`, counting what it blocked;
  - cuts the body at 4 MiB of HTML or 2 MiB of text.
  Plain text goes escaped in a `<pre>`.
- Only the headers and the attachment list go through the IPC (`message_original_meta`), and only to the window that asked. The body never goes through the IPC.
- The `default` capability now applies to `main` and `original-*` (only `core:default`).

**Consequences.**
- Each open window is one more WebView in the same browser process (measure).
- Links are not clickable in the original.
- External images appear as blocked, with a count. Loading them after confirmation is still pending (backlog 3.4): they must come through the backend, via `mfview`, never through the WebView.

**Evidence.**
- Sanitizer unit tests (9).
- `scripts/selftest-isolation.ps1` after the change to the asynchronous protocol: `isolation` with 0 requests, 0 preconnections and 0 IPC; `isolation-control` with 19 requests and 1 IPC (the detector works).
- Local diagnostics over the 14,580 messages of the real account (counts only):
  - 14,090 with HTML; 0 panics;
  - median of 0.7 ms, p95 of 17 ms, p99 of 37 ms and maximum of 98 ms per message;
  - 263,136 remote images blocked in 10,995 messages;
  - in the final document, 0 `<script`, `on*` handlers, frames/objects, forms, SVG and attributes with a remote URL. The remaining 35 occurrences of "http"/"url(" are visible, escaped text.

## Addendum 2 (Phase 3, 2026-12-18): external images after confirmation

**Context.** The user opened an email with a formatted signature and the 20 images appeared broken. They expect to see them in the original. By this ADR's rule, the WebView has no network; a confirmed remote resource has to be fetched by the backend.

**Alternatives.**
1. Allow `img-src https:` in the `mfview` CSP: the release WebView has no network, and allowing it would require opening the window's network, losing the main isolation layer.
2. Proxy in `mfview` (`/remote?u=`): each image becomes a request to the protocol. The CSP would have to be opened to the `mfview` origin, and the source URL would be exposed in the page.
3. **The backend downloads the images and embeds them as `data:` in the document** (chosen). CSP, sandbox and WebView stay the same.

**Decision.**
- By default, nothing loads. The window shows how many images were blocked and offers **"Load images"** (this time only) and **"Always load from <sender>"**, stored in the `image_senders` table (migration 0006, only the address and the date). For a trusted sender, the window already opens with the images, with the option to undo.
- `mailflow_mail::remote` (ureq 3, rustls with the same `ring` provider and the system certificate validation already used in IMAP):
  - only http/https, no proxy, up to 3 redirects;
  - 10 s per image and 20 s in total, 6 in parallel, at most 100 URLs;
  - a resolver that discards loopback, private addresses, link-local, CGNAT, multicast and reserved ones, also applying to redirects (no SSRF on the local network);
  - no cookies or Referer, generic User-Agent;
  - only bitmaps recognized by their bytes (PNG, JPEG, GIF, WebP, BMP, ICO); SVG and other types are refused;
  - up to 5 MiB per image and 25 MiB in total; no URL goes to a log.
- Images in CSS `url()` remain blocked; `srcset` is always removed, because `src` is enough.
- The signature preview gets the same button.

**Consequences.**
- Loading tells the sender that the email was opened (IP and time), as in any reader; the window text says so.
- The document gets larger with the embedded images, but it is served once per opening, with `no-store`.

**Evidence.**
- Unit tests: local and private addresses refused, bitmap recognition by bytes, non-http URL and `localhost` refused, partial replacement (`sanitize_with`) and `image_senders` round trip.
- Network test (`--ignored`): a public PNG becomes `data:`; SVG and 127.0.0.1 do not.
- `scripts/selftest-isolation.ps1` repeated after the change.

## Addendum 3 (2026-12-27): people's signatures in the conversation panel

**Context.** The user wants to see, in the conversation details, each person's signature, with the data separated and the option of seeing it as it was sent.

**Alternatives for the sent version.**
1. Look for each program's markers (`gmail_signature`, `Signature`): desktop Outlook does not add any.
2. Open the whole email: already exists in the message's "View original" and does not fit in the panel.
3. **Cut the already sanitized HTML** between the first and last line of the signature found in the text (chosen). It works for any program.

**Decision.**
- `mailflow_mail::signature` reads the text of each person's newest message (up to 5 per person and 40 per conversation) when the panel opens. Nothing is written to the database.
- Only short, limited texts go through the IPC: job title, company, phones, emails, websites and the unrecognized lines. Job title and company are only separated with a clear signal (a job title word; `Ltda`, `S.A.` or the domain name). When in doubt, the line appears as text.
- The cut goes through the same sanitization and is served in `mfview` (`/signature/<id>`), with the same CSP and `sandbox=""`. If the start or the end cannot be found safely, only the text goes.
- External images follow addendum 2, and only those in the cut are counted and downloaded.

**Consequences.** Recognition is heuristic: a signature without a name, closing or contact may not be found, and a signature made only of an image does not appear.

**Evidence.** Unit tests of the cut (it does not carry the message text or the history, and the markup is closed) and of the fields. Use in the Windows app with fictional messages and axe-core in both themes. `scripts/selftest-isolation.ps1` repeated. Not tested with real emails.
