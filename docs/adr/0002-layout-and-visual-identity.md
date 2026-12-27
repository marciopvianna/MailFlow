<a href="0002-layout-and-visual-identity.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0002-layout-and-visual-identity.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0002: Desktop layout and visual identity

- **Status:** accepted (user, 2026-12-18). [ADR 0020](0020-color-palettes.md) adds two optional palettes; this one remains the default.

## Context
Spec §4.1 proposes three panels with a sidebar and purple #8054DC as the accent. The user asked for a mockup to decide before implementing.

## Alternatives evaluated in the mockup
- Layouts: A (full sidebar), B (icon rail), C (two panels).
- Look 1 (floating cards, the spec's purple): **rejected** by the user ("looks like an AI-generated layout").
- Look 2 (solid rail + merged tab + single accent) in four palettes: Ink and seal, Petrol and coral, **Cobalt and lime**, Wine and sand.
- Logos: 10 proposals in SVG; generation by an external AI discarded (it required a paid plan).

## Decision
- Layout **A with collapse to B** (rail collapsible to the icon rail; collapsible panels required by the spec).
- Look 2 with the **Cobalt and lime** palette; tokens in docs/DESIGN_SYSTEM.md **replace the table in spec §4.5**.
- Atkinson Hyperlegible Next font embedded.
- **Paper plane** logo (gesture of sending + trail of flow).

## Consequences
- `packages/design-system/tokens.css` is the single source of colors; no loose hex in components.
- AA contrast of the pairs needs an automated test (Phase 1).
- The embedded font adds ~60–90 KB (woff2, 3 weights, latin subset) to the bundle; no network at runtime.

## Evidence
Interactive mockup approved (claude.ai artifact `YSqqZRXv3BNz1Abba3g8Af`).
