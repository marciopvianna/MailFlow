<a href="0008-credential-vault.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0008-credential-vault.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0008: Operating system credential vault

- **Status:** accepted for Windows; Linux **not tested** (Phase 1, 2026-12-18)

## Context
Credentials only in the OS vault, never in plaintext, code, logs or backups (spec §12). Without an available vault, ask for authentication again.

## Alternatives
1. `keyring` 4.x: its own documentation tells apps to use `keyring-core` + the crate of each vault.
2. **`keyring-core` 1.1 + `windows-native-keyring-store` 1.1 (without default features) + `zbus-secret-service-keyring-store` 1.0 (`rt-async-io-crypto-rust`, without tokio or OpenSSL)** (chosen), in a crate of its own, `mailflow-vault`.
3. Calling `CredWriteW`/Secret Service directly: more security code of our own with no gain.
4. File encrypted with a master password: goes against the spec as a default.

## Decision
- Service `app.mailflow.desktop`; user `<account-uuid>:<type>` (`password` or `oauth-refresh`). Never the email address as an identifier.
- Entries created with `Entry::new_in_store` (no global state), secret of up to 8 KiB, stable errors (`vault_unavailable`, `vault_locked`, `vault_failure`, `invalid_input`) without a secret or identifier.
- `vault_status` does a round trip with a disposable value; the Settings → Security screen exposes the test. No real credential exists in Phase 1.

## Risks
- `cargo audit` (2026-12-18) marks `zvariant`, `zvariant_derive` and `zbus_names` (zbus stack, Linux only) as **unmaintained** (RUSTSEC-2026-0370/0371/0372; they are not vulnerabilities). Alternative to evaluate when there is a Linux to test on: `dbus-secret-service-keyring-store` (libdbus).
- Persistence on Windows uses the crate's default (Enterprise; on a machine outside a domain it is equivalent to local). Review before storing real credentials (Phase 2).
- Secrets stay in a `String` without zeroization in memory.

## Evidence
`crates/mailflow-vault/tests/native.rs` (ignored by default): write, read in a new instance, delete and confirm absence in the real Windows Credential Manager. **Passed** on 2026-12-18; `cmdkey /list` with no leftovers. Unit tests with `keyring-core`'s in-memory vault.
