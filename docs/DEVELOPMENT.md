<a href="DEVELOPMENT.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/DEVELOPMENT.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

<p align="center"><img src="../packages/design-system/brand/app-icon.svg" width="96" alt="MailFlow icon: a paper plane with a trail"></p>

# MailFlow: technical guide

For anyone who wants to build, understand or contribute. The app is introduced in the [README](../README.md).

A lightweight desktop email client that feels like a conversation. Each email exchange becomes a timeline, like in a messaging app, with no inbox, sent and trash in the sidebar. Your email stays on your computer, with a backup you control.

> **Status: Phase 4 (Protection), in progress.** Connects IMAP or POP3 + SMTP accounts (password or app password), keeps messages in local `.eml` files and shows the real conversations: read, write, reply, forward, search, `.ics` invitations, contacts and app folders. Makes encrypted local backups and restores them. Imports EML, MBOX and Thunderbird folders, and exports `.eml`. Only deletes from the server if the retention policy is turned on. Tested against a local server (GreenMail) and, in part, on a real Gmail account; the limits are in the [ADRs](adr/). See the [roadmap](ROADMAP.md).

## What already exists

- Interface with a collapsible navigation strip, a virtualized conversation list and a virtualized timeline (up to 500 messages in a conversation, loaded on demand).
- Custom folders (create and rename), filters and full-text search (SQLite FTS5, ignoring accents and case).
- Calendar of `.ics` invitations as a list and a monthly grid, with an expanded mode, and an invitation card in the conversation (the answer goes by email to the organizer).
- Light, dark or system theme and three densities, saved locally.
- Settings screen with appearance, storage (folder, space, file integrity) and a system vault test.
- Crash-proof `.eml` storage: each message is written whole or not at all, and the check at startup fixes whatever a crash leaves behind ([ADR 0007](adr/0007-durable-eml-storage.md)).
- Passwords and tokens only in the system vault (Credential Manager on Windows, Secret Service on Linux) ([ADR 0008](adr/0008-credential-vault.md)).
- Email accounts in Settings → Accounts: connection test, pinned certificate when the server uses a self-signed one, synchronization, test message, and a disconnect that keeps the messages ([ADR 0010](adr/0010-mail-core.md)).
- Email content shown in isolation, with no scripts and no network; the app window doesn't access the internet ([ADR 0009](adr/0009-isolated-viewer.md)).

## Stack

