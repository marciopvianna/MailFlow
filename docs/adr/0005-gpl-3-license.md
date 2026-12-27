<a href="0005-gpl-3-license.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0005-gpl-3-license.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0005: GPL-3.0-only license

- **Status:** accepted (user, 2026-12-18)

## Context
The repository will be published as open source on GitHub. The license had to be chosen before the first push.

## Alternatives
1. MIT / Apache-2.0 (permissive): allow closed forks.
2. MPL-2.0 (per-file copyleft): a middle ground, less protection against closed derivatives.
3. **GPL-3.0** (strong copyleft): distributed derivatives must remain free. Chosen by the user.
4. AGPL-3.0: covers use over a network; irrelevant for a local app without a server.

## Decision
GPL-3.0, SPDX identifier `GPL-3.0-only`. Official text in `LICENSE` (gnu.org, SHA-256 `3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986`). Declared in `Cargo.toml` (`[workspace.package]`, inherited by the crates) and in the `package.json` files.

Confirmed by the user on 2026-12-18: `GPL-3.0-only` (not `-or-later`).

## Consequences
- Every embedded dependency must be compatible with GPL-3.0. Compatible: MIT, BSD, Apache-2.0, ISC, Zlib, MPL-2.0, LGPL, OFL (font). Incompatible: GPL-2.0-only, proprietary licenses, SSPL. Check when adopting each crate/package (Phases 2+) and automate with `cargo deny` / license audit before Phase 7.
- External contributions come in under the same license (inbound = outbound); no CLA for now.
- Distributed installers and builds must include `LICENSE` and third-party notices.

## Evidence
`LICENSE` with 674 lines downloaded from https://www.gnu.org/licenses/gpl-3.0.txt on 2026-12-18.
