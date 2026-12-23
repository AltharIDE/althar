# @althar/words — Architecture

Every word Althar's clients show, as typed objects in a file for each area, and the lookup they are read through. The repository's [ARCHITECTURE.md](../../ARCHITECTURE.md) sets the general engineering target; [README.md](README.md) is the guide to adding a word or a language.

- **Owner:** Repository maintainers
- **Consumers:** `@althar/ui`, the desktop app, and `@althar/contracts` (what a client says of an error and of a tool call), through which the command line and the runtime have them.
- **Dependency direction:** depends on nothing. It imports no package and no React: a sentence with an element in it takes the element and gives back its parts.

## Decisions

- **Typed objects, no i18n library.** A locale is an object with English's type, so a missing key or a function whose parameters have the wrong types fails the type check, with no code generation and nothing to load. An extra key inside an imported area, or a function that drops a parameter, is what `gapsIn` (`locale.ts`) fails in the tests: the type check allows both. Interpolation is a function's parameters, plurals and lists are `Intl`'s, and the kit's components already took their words as such objects (`text`). A library would add string keys to type, a message format to learn and a loader to keep off the press.
- **Every locale is bundled.** Reading a word is a property read, so a press never waits for one.
- **The locale is chosen as a process starts, and stays.** `words` is a live binding (`setLocale`); changing the setting reloads the windows rather than have each component listen.
- **English unless a process says otherwise.** The window and the main process choose a locale. The runtime and the command line don't: what the runtime writes into a task's record, tells agents, and sends as an error's `message` is English, and a client says an error by its code in its own language.
- **Engines without plural or list rules get English's** (`formats.ts`): a client that compiles the contract on Hermes has neither.

## Layout

| Where | What |
| --- | --- |
| `src/index.ts` | `words`, the locales there are, and choosing one |
| `src/locale.ts` | Which locale a setting and the system's languages give, and `gapsIn` |
| `src/formats.ts` | Numbers, plurals and lists |
| `src/pseudo.ts` | English marked, to find words written in code |
| `src/en/` | English: `kit/`, `app/`, `main/`, `errors/` |

## Checks

`bun run check` and `bun run test:coverage`, gated at 90% of lines and branches of the logic (`src/*.ts`); the locale files are data, said by the kit's and the app's tests.