[Tauri 2](https://tauri.app) + Rust (core, SQLite with WAL and FTS5) and Svelte 5 + TypeScript for the interface. Decision recorded in [ADR 0001](adr/0001-stack-tauri-svelte-rust.md).

## Running it

Requirements: stable Rust (on Windows, the MSVC toolchain and Visual Studio Build Tools with C++), Node 22+ and pnpm 10.

```sh
pnpm install
pnpm dev          # app in development mode
pnpm test         # interface tests (vitest)
cargo test        # core, storage (includes a real crash) and in-memory vault tests
pnpm build        # release executable in target/release/
pnpm --filter mailflow-desktop tauri build --bundles nsis            # Windows installer
pnpm --filter mailflow-desktop tauri build --bundles deb,appimage    # Linux packages, on Linux
pnpm --filter mailflow-desktop tauri android build --apk --target aarch64   # SDK 36, NDK 27 and JDK 21

cargo test -p mailflow-vault -- --ignored                                     # the real OS vault
powershell -ExecutionPolicy Bypass -File scripts\selftest-isolation.ps1     # isolation in WebView2 (after pnpm build)

# email integration against GreenMail (local test server, for tests only)
docker compose -f tests/greenmail/compose.yaml up -d
cargo test -p mailflow-mail --test greenmail -- --ignored --test-threads=1
cargo test -p mailflow-engine --test greenmail -- --ignored --test-threads=1
docker compose -f tests/greenmail/compose.yaml down
```

Data lives outside the repository: on Windows in `%LOCALAPPDATA%\MailFlow-dev`, on Linux in `~/.local/share/mailflow-dev` (the database in `database/mailflow.sqlite3`). The release build uses `MailFlow-perfil` and `mailflow`, and starts empty. Other options:

- **Portable mode:** create an empty file named `portable` next to the executable; the data goes to the `data` folder beside it.
- **Another folder:** in Settings → Storage (a new or empty folder; takes effect on the next start).
- **Tests and benchmarks:** the `MAILFLOW_DATA_DIR` variable.

Network folders, removable media and synced folders (OneDrive, Google Drive, Dropbox and the like) are refused, because they can corrupt the database. Only one instance can open the same profile.

### 24-hour test (Windows)

```powershell
pnpm --filter mailflow-desktop tauri build --no-bundle
cargo build -p mailflow-engine --example conta-de-teste
powershell -ExecutionPolicy Bypass -File scripts\bench-24h.ps1 -Background
```

[scripts/bench-24h.ps1](../scripts/bench-24h.ps1) opens a copy of the release app with a fictional account and keeps it open for 24 hours. Every 14 minutes or so it repeats common use, and a new message arrives every 2 minutes. Once a minute it records memory, handles, threads, CPU, whether the window responds and how many messages arrived.

- It needs Java and `greenmail-standalone-2.1.8.jar` (Maven Central) in `%LOCALAPPDATA%\MailFlow-dev\greenmail`. The server listens only on 127.0.0.1.
- The real profile is not used. The test data and the fictional password, kept in the Windows vault during the test, are deleted at the end.
- The computer does not sleep during the test, but a restart interrupts it. `-Summarize <file-samples.csv>` summarizes what was recorded, and `-Clean` deletes what was left behind.
- To finish early, create an empty file named `parar` in `%LOCALAPPDATA%\MailFlow-dev\bench\24h`.

## Performance

Goals: up to 100 MB with no accounts and up to 150 MB in normal use, adding up every process of the app (WebView included). The measured numbers, with method and limitations, are in [docs/PERFORMANCE.md](PERFORMANCE.md). The scripts are in [scripts/](../scripts/).

## Documentation

- [Product](PRODUCT.md), [Architecture](ARCHITECTURE.md), [Interface](UI_UX.md), [Design system](DESIGN_SYSTEM.md)
- [Email protocols](MAIL_PROTOCOLS.md), [Database](DATABASE.md), [Storage](STORAGE.md), [Security](SECURITY.md), [Test plan](TEST_PLAN.md)
- [Master specification](MASTER_SPEC.md) and [decisions (ADRs)](adr/)

Every document exists in English (the default) and in Portuguese, under the same name in [docs/pt-BR](pt-BR/). A change goes into both languages in the same commit; `node scripts/docs-idiomas.mjs` checks the pairs and the links. The code comments and the commit messages are in Portuguese.

## Texts and languages

The app speaks Portuguese, English and Spanish ([ADR 0029](adr/0029-app-languages.md)). The Portuguese text is the key:

- **On a screen:** write `t('Texto em português')` and add the same key to `en.ts` and `es.ts`, in [lib/i18n](../apps/desktop/src/lib/i18n/). For quantities, use `count()`. `pnpm check` fails while a translation is missing.
- **Error message in Rust:** write it in Portuguese and add it to the same two files. `pnpm test` fails if you forget.
- **Text that appears outside the window:** `mailflow_core::lang::tr(pt, en, es)`.

To go through the screens in one language, use `node scripts/acessibilidade.mjs <executable> <axe.min.js> es`.

## Contributing

The project moves forward in phases, each with acceptance criteria and measurements. The permanent rules for contributors (people or agents) are in [CLAUDE.md](../CLAUDE.md). Never include real emails, passwords or tokens in issues, tests or commits.

## License

MailFlow is free software, distributed under the [GNU General Public License v3.0](../LICENSE) (`GPL-3.0-only`). You may use, study, modify and redistribute the program; modified versions that you distribute must keep the same license and make the source code available. There is no warranty of any kind (see sections 15 and 16 of the license).

Third-party components keep their own licenses. For example, the Atkinson Hyperlegible Next font, embedded through `@fontsource/atkinson-hyperlegible-next`, is distributed under the SIL Open Font License 1.1. The full license inventory ships with each release (`TERCEIROS.md` and `SBOM.cdx.json`, by `scripts/licencas.py`).

## Android signing key

`scripts/chave-android.ps1` creates and checks the key. The file is in `%USERPROFILE%\MailFlow-chave-android`, and the password in the Windows Credential Manager. Neither goes into the repository.

For GitHub Actions to sign, add two secrets in **Settings → Secrets and variables → Actions**:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\chave-android.ps1 copiar-chave   # ANDROID_KEYSTORE_BASE64
powershell -ExecutionPolicy Bypass -File scripts\chave-android.ps1 copiar-senha   # ANDROID_KEYSTORE_PASSWORD
```

Without them, the release stops before publishing. Keep a copy of the file and of the password away from this computer, in different places: without both, the installed app can no longer be updated.
