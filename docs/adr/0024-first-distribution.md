<a href="0024-first-distribution.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0024-first-distribution.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0024: First distribution: Windows, Linux and a preview for Android

- **Status:** accepted. At the user's request, distribution came before Phases 6 (Android) and 7 (packaging), which remain open.

## Decision
| Platform | Format | Note |
|---|---|---|
| Windows 10/11 x64 | Per-user NSIS installer, without asking for administrator | Downloads WebView2 if missing. No digital signature: SmartScreen warns |
| Linux x64 | `.deb` and AppImage | Compiled on Ubuntu 22.04, because of glibc |
| Android 7+ (arm64) | APK, **preview** | Signed with the permanent key from 0.1.2 on; 0.1.0 and 0.1.1 used test keys |

- The distributed app stores data in `%LOCALAPPDATA%\MailFlow-perfil` (Windows) and `~/.local/share/mailflow` (Linux). On Windows the name is not `MailFlow` because the installer puts the program there, and uninstalling must not touch the emails. Development mode stays in `MailFlow-dev`. The two folders never mix.
- A new profile starts empty. Fictional conversations only in development and in the benchmark.
- Each package comes with `SHA256SUMS.txt` and with the list of third-party components.

## Android
- **Screen:** the same interface, in one column. The menu becomes a drawer, and the system's Back closes the conversation.
- **Passwords:** Android Keystore (`android-native-keyring-store`). **Certificates:** system verifier.
- **Isolation:** without the WebView2 arguments, the WebView's network is cut by `blockNetworkLoads` in `MainActivity`. The sandbox and CSP of ADR 0009 remain.
- **Autofill off** in the app: without this, Android offers to save the email password in the Google account.
- **Requirement:** Android System WebView 123 or newer, which the Play Store updates by itself.
- **Google backup off** (`allowBackup=false`): emails do not leave the device through it.
- **Out of the preview:** backup, import, export, sync with the app closed and notifications. The first three depend on choosing folders, which Tauri's dialog does not offer on Android (solved in ADR 0030). Without a backup, the retention policy cannot be turned on, which is the safe behavior.

## Consequences
- **Permanent APK key created on 2026-12-26** (RSA 4096, certificate SHA-256 `ffeb276f…c222ab`, checked at each release). Whoever has 0.1.0 or 0.1.1 still needs to uninstall once, and with that the local data is lost; after that the app updates over it. Losing the key or the password forces uninstalling again.
- The key is kept outside the repository, with the password in the Credential Manager, and in the GitHub secrets. Whoever controls the GitHub account can sign an APK as MailFlow.
- There is no automatic update; since 0.2.0 the app can announce a new version (ADR 0028).
- On Android, the copy of an attached file stays in the app's private folder until the app opens again without a draft that uses it (ADR 0027).
- **Memory above the 150 MB target on Linux and Android.** Left for phases 6 and 7.
- Releases are generated and published by GitHub Actions when a `v*` tag is pushed. The APK is signed in a job separate from the build, so that no dependency code runs next to the key.

## Evidence (2026-12-24, packages generated on this machine)
| | Tested | Not tested |
|---|---|---|
| Windows 10 | Install, open with an empty profile and uninstall (the data stays); new screens in the window; Rust suite; viewer isolation | Windows 11; machine without WebView2 |
| Linux | In a container: `.deb` on a clean Ubuntu 24.04 and AppImage on 22.04, opened on a virtual display; Rust suite; GreenMail; vault; isolation (0 requests, control with 17). PSS of 244 to 248 MB, with software rendering | Real computer, Wayland, graphics card, other distributions |
| Android | Emulator 15 (WebView 124): IMAP account on GreenMail, pinned and system certificate, sync, read, reply, attach, save attachment, external image, Back, reopen. On a Galaxy A20s (Android 11), only install, open and navigate to Add account. PSS of 153 MB, without the WebView process | Account on the real device, Gmail, battery, isolation self-test |
