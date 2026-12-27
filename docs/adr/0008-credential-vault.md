<a href="0008-credential-vault.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0008-credential-vault.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0008: Operating system credential vault

- **Status:** accepted for Windows; Linux tested in a container (2026-12-27), never on a real computer

## Context
Credentials only in the OS vault, never in plaintext, code, logs or backups (spec §12). Without an available vault, ask for authentication again.

## Alternatives
1. `keyring` 4.x: its own documentation tells apps to use `keyring-core` + the crate of each vault.
2. **`keyring-core` 1.1 + `windows-native-keyring-store` 1.1 (without default features) + `zbus-secret-service-keyring-store` 2.0 (`crypto-rust`, without tokio or OpenSSL; 1.0 until version 0.4.0)** (chosen), in a crate of its own, `mailflow-vault`.
3. Calling `CredWriteW`/Secret Service directly: more security code of our own with no gain.
4. File encrypted with a master password: goes against the spec as a default.

## Decision
- Service `app.mailflow.desktop`; user `<account-uuid>:<type>` (`password` or `oauth-refresh`). Never the email address as an identifier.
- Entries created with `Entry::new_in_store` (no global state), secret of up to 8 KiB, stable errors (`vault_unavailable`, `vault_locked`, `vault_failure`, `invalid_input`) without a secret or identifier.
- `vault_status` does a round trip with a disposable value; the Settings → Security screen exposes the test. No real credential exists in Phase 1.

## Risks
- `cargo audit` (2026-12-27) found a medium vulnerability in `zbus` 5.19 (RUSTSEC-2026-0724, Linux only, local denial of service). Fixed in 0.4.1 by moving to `zbus-secret-service-keyring-store` 2.0 (`crypto-rust`), which uses `zbus` 6. This also removed the crates of that stack marked as unmaintained on 2026-12-18.
- Persistence on Windows uses the crate's default (Enterprise; on a machine outside a domain it is equivalent to local). Review before storing real credentials (Phase 2).
- Secrets stay in a `String` without zeroization in memory.

## Evidence
`crates/mailflow-vault/tests/native.rs` (ignored by default): write, read in a new instance, delete and confirm absence in the real Windows Credential Manager. **Passed** on 2026-12-18; `cmdkey /list` with no leftovers. Unit tests with `keyring-core`'s in-memory vault.

Linux, 2026-12-27, Ubuntu 24.04 container with GNOME Keyring: the same test **passed** with store 2.0. Store 2.0 read the four kinds of credential written by 1.0, and 1.0 read what 2.0 wrote, so updating and going back both keep the passwords. KDE Wallet and KeePassXC: not tested.
