<a href="0029-app-languages.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0029-app-languages.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0029: App languages

Status: accepted on 2026-12-27. The user asked for English and Spanish and approved a single installer with the option inside the app.

## Context
The texts were in Portuguese, written straight into the screens and in part of the backend.

## Installer or option in the app
| Option | Assessment |
|---|---|
| One installer per language | triples the files of each version and forces a reinstall to change language |
| **One installer, option inside the app** | chosen |

The Windows installer carries the three languages and follows Windows. It does not decide the app's language.

## How the texts are translated
| Option | Assessment |
|---|---|
| Invented keys (`settings.theme.title`) in three files | the screens become hard to read, and every text needs a name |
| i18n library | another dependency for what fits in one short file |
| **The Portuguese text is the key** | chosen: the screen still reads naturally, and TypeScript refuses a text without a translation |

- `apps/desktop/src/lib/i18n.svelte.ts` has `t()`, `count()` for singular and plural, and `known()` for texts that come from the backend. Only the language in use is loaded, with no network.
- Changing the language updates the screens at once, without a restart.
- Dates and numbers come from `Intl`, with the system's region when it is of the same language.
- "Same as system" is the default. A system in another language gets English.

## Backend
- **Errors stay in Portuguese** and the interface translates them. A test reads the Rust source and fails if a message has no translation. An unknown message is shown as it came, never empty.
- **Texts outside the window** (system dialogs, notifications, Google sign-in page, the backup's read-me, reply quotes and forward prefix) use `tr()` in `mailflow-core`. The language is one per process, because the app has only one user at a time.
- **Markers already stored**, such as "Você" and "(sem assunto)", stay in the database in Portuguese and are translated on display. This avoids migrating data and reprocessing messages.

## Reading emails and search
The content of emails is never translated. The app now recognizes quote headers, closings and job titles in Spanish. Search accepts the operators of the three languages at any time.

## Consequences
- A change to a Portuguese text requires changing the key in the two dictionaries. The type check points out where.
- Two texts that are equal in Portuguese and different in another language need different sentences.
- The logs and the code comments stay in Portuguese.

## Evidence and limits
- Tests: same keys and variables in the languages, every backend error covered, no unused text, live switching.
- Screens checked in the three languages with fictional data, at 1280 and 900 pixels, with axe-core and the keyboard.
- **The translations were not reviewed by native speakers.** The installer in each language, Linux and an Android phone are in [PENDING_TESTS.md](../PENDING_TESTS.md).
