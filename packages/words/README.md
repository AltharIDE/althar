# @althar/words

Every word Althar's desktop app and UI kit show, in a file for each area, and the typed lookup they are read through. To translate Althar, this is the only package you change.

## Where the words are

English is in `src/en/`, and is the source of every other language:

| Folder | What it holds | Read as |
| --- | --- | --- |
| `en/kit/` | The UI kit (`packages/ui`): a file for each of its areas | `words.kit.thread.stuck.kicker` |
| `en/app/` | The window's screens (`apps/desktop/src/renderer`) | `words.app.settings…` |
| `en/main/` | Menus, notifications, dialogs and the other processes | `words.main.app…` |
| `en/errors/` | What the app and the command line say of an error | `words.errors…` |

A comment above a key says where it shows or what it means: read it before translating.

## Adding a language

1. Copy `src/en/` to a folder named by the language's tag, such as `src/zh-CN/`.
2. In each file, translate the strings. Keep every key, and the parameters of every function; change `tag` in the folder's `index.ts` to your tag, and the tag each file gives `formats(…)`.
3. Name the folder's object after the locale and give it the type `Words`, so the type check holds it to English:

   ```ts
   export const zhCN: Words = { tag: 'zh-CN', errors, kit, app, main }
   ```

4. Add it to `LOCALES` in `src/index.ts`, by its tag: `const LOCALES = { en, 'zh-CN': zhCN }`. List the folder in `structure.js`.

That's all. With two locales, Settings › Appearance shows **Language**, which follows the system until the person picks one, and names each language in its own words.

Follow [the glossary](../../docs/glossary.md): it says what each thing in Althar is called, and a translation should call it one thing too.

## Checking it is complete

```bash
cd packages/words && bun run check && bun run test
```

`bun run check` fails where a key is missing, or a function's parameters have the wrong types, including inside an area the folder imports. It does not fail an extra key nested in one of those imported objects: TypeScript allows extra properties there. It also allows a function that drops a parameter, such as a count written with no argument. `bun run test` walks every locale against English (`gapsIn` in `src/locale.ts`) and fails on either, and on a list of a different length.

A string left in English is the one thing neither sees: search your folder for words you didn't translate.

To see the app in your language, run it from a clone with `ALTHAR_LOCALE=zh-CN bun run dev` in `apps/desktop`; a story takes `?althar-locale=zh-CN` in its address.

To find words that are written in the code instead of a locale file:

- The lint rule `althar/worded` (`lint/worded.js`) fails a literal word in a component, so `bun run check` in a package says so.
- `ALTHAR_LOCALE=pseudo` shows English with every word marked ⟦lìké thís⟧ and accented: whatever reads plain on screen is not from a locale file. A notice the runtime marks with a `copy` key, and a notification's body (`errors.work.nudges`, which the workspace names by its sentence and facts), are said from these files; the English the workspace wrote is what an app that doesn't know the key still shows. Other lines the runtime writes into a task's record, and everything agents say, stay as written.
- `ALTHAR_OFFER_PSEUDO=1` lists the pseudo-locale in Settings › Appearance › Language beside English, in a build from source or the tests' (never a release), so you can choose it as a person would choose zh-CN: the window loads again in it, the app's own items in its menu follow, and it is kept for the next launch. `apps/desktop/e2e/language.spec.ts` does that. The menu's standard items (Edit, View, Window and the like) are Electron's and the system's, not these files'.

## Writing the words

- A part's words are under its own key: `words.kit.thread.stuck`. Say the same thing twice rather than share a key between two places, since another language may need two different words.
- A sentence is whole in the locale file, never put together by the code that shows it: languages order words differently. What varies is a parameter:

  ```ts
  retried: (agent: string) => `Continuing with ${agent}`,
  ```

- A count goes through `plural`, which picks the form the language needs, and `number`, which writes the number its way:

  ```ts
  const { number, plural } = formats('en-GB')
  files: (n: number) => plural(n, { one: '1 file', other: `${number(n)} files` }),
  ```

- Names in a row go through `list`.
- Where an element sits inside a sentence, the function takes it and gives back the sentence's parts, which the component draws with `Children.toArray`:

  ```ts
  press: <T>(key: T) => ['Press ', key, ' to send'],
  ```

- Dates are written by the component with `datesIn` (the system's way while the words are English), and other numbers with `words.tag`.
- Product names (GitHub, Claude Code), identifiers, log lines and what is sent to agents as instructions are not words.

## Reading the words

```ts
import { words } from '@althar/words'

words.kit.thread.stuck.kicker
```

`words` is a live binding to the locale in use. All locales are bundled with the app, so reading one never waits. A process that shows words chooses its locale as it starts (`setLocale`), before anything reads them; changing the language in Settings reloads the windows. The window and the kit may copy words at a module's top level, since the locale is chosen before their modules load; the main process and `@althar/contracts` read them where they say them.
