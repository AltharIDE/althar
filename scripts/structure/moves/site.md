# apps/site after the move

The site already lives in folders. What changes is what breaks the rules: its one kebab-case source file, a kebab-case folder, the app component and its types at the root of `src/`, four files whose case doesn't match their main export, kebab-case tests and a script, and tests that mirror nothing. `src/` keeps its two entries, `main.tsx` (the page's) and `entryServer.tsx` (the prerender's).

## Folders

Unchanged but for two:

| Folder | What it holds |
| --- | --- |
| `src/app/` | The site as one app: which page each path shows, loading the heavy ones only on theirs (`App.tsx`), and the values the build defines (`env.d.ts`) |
| `src/officeHours/` | Office hours, today's `office-hours/` (`OfficeHours.tsx`) |

The rest stay as they are: `changelog/`, `content/`, `docs/`, `enterprise/`, `home/` (`bodies/desktop/`, `bodies/kit/`, `hero/`, `story/`), `lib/`, `notfound/`, `og/`, `pair/`, `privacy/`, `shared/` (`footer/`, `night/`), `shifts/`, `styles/`, `thesis/`, `wallpaper/`. None holds more than 15 code files.

Tests mirror the folders: `tests/lib/` (crawl, download, meta), `tests/shared/` (glass drop, menu scroll), `tests/home/hero/`, `tests/home/story/` (scroll), `tests/home/bodies/desktop/screens/` (gallery), `tests/docs/`, `tests/og/`, `tests/pair/`, `tests/shifts/`, `tests/thesis/`, `tests/content/` (wallpaper). `seal.test.ts`, which checks the review seal's address between the runtime and the site, and `downloadBrowser.mjs`, the download test's helper, stay at the root of `tests/`.

## Renames

| Before | After | Why |
| --- | --- | --- |
| `src/entry-server.tsx` | `src/entryServer.tsx` | kebab-case; its main export is `render`, a function |
| `src/office-hours/` | `src/officeHours/` | a folder's name is camelCase |
| `src/changelog/takes/LogData.ts` | `src/changelog/takes/logData.ts` | a `.ts` is camelCase |
| `src/home/bodies/kit/Narrow.tsx` | `src/home/bodies/kit/narrow.tsx` | its one export is a hook, `useNarrow` |
| `src/shared/lightUnder.tsx` (and its `.module.css`) | `src/shared/LightUnder.tsx` | its main export is the `LightUnder` component |
| `src/shared/sheet.tsx` (and its `.module.css`) | `src/shared/Sheet.tsx` | it exports components only (`StoryKeys`, `Revisions`, `Stamp`, `Define`) |
| `scripts/test-built.ts` | `scripts/testBuilt.ts` | kebab-case `.ts` |
| `tests/glass-drop.test.ts`, `menu-scroll`, `thesis-figures`, `thesis-lists` | `tests/shared/glassDrop.test.ts`, `tests/shared/menuScroll.test.ts`, `tests/thesis/thesisFigures.test.ts`, `tests/thesis/thesisLists.test.ts` | kebab-case `.ts` |
| `tests/download-browser.mjs` | `tests/downloadBrowser.mjs` | kept with the tests' names |
| `src/home/bodies/kit/talk.tsx` | `src/home/bodies/kit/Typing.tsx` | its main export is a component; named after `Typing` |
| `src/home/bodies/kit/app.tsx` | `src/home/bodies/kit/Tabs.tsx` | its main export is a component, `Tabs`, the first it exports |
| `src/shared/footer/parts.tsx` (and its `.module.css`) | `src/shared/footer/Links.tsx` | its main export is a component; named after `Links`, the footer's links |

## Judgment calls

- `talk.tsx`, `app.tsx` and `footer/parts.tsx` each export several components and values, and none is named as the file, so `althar/file-names` takes the first component for the main export and asks for a PascalCase name. Each is named after one of its components, `Tabs.tsx` as the rule suggests and the other two after the one that says what the file holds, rather than split: a split is a change of its own. `app.module.css`, which three views beside `Tabs.tsx` read, keeps its name.

- `App.tsx` and `env.d.ts` leave the root, which holds only entries, for `app/`. They could stay as the root of the app both entries render; moving them keeps the rule without an exception.
- `home/bodies/kit/pointer.module.css` and `crossfade.module.css` sit beside `Pointer.tsx` and `Crossfade.tsx` with another case today; CSS isn't under the naming rule, so they are left.
- `wallpaper.test.ts` reads only `content/wallpaper.ts`, so it mirrors `content/`; `shifts.test.ts` mirrors `shifts/`, whose grouping it tests.
- The site's folders already import each other round a cycle of ten (`home`, its bodies, hero and story, `lib`, `shared` and its footer and night, `shifts`): `lib/crawl.ts` reads `shifts/`, `shared/night/` reads `home/`. The plan leaves it as it is; it is today's.

## Checks

Every file placed once, no two at one place, no folder over 20, names as the rule says, tests in folders `src/` has, and no folder cycle but today's.

## Paths named elsewhere

- `package.json`: `build` runs `vp build --ssr src/entry-server.tsx` and `bun scripts/test-built.ts`; `exports['./highlights']` points at `src/changelog/takes/LogData.ts` (read by `packages/ui/src/chrome/TaskParts/TaskParts.stories.tsx`).
- Files that find something by their own place: `tests/gallery.test.tsx` (`../src/home/bodies/desktop/screens`, `../../../brand/export/screenshots`), `tests/meta.test.ts` (`../public`), `tests/wallpaper.test.ts` (`../../../brand/export`, `../public/og`); each gains a `../` per folder.
- `src/og/Card.tsx` names `tests/og.test.tsx`; `packages/runtime/tests/queueChecks.test.ts` names `tests/shifts.test.ts`.
- README (6 mentions) and `apps/desktop/release-notes/README.md`.
