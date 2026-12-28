<a href="SECURITY.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/SECURITY.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# Security and privacy

## Initial threat model (condensed STRIDE)
| Boundary | Threat | Control |
|---|---|---|
| Email HTML → UI | XSS, exfiltration through CSS, tracking, navigation | Sanitization (ammonia) + isolated viewer without IPC, CSP without scripts, remote resources blocked by default |
| Attachments | Execution, path traversal, decompression bombs | Sanitized names, staging, no automatic execution, size/expansion limits |
| .ics invites | Malicious text, URLs, huge files | Text treated as untrusted, size limit, URLs never opened without an explicit action |
| IPC | Privileged command called by content | Minimal capabilities; isolated content has no access to the IPC; DTO validation in the backend |
| Local database/files | Reading by another user | Per-user directory with restricted permissions; plaintext EML documented as a trade-off |
| Credentials | Leak through logs/backup/QR | OS vault; log redaction; never in a backup or QR code |
| OAuth/Drive | Excessive scope, stolen token, forged response | Single scope `drive.file`; external browser; PKCE S256 and `state`; listening on 127.0.0.1 only during sign-in (max. 5 min); credential and token only in the OS vault; none of it goes through the IPC ([ADR 0021](adr/0021-google-drive-backup.md)) |
| Restore | Tampered backup | Manifest with hashes and HMAC, `age` encryption, restricted paths, limited expansion, separate new profile (ADR 0017) |
| Backup folder | Reading by third parties | Client-side encryption; key only in the OS vault and with the user; no content or account data in plaintext |
| Updates | Tampered binary | Signed builds, origin verification (Phase 7) |

## Phase 0: controls applied
- Restrictive CSP in `tauri.conf.json` (`default-src 'self'`; no `unsafe-eval`; `img-src 'self' data:`; no external connections).
- Capabilities: only `core:default` for the main window; no shell/fs/http plugin.
- Commands validate limits (`limit ≤ 100`, search length ≤ 200 characters, folder name ≤ 80).
- Devtools off in the release build (Tauri 2 default without the `devtools` feature).
- 100% synthetic data; no secrets in the repository.

## Phase 1: controls applied and tested
- **Isolated viewer** (ADR 0009): email content kept out of the IPC, through the `mfview` protocol, in an iframe with `sandbox=""` and a response CSP of `default-src 'none' … sandbox`. Tested in the real WebView2 with a hostile fixture: 0 requests, 0 preconnections, 0 IPC calls. A positive control confirms that the detector works (without the sandbox, 17 leaks, and Tauri's IPC runs a command from the iframe).
- **WebView without network in the release**: nonexistent proxy with no exception for loopback. Eliminates the TCP preconnection that a nested `<iframe>` causes even with CSP.
- **OS vault** (ADR 0008): tested in the real Windows Credential Manager; no real credentials exist yet. Linux (Secret Service): round trip tested in a container. Android (Keystore): tested in the emulator.
- **Profile**: refuses network, removable or synced folders; instance lock; 0700 permissions on Unix (Windows inherits the ACL of `LOCALAPPDATA`).
- **`.eml` files**: the name is always a UUID; never overwritten; nothing from the content goes into a path.
- `cargo audit` (2026-12-27): no vulnerabilities after updating the Linux vault component (RUSTSEC-2026-0724, ADR 0008); 3 "unmaintained" warnings (`basic-toml`, `chrono`, `pin-utils`). `pnpm audit` runs in CI on every push.

## Phase 2: controls applied and tested (ADR 0010)
- **Deleting on the server** only happens through the retention policy, off by default, with the backup read back in the same round and the exact target checked ([ADR 0022](adr/0022-retention-policy.md)). The code has no plain `EXPUNGE` and no folder `DELETE`. Reading uses `EXAMINE` and `BODY.PEEK[]`. Only a user action causes `UID STORE` of `\Seen`, `UID MOVE` and, on Gmail, `UID COPY`, on exact UIDs ([ADR 0019](adr/0019-server-actions.md)). Note: the server may empty the Trash by itself; that is why moving there requires an intact local copy.
- **Mandatory TLS**: system trust, or a certificate pinned by SHA-256 with user confirmation; no "accept invalid" mode; missing STARTTLS is an error, never plaintext. Tested (wrong pin and self-signed certificate refused).
- **Credentials**: password only in the vault, under a key without the email address; removed on disconnect (verified in the Credential Manager). Errors stored and sent to the UI are stable codes, never server text.
- **Ambiguous SMTP is never resent by itself** (tested with a server that drops after DATA).
- **EHLO** without the machine name.
- WebView2 data inside the profile (`cache/webview`); isolation self-test repeated after the change: 0 requests, 0 preconnections, 0 IPC.

Known risks of Phase 2: rustls's `ring` provider is obsolete (no post-quantum); no OAuth; password in memory without zeroization.

Phase 3 ("View original", ADR 0009 addendum):
- HTML sanitized with ammonia before `mfview`: no scripts, handlers, frames, objects, forms, SVG or navigable links; images only `cid:` (converted to `data:`, PNG/JPEG/GIF/WebP/BMP, up to 2 MiB each and 12 MiB in total) or `data:image/`; remote images and `url()` removed and counted.
- Its own window (`original-<id>`) with the same layers as the main one (same folder and same WebView arguments, therefore no network in the release); only the headers go through the IPC.
- Diagnostics over 14,580 real messages: 0 panics; 0 `<script`, `on*` handlers, frames/objects, forms or SVG in the final document.

Phase 3 (reply/forward, ADR 0012): headers, quote and attachments of the original are derived from the `.eml` in the backend. New attachments come from a dialog opened by the backend (`tauri-plugin-dialog` in Rust): the UI receives only an identifier, name and size, and the capability grants no plugin commands. Quoted HTML goes through the outgoing cleanup.

External images (ADR 0009 addendum 2): only after confirmation, or for a sender marked as trusted. The backend downloads the images (no local network, only bitmaps verified by their bytes, with size and time limits) and embeds them as `data:`; the WebView still has no network.

Known risks: WebKitGTK without an isolation test; secrets without zeroization in memory; links of `mailto:` type do not open.

Designed emails in the conversation ([ADR 0031](adr/0031-designed-emails-in-the-conversation.md)): same viewer and same `sandbox=""`. The document asks only for `/height/` and `/link/`, with numbers, and nothing goes to the network. A link opens in the browser after the app shows the site and the full address; only `http` and `https`.

Confirmations: until 0.5.0, questions such as "Disconnect the account?" and "Trust this certificate?" did not appear and counted as "yes". Fixed in 0.6.0, with a test against the browser's `confirm`.

## Permanent checklist
- [ ] No secret/body/subject/recipient in logs or events.
- [ ] Every email string rendered as text, never `{@html}` without sanitization.
- [ ] Parameterized SQL queries.
- [ ] `cargo audit` / `pnpm audit` before each release; SBOM and licenses before distributing.
- [ ] Telemetry off (it does not exist).
