<a href="TEST_PLAN.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/TEST_PLAN.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# Test plan

## Matrix by phase
| Phase | Type | Coverage |
|---|---|---|
| 0 | Rust unit | deterministic synthetic generation (same seed → same hash), idempotent migrations, cursor pagination without duplicates/skips, filters, FTS (accents, prefix), validation of command limits |
| 0 | TS unit (vitest) | virtualization window (visible range calculation, anchor when prepending), date formatting, month calendar |
| 0 | Typecheck/lint | `svelte-check`, `cargo clippy -D warnings`, `cargo fmt --check` |
| 0 | Performance | `scripts/bench-windows.ps1` (process tree memory, start, idle), SQLite microbenchmark |
| 1 | Durability | real crash (aborted process) at each of the 5 points of the EML write, I/O error at each point, recovery of orphans/twins/missing files, profile lock (`eml_durability.rs`, `profile.rs`) |
| 1 | Vault | round trip in the real OS vault (`mailflow-vault/tests/native.rs`, `--ignored`) |
| 1 | Isolation | `scripts/selftest-isolation.ps1`: hostile fixture in the real WebView2, 3 modes (production, layers only, positive control) |
| 1 | Accessibility | token contrast in both themes (`contrast.test.ts`, text 4.5:1, components 3:1); manual focus/keyboard |
| 2 | Protocol (unit) | POP3 and SMTP against fake in-memory servers: dot-stuffing, limits, UIDL, drop before/after DATA, timeout, refused RCPT |
| 2 | Integration | GreenMail 2.1.8 in Docker (`tests/greenmail/compose.yaml`, **test only**): `mailflow-mail` 5 tests, `mailflow-engine` 8 tests (no duplicates, crash between `.eml` and location, UIDVALIDITY, POP3, queue, ambiguous SMTP, wrong password) |
| 2 | Real account | Gmail test account authorized by the user, read only + sending to its own address; done through the UI, password typed by the user |
| 3 | Threading/ics | MIME and .ics fixtures (time zones, recurrence, CANCEL, SEQUENCE, malformed) |
| 4 | Backup | interrupted, missing manifest, corruption, wrong key, quota |
| 4 | Retention | GreenMail and fake servers (`retention_*`): only the target leaves; a damaged copy, a renumbered folder, a new star and a drop midway hold the message back |
| 5 | Sync | 2–3 devices, out of order, duplicates, different clocks |
| 6 | Android | Android 15 emulator with GreenMail: receiving with the app closed, frozen and opened midway (ADR 0027) |
| 7 | Accessibility | `scripts/acessibilidade.mjs`: axe-core and keyboard focus in the real app |
| 3+ | Security | XSS, CSS exfiltration, tracking pixel, IPC from the content, path traversal |

## Fixtures
`tests/fixtures/`: synthetic or anonymized only. Never personal email.

## CI (`.github/workflows/ci.yml`, Phase 1)
Separate Windows and Linux runners: svelte-check, vitest, frontend build, fmt, clippy `-D warnings`, `cargo test`; a job for `pnpm audit --prod` and `cargo audit`. Linux validates neither Windows nor Android. On Linux, one step starts GreenMail and runs the Phase 2 integration tests. Left out of CI (they need a desktop, a real vault or a real account): isolation self-test, benchmark, native vault test and the Gmail account.
