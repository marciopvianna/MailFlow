<a href="0001-stack-tauri-svelte-rust.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0001-stack-tauri-svelte-rust.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0001: Stack: Tauri 2 + Svelte 5 + Rust + SQLite/FTS5

- **Status:** proposed (confirm at the Phase 0 gate with measurements)
- **Date:** 2026-12-18

## Context
The spec requires a lightweight client (≤ 150 MB of total RAM in normal use), Windows/Linux now and Android later, without a server of its own, with a reusable core.

## Alternatives
| Option | Pros | Cons |
|---|---|---|
| **Tauri 2 + Svelte 5** | System WebView (no embedded Chromium), shared Rust core, Android support, Svelte compiles to small JS | WebView2/WebKitGTK memory counts toward the target; behavior differs between WebViews |
| Tauri 3 (alpha) | Newer APIs | Alpha in 2026-12; risk of breakage; the spec asks for Tauri 2 |
| Slint (native Rust) | Very low memory, no WebView | Smaller UI ecosystem; rendering email HTML requires a WebView anyway; license (GPL/commercial/royalty-free with attribution) to be evaluated |
| Qt/C++ | Mature, native | C++ + Rust increases complexity; LGPL/commercial licenses |
| Electron | Huge ecosystem | Excluded by the spec (memory) |

## Decision
Tauri **2.x stable** (`tauri = "2"`, `@tauri-apps/cli` 2.13), Svelte 5.61 + TypeScript 5.9 + Vite 8, rusqlite 0.44 with `bundled` (includes FTS5). Versions checked on 2026-12-18 through npm/crates.io.

## Consequences
- Always measure the whole process tree (app + msedgewebview2).
- If Phase 0 exceeds 150 MB in normal use after optimizations, open an ADR comparing Slint before Phase 1.

## Evidence
Phase 0 results in [docs/PERFORMANCE.md](../PERFORMANCE.md). Measurement of 2026-12-18 (Windows 10, WebView2 159, release, 3 runs):

- **No accounts:** 71 MB idle. Target: ≤ 100 MB.
- **3 accounts with 50k messages:** 127 MB idle, peak of 137 MB. Target: ≤ 150 MB.
- **3 accounts with 100k messages:** 119 MB idle, peak of 126 MB.
- **1 account with 1k messages:** 120 MB idle, at the edge of the 120 MB target. There was a transient peak of 158 MB for less than 1.2 s.
- **Warm start:** about 0.4 s.
- **Idle CPU:** ≤ 0.03%.
- **Thunderbird 162 without accounts:** 212 MB.

The gain of about 35 MB came from `--js-flags=--optimize-for-size` in WebView2. No normal-use scenario exceeded 150 MB, so the Slint alternative did not need to be evaluated. **Linux was not measured.**

Stack confirmation pending approval of the Phase 0 gate.
