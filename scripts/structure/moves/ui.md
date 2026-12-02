# @althar/ui after the move

The kit keeps its layers, its areas and its component folders as they are, each area on its entry. What changes:

- **The two folders over the cap split by concern:** `lib/` (33 code files) into `motion/`, `code/` and `dom/`; `fixtures/` (36) into the demo world's parts.
- **Storybook's two pages** at the root of `src/`, `Introduction.mdx` and `Principles.mdx`, move into `storybook/`, beside the components they render. The root keeps `opening.ts`, an entry.
- **Four files take the case of their main export**, and one `.ts` named in PascalCase becomes camelCase (below).
- **Tests mirror the folders of what they test** (`tests/Markdown.test.tsx` → `tests/thread/Markdown/Markdown.test.tsx`).

1,259 files; 242 move (77 under `src/`, 164 tests, the workbench's parts).

## Folder names

A folder is camelCase, except one named after the PascalCase component it holds (`TaskCard/` with `TaskCard.tsx`), which keeps that name. A folder is never renamed by its case alone: on a Mac's or Windows' disk, which ignores case, the folder keeps its old case and drifts from git's index.

Twelve component folders hold a family of components, or only their stories, rather than one component of their name; they keep their PascalCase too, since camelCase would be a rename by case alone: `composer/Commands` (`CommandPanel.tsx`, `commands.ts`), `foundations/Tokens`, `screens/ProjectHome` and `screens/Windows` (stories), `setup/Phones` (`PairPhone`, `PhoneList`), `setup/TaskPreviews`, `setup/ToolTiles`, `thread/Canvas`, `thread/ClearChat` (`ClearChatDialog`, `ClearedLine`), `thread/Code` (`CodeView`, `CodeLines`, `CodeRef`), `thread/Situations` (stories), `thread/UndoTurn` (`UndoTurnDialog`).

## Folders

The layers and areas, unchanged, each on its entry (`@althar/ui/<area>`, from its `index.ts`):

| Folder | What it holds |
| --- | --- |
| `src/foundations/`, `src/seal/` | Tokens, icons, brand and project marks, the light and the halftone mark, the vocabularies, the system's keys; the review seal |
| `src/primitives/` | General parts: buttons, menus, popovers, fields, panels, and the parts every area shares |
| `src/thread/`, `composer/`, `coordinator/`, `board/`, `dock/`, `home/`, `outputs/`, `browser/`, `chrome/`, `setup/` | The ten areas of parts, apart from each other, a folder per component, as ARCHITECTURE.md's layer table describes them |
| `src/screens/` | Whole screens made from the parts |
| `src/storybook/` | Storybook's own pages and frames, now with their `.mdx`: `Introduction.mdx`, `Principles.mdx`, `States`, `ThreadFrame`, the lane |
| `src/styles/` | The tokens, light and dark, and the base |

`thread/` holds 66 component folders and one file, its `index.ts`; the largest folder in it is `Canvas/`, 10 code files. No folder in the kit holds more than 14 after the move.

The two folders split:

| Folder | What it holds |
| --- | --- |
| `src/lib/motion/` | Motion: whether to reduce it, springs (`motion.ts`, `spring.ts`), lists and sizes that move (`ListMotion.tsx`, `SizeMotion.tsx`), what shows while a thing closes (`Afterimage.tsx`), arrivals in a thread (`arrivals.ts`), the composer's edge changing shape (`edgeMorph.ts`), a drawing's beats (`useBeat.ts`), dragging to reorder (`useReorder.ts`), a title as it is typed (`typedTitle.ts`), and text paced as it streams (`pace.ts`) |
| `src/lib/code/` | Code and commands as text: a file's colours, worked out off the thread (`syntax.tsx`, `syntax.worker.ts`, `shiki.ts`), long runs drawn in chunks (`chunks.ts`), a command at a glance (`commandGlance.ts`), a run's command (`runCommand.ts`), and where a path gives way (`shortPath.ts`) |
| `src/lib/dom/` | A component's plumbing: controlled state (`controlled.ts`), root props (`props.ts`), class names and custom properties (`cx.ts`, `cssVars.ts`), focus given back or moved quietly (`refocus.ts`, `focusQuietly.ts`), being on screen (`onScreen.ts`), an overlay's side (`overlay.ts`), drag over (`dragOver.ts`), the theme (`theme.ts`), a part's rhythm (`rhythm.ts`), safe links (`safeHref.ts`), and a thread that follows its end over its virtual list (`stick.ts`, `virtual.ts`) |
| `src/lib/qrcodegen/` | Unchanged: the vendored QR encoder |
| `src/fixtures/world/` | The demo world every story stands in: Meridian and its task (`meridian.tsx`, `fixtures.module.css`), the demo models (`models.ts`), the projects' marks (`marks.ts`) |
| `src/fixtures/thread/` | What a thread shows: code, diffs, diagrams, a long command, a recorded review, reviews, stuck work, a stream, shots and a recording, tools' artifacts, pages, a queue's send-back, computer use (14 files) |
| `src/fixtures/work/` | A task's work: the board's cards and kinds, the dock, outputs, line comments, the coordinator's side, automations |
| `src/fixtures/home/` | The home and the window's chrome: the home, the edge, the finder, the switcher, load, plan usage, a report |
| `src/fixtures/setup/` | Setup and Settings: the first run, tools, computers, rules, what's new |

`lib/index.ts` stays, the `@althar/ui/lib` entry.

## Layers after the move

`layers.js` places modules by folder globs (`thread/**`, `lib/**`, `fixtures/**`), and no exception's path moves, so the table reads as it does. The lines worth changing are lib's comment, to name its new folders, and `exempt`, which goes:

```js
    {
      /* Helpers that know nothing of Althar: motion, code and commands as text, and a component's plumbing (lib/motion, lib/code, lib/dom). */
      name: 'lib',
      modules: ['lib/**'],
    },
```

Checked with lint's own placing (`placesOf` from `lint/layers.js`) over every value import in `src/`, before and after: no import up a layer or across the parts' areas but the exceptions, every module placed, and every exception still used.

## Renames

| Before | After | Why |
| --- | --- | --- |
| `foundations/Logo/Logo.paths.ts` | `foundations/Logo/logoPaths.ts` | a `.ts` is camelCase; `logo.paths.ts` would keep a dot no other module has |
| `coordinator/Issue/glyphs.tsx` | `coordinator/Issue/Glyphs.tsx` | it exports components only (`StatusGlyph`, `PriorityGlyph`) |
| `screens/Automations/marks.tsx` | `screens/Automations/Marks.tsx` | its main exports are components (`AutomationChip`, `RunMark`, `RunMarks`) |
| `screens/Welcome/scenes.tsx` (and its `.module.css`) | `screens/Welcome/Scenes.tsx` | it exports the four scenes, components |
| `fixtures/meridian.tsx` | `fixtures/world/meridian.ts` | its one component, `Dash` (the partner dashboard the shots draw), has a file of its own, `fixtures/world/Dash.tsx`, and the demo world is data |
| `workbench/parts.tsx` | `workbench/Parts.tsx` | a family of components (`ComputerHome`, `ProjectScreen`, `WindowFrame`) with the values they share; its main export is its first component |
| `tests/Code.bench.ts`, `Terminal.bench.ts`, `Terminal.test.ts`, `HomeWelcomeMorph.test.ts`, `LaunchArrive.test.ts` | `code.bench.ts`, `terminal.bench.ts`, `terminal.test.ts`, `homeWelcomeMorph.test.ts`, `launchArrive.test.ts`, in their folders | a `.ts` is camelCase |

These are case-only renames of files, which a move can make. `thread/Markdown/fresh.tsx` stays camelCase: its main export is `Freshness` and its hooks, with `FreshWhole` beside them. About twenty files export a component beside other values under a name that isn't one of them (`Chips.tsx`, `Shell.tsx`, `ConnectParts.tsx`); they keep their PascalCase.

## Judgment calls

- **A component's folder is held by lint as it is kept.** `althar/file-names` takes a PascalCase folder that holds a component's file or its stories (`ClearChat/`, `Tokens/`), and a test's folder that mirrors one, as a component's folder; before, it took only a folder holding the component of its name.
- **Companions keep their subject's name.** `Board.stories.tsx`, `Board.module.css` and `Board.test.tsx` are named for `Board.tsx`, PascalCase, though a stories file's main export is its meta and a test exports nothing. A `.ts` test is camelCase either way.
- **Tests mirror the component folders by their names** (`tests/thread/Markdown/`), so a test's folder is judged as the folder it mirrors.
- **`lib/` splits by what a helper is about**, not by hook or not: `stick.ts` and `virtual.ts` (a thread following its end) go with the plumbing in `dom/`, since `motion/` is about things that move.
- **`fixtures/` splits by what the demo shows**, with what every story needs (`meridian.tsx`, `models.ts`, `marks.ts`) in `world/`. Splitting by the kit's ten areas instead would make most folders one or two files.
- **`thread/` keeps its 66 component folders side by side.** None is over the cap; grouping them would change no rule and every import.
- **Tests of several areas at once** stay at the root of `tests/`: `buttons.test.ts`, `pureEdges.test.ts`, `wordsEdges.test.ts`, `Sheen.test.tsx`, and the story runners (`stories.*.test.tsx`, `stories.ts`, `storyRender.test.tsx`), `layers.test.ts`, `tokens.test.ts` and `setup.ts`. Tests of an area's several parts mirror the area (`CoordinatorParts`, `HomeParts`, `SetupParts`, `chromeBars`); `StoppedScreens` mirrors `screens/`.
- Today's folder cycles stay as they are, and none is new: `foundations` with `Marks`, `ProjectMark` and `brands`; `board/AcceptCard` with `BoardCard`; `thread/Code` with `Markdown`; `setup/ReviewSeal` with `TaskPreviews`.

## Checks

Every file placed once, no two at one place (nor two that differ only by case), no folder renamed by its case alone, no folder over 20, names as the rule says, companions named as their subject, tests in folders `src/` has, no folder cycle but today's, and the layers hold with lint's own placing.

## Paths named elsewhere

- `.storybook/main.ts` names `../src/Introduction.mdx` and `../src/Principles.mdx`.
- `brand/tests/drift.test.ts` names `foundations/Logo/Logo.paths.ts`.
- Tests that name moved paths as strings: `tests/pace.test.tsx` (`lib/pace.ts`), `tests/launch.test.tsx` (`../src/styles/tokens.css`, by its own place), and `src/thread/TaskFace/TaskFace.module.css`, which names `tests/jumpClearsFloats.test.tsx`.
- Comments in `src/` naming lib's files (`lib/chunks.ts`, `lib/motion.ts`), and the demo content of `fixtures/reviewFindings.ts`, which needn't change.
- `package.json`'s `exports`, `vite.config.ts`'s coverage excludes, `layers.js`'s exceptions, `tests/buttons.test.ts` and `packages/testing/tests/lintRules.test.ts` name only folders that keep their names.
- ARCHITECTURE.md and `docs/decisions/desktop-app.md` name a few moved paths.
