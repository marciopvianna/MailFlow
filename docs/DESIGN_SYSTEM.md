<a href="DESIGN_SYSTEM.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/DESIGN_SYSTEM.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# Design system

Approved visual reference: interactive mockup (claude.ai artifact `YSqqZRXv3BNz1Abba3g8Af`, version of 2026-12-18). Decision: ADR 0002. Implementation: [packages/design-system/tokens.css](../packages/design-system/tokens.css).

## Principles
1. **A single bold move:** the solid cobalt navigation strip, whose active tab merges into the list column. Everything else is quiet.
2. **Lime only for attention:** unread, main action ("New conversation"), unanswered invitation, sync indicator.
3. **Panels side by side**, separated by thin lines; no decorative shadows, gradients, blur or floating cards.
4. **Reading first:** a font designed for legibility; short lines in the bubbles; AA contrast.

## Color tokens (replace spec §4.5)
| Token | Light | Dark | Use |
|---|---|---|---|
| `--mf-slab` | #1E3A8A | #172B66 | navigation strip, mini-calendar header |
| `--mf-sent` | #1E3A8A | #3557C4 | sent bubbles (white text) |
| `--mf-accent` | #D4EC5A | #D4EC5A | attention; text on it is always `#1B1A2E` |
| `--mf-accent-ink` | #6B8500 | #D4EC5A | lime as a **graphic stroke** on a light background (e.g. the logo trail). Not for text: 4.07:1 on paper |
| `--mf-ink` | #1B1A2E | #EEEBF7 | main text, neutral buttons |
| `--mf-ink-2` | #5E5C70 | #A9A5BD | secondary text |
| `--mf-paper` | #FBFBF9 | #1D1A2A | surfaces (list, headers, composer) |
| `--mf-desk` | #F1F0F4 | #15131F | conversation background, fields |
| `--mf-received` | #FFFFFF | #262236 | received bubbles |
| `--mf-line` | #DFDDE6 | #302B42 | dividers (decorative) |
| `--mf-control-line` | #85829A | #77729A | text field borders (≥ 3:1, WCAG 1.4.11) |
| `--mf-hover` | #EFEDF5 | #252135 | background on pointer hover |
| `--mf-selected` | color-mix(sent 14%, paper) | same | selected item |

WCAG 2.x contrast (calculated on 2026-12-18 with the relative luminance formula):

| Pair | Ratio | AA text |
|---|---|---|
| white / #1E3A8A (strip, sent) | 10.36 | ok |
| white / #172B66 (dark strip) | 13.34 | ok |
| white / #3557C4 (sent, dark) | 6.34 | ok |
| #1B1A2E / #D4EC5A (text on lime) | 12.92 | ok |
| #1B1A2E / #FBFBF9 (text) | 16.43 | ok |
| #EEEBF7 / #1D1A2A (text, dark) | 14.48 | ok |
| #5E5C70 / #FBFBF9 (secondary) | 6.25 | ok |
| #5E5C70 / #F1F0F4 (secondary on desk) | 5.71 | ok |
| #A9A5BD / #1D1A2A (secondary, dark) | 7.14 | ok |
| #A9A5BD / #15131F | 7.69 | ok |
| #D4EC5A / #1E3A8A (lime on the strip) | 7.86 | ok |
| #6B8500 / #FBFBF9 (dark lime) | 4.07 | **graphics only (≥ 3:1)** |

Automated test: [contrast.test.ts](../apps/desktop/src/lib/contrast.test.ts) reads the real `tokens.css` and checks 29 pairs per theme and palette (text 4.5:1; components, focus and graphics 3:1), including the strip's translucent white and `--mf-selected`. Focus ring: `--mf-accent-ink` on surfaces and `--mf-accent` inside the cobalt strip (the dark lime stroke disappears on cobalt).

### Other palettes (ADR 0020)
Chosen in Settings > Appearance > Colors, through `data-palette` on the root element. All values are in `tokens.css`.

| Palette | Strip (light / dark) | Sent | Accent |
|---|---|---|---|
| Cobalt and lime (default) | #1E3A8A / #172B66 | #1E3A8A / #3557C4 | #D4EC5A |
| Graphite and ice (`graphite`) | #2C333D / #20262E | #3B4857 / #4A5C70 | #C3D5E6 / #B5CADF |
| Pine and brass (`pine`) | #1F3D37 / #17302B | #28594F / #2F665B | #DCC48A / #D8C08A |

The accent follows the same rule as lime: only on what asks for attention. In the two sober palettes, the squares with initials use a single tint (`--mf-avatar`).

Themes: `light`, `dark`, `system` through `color-scheme` + `light-dark()` on the root element; switched in real time, preference persisted in the local database.

## Typography
- **Atkinson Hyperlegible Next** (OFL), embedded from `@fontsource/atkinson-hyperlegible-next` (weights 400/700/800, latin subset). Fallback: Segoe UI, system-ui.
- Scale: 12.5 (meta) · 13.5 (secondary) · 15 (body) · 16 (composer) · 19 (conversation title) · 22 (column title).

## Desktop layout
```
┌──────────┬────────────────┬───────────────────────────────┬──────────┐
│ strip    │ list           │ conversation                  │ context  │
│ 220px    │ 330px          │ 1fr                           │ 300px    │
│ (64 coll)│ (100% expanded)│ (hidden in expanded calendar) │ optional │
└──────────┴────────────────┴───────────────────────────────┴──────────┘
```
- The strip collapses into an icon rail (64 px); collapsed or not, the folders are also in the list title's menu. The filter is a button inside the search, which shows its name and an X when in use.
- No system title bar: minimize, maximize and close (46×34 px) in the top right corner. The headers drag the window.
- Settings: a 290 px list of sections with the state of each one; content up to 680 px wide in rows (name, value, underlined action) with one editor at a time. On Android, a list in three groups (Email, Your messages, App) of 64 px rows, and each section opens on a screen of its own with its name in the bar.
- Context: each person who wrote is a 56 px row with their job title. Clicking opens company, phones, email and website, each with a copy button; "View original" swaps the details for the signature as it was sent. One person open at a time.
- Density: compact (6 px), normal (10 px), comfortable (15 px) of vertical breathing room.

## Components
Strip/active tab · conversation item (rounded square with the person's initials, always in the same tint, title, preview, time, lime counter) · received/sent bubble · day separator (text + line) · attachment card · invitation card (calendar leaf, title, date/time, place, Accept/Maybe/Decline) · compact event line ("Ana accepted the invitation") · inline composer · filter chips and "More" menu (classic mailboxes) · Calendar List/Month and expanded calendar.

## Logo
A paper plane with a curved trail (flow). `brand/logo-mark.svg` (viewBox 48, stroke 3.4, rounded caps). On cobalt: white plane, lime trail. On paper: cobalt plane, `#6B8500` trail. Lockup: mark + "MailFlow" in Atkinson 800, a single color.

## Motion
Only in response to user actions: collapsing the strip, expanding the calendar (~300 ms on `grid-template-columns` + opacity), calendar items entering. All off with `prefers-reduced-motion: reduce`.
