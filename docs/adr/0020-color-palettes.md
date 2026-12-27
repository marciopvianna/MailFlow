<a href="0020-color-palettes.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0020-color-palettes.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0020: Color palettes: two sober options

- **Status:** accepted (colors chosen by the user on 2026-12-24)

## Context
The user asked for two more appearances, formal and discreet, for use in companies. ADR 0002 defined a single palette, Cobalt and lime.

## Alternatives
| Question | Options | Choice |
|---|---|---|
| Colors | four candidates in a mockup: Graphite and ice, Pine and brass, Navy and champagne, Wine and sand | **Graphite and ice** and **Pine and brass** |
| Relation to the theme | new items in "Theme"; **separate choice** | Separate: each palette works in light, dark and same as system |
| Tiles with initials | one ink per person; **a single ink** | A single one in the new palettes; Cobalt and lime does not change |

## Decision
- `data-palette` on the root element changes only the tokens; no screen or layout rule is duplicated.
- Cobalt and lime remains the default. The lime rule applies to the accent of each palette: only on what asks for attention.
- The preference is stored in `settings` (`ui`), field `palette`, without a migration. An unknown value goes back to Cobalt and lime.

## Consequences
- Every new palette needs to define the same tokens and pass the same contrast pairs; the test fails if any is missing.
- The logo and the app icon on Windows remain in the original colors.

## Evidence
- `contrast.test.ts`: three palettes, light and dark, all pairs approved.
- App window (development build, fictional data): switches instantly and the preference is kept on reopening.
- **Not tested:** Linux, Android and the effect on memory (only CSS values change).
