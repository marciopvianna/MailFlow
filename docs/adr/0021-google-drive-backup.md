<a href="0021-google-drive-backup.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0021-google-drive-backup.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0021: Backup to Google Drive

- **Status:** accepted (local server exception approved by the user on 2026-12-24), implemented (Phase 4, item 4.4). **Tested only against a simulated Drive**; no real account was used.

## Context
Spec §10 asks for backup directly through the Google Drive API, without Drive for desktop, with resumable upload and minimum permission. The `Destination` contract of ADR 0017 already foresaw another destination.

## Alternatives
| Question | Options | Choice |
|---|---|---|
| Permission | `drive` (everything), `drive.appdata` (hidden folder), **`drive.file`** | `drive.file`: only files created by MailFlow, classified by Google as non-sensitive, and the folder is visible to the user |
| Sign-in return | own URL scheme, copy and paste, **127.0.0.1** | 127.0.0.1, recommended by Google for desktop; Google no longer accepts copy and paste |
| Credential | embed in the app; **the user creates their own** | The user's: the repository is public and the app is not distributed yet. An official credential can come later |
| Finding files | by name and folder; **private app properties** | Properties: Drive accepts repeated names |
| Checking the upload | download everything again; **SHA-256 reported by Google** | SHA-256. If Google does not report it, the file is downloaded and checked |

## Decision
- Crate `mailflow-drive`: sign-in, API and destination. It uses `ureq` and `rustls`, which the app already had.
- **Exception to the rule of having no local HTTP server:** it listens on 127.0.0.1, random port, open only during sign-in and for at most five minutes. It only accepts the response with the random `state`; everything else gets a 404. It closes before exchanging the code for the token.
- PKCE S256. Credential and refresh token in the OS vault, under the backup id. The access token stays only in memory.
- Upload in 8 MiB parts, read from disk. After a failure, the app asks Google how much arrived and continues from there. Wait between attempts: 1 to 32 s, with jitter.
- An interrupted read continues through `Range`. No network is "no connection", never "damaged copy".
- To stop using it deletes the credential and token from this computer; the copies stay on Drive.

## Consequences
- The user needs to create a credential. Google Cloud's personal mode does this in almost one step and does not expire in 7 days.
- On another computer the same JSON is needed. Alternative way out: download the folder from the website and restore it as a local folder.
- The permission lets MailFlow delete its own files. It only deletes old points, according to the rule of ADR 0017, an upload that did not match or a replaced version.
- Sending a pack requires reading it three times from disk (hash, upload and verification).

## Evidence
- `crates/mailflow-drive/tests/drive.rs`, with a simulated server: identical round trip; connection cut in the middle of a part; lost response without duplicating; lost session; corrupted file refused; expired token and withdrawn access; API disabled; space exhausted at each write; no network; deleted pack rebuilt; deleted backup is not recreated; cancelling during the wait; forged responses in the sign-in.
- Real Google, with an invented credential (`--ignored`): secure connection and refusal recognized.
- Screen checked in the app window, with a test profile.
- **Not tested:** real sign-in, real upload, speed, memory during upload, Linux.

Sources: [OAuth for desktop](https://developers.google.com/identity/protocols/oauth2/native-app), [resumable upload](https://developers.google.com/workspace/drive/api/guides/manage-uploads), [permissions](https://developers.google.com/workspace/drive/api/guides/api-specific-auth), [personal mode](https://support.google.com/cloud/answer/15544987#personal-mode-onboarding), [limits](https://developers.google.com/workspace/drive/api/guides/limits). Consulted on 2026-12-24.
