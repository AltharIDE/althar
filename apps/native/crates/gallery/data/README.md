# The kit's stories and demo world, as data

Every story of the React kit (`packages/ui/src/**/*.stories.tsx`) and every
export of its demo world (`packages/ui/src/fixtures`), written as JSON so the
gallery renders the same case from the same values rather than a hand copy
([the plan](../../../../../docs/plans/native.md), "The kit").

Everything here but this README is generated, by
[`scripts/stories.ts`](../../../scripts/stories.ts):

```
bun run stories          # in apps/native: writes this folder
bun run stories:check    # writes nothing; fails if a file here is stale or written by nothing
bun scripts/stories.ts --index <storybook-static>/index.json   # also holds the ids to a Storybook build's
```

Don't edit the JSON by hand: change the story or the fixture and run it again.
A JSON file here that the script doesn't write is removed when it runs.

```
stories/<area>.json         the stories of packages/ui/src/<area>, e.g. stories/thread.json
fixtures/<folder>/<module>.json   one per module of src/fixtures, e.g. fixtures/world/models.json
```

## A stories file

```jsonc
{
  "format": 1,
  "now": "2026-12-10T12:00:00.000Z",   // the instant the clock read while the stories were made (below)
  "unread": [],                         // { "file", "why" }: a stories file of this area that couldn't be read
  "stories": [ /* Story, in file order, then in the file's order */ ]
}
```

### A story

```jsonc
{
  "id": "primitives-button--busy",      // Storybook's id, as its index.json has it
  "title": "Primitives/Button",
  "name": "Busy",
  "file": "src/primitives/Button/Button.stories.tsx",   // from packages/ui
  "export": "Busy",                     // the story's export in that file
  "component": {                        // the meta's component, or null when the file names none
    "name": "Button",                   // its export
    "module": "src/primitives/Button/Button.tsx",       // the module that defines it
    "entry": "@althar/ui/primitives"    // the kit's entry that exports it, or null
  },
  "args": { "busy": true, "children": "Starting", "onClick": { "$fn": "onClick", "mock": true }, "variant": "default" },
  "defaults": { "size": "medium", "type": "button" },
  "argTypes": {},
  "render": null,
  "decorators": [],
  "layout": "padded",
  "theme": "light",
  "background": { "name": "page", "value": "var(--n-2)" },
  "viewport": null,
  "parameters": {},
  "globals": {},
  "play": true
}
```

- **`args`** are Storybook's: the preview's, the meta's and the story's,
  each over the last (`{ ...preview.args, ...meta.args, ...story.args }`).
- **`defaults`** are the component's own defaults for the props `args` leave
  out, as react-docgen reads them from where the component takes its props
  (what Storybook's Controls show). `args` over `defaults` is every prop the
  component is given. A default that names something rather than being a
  literal is `{ "$code": "TaskStatus.Running" }`.
- **`render`** is `null` when the story renders its component from its args
  (Storybook's default: `<component {...args} />`). Otherwise it is what the
  story's (or its meta's) `render` returns, as elements (below).
- **`decorators`** are what each decorator returns, with `{ "$story": true }`
  where the story goes. The first is innermost, as in Storybook: the story's
  own, then its meta's. Outside all of them is the preview's own, the same for
  every story and not written here: `<div class="ch-root">`, with the theme on
  the document's root (`data-theme`).
- **`layout`** is `parameters.layout`: `padded` (16 px around), `centered` or
  `fullscreen`. **`theme`** is `light` or `dark`. **`background`** is the
  preview's background global and its value. **`viewport`** is `null`, or the
  viewport global as `{ "name", "width", "height" }` in pixels
  (`mobile1` is 320 × 568).
- **`parameters`** are the rest of the merged parameters a drawing reads: most
  often `pseudo`, the states storybook-addon-pseudo-states forces (`hover`,
  `focus`, `focusVisible`, `active`, each a list of selectors), and the kit's
  own (`width`, `maxWidth`, `grid`, `bare`, `term`), which its decorators read
  and which their trees here already reflect. Storybook's own (`docs`, `a11y`,
  `controls`, `options`, `actions`) are left out.
- **`globals`** are any globals other than theme, background and viewport.
- **`play`** says the story has a play function. Storybook runs it after the
  story renders, so the web side's capture of the story is the state the play
  leaves it in, not its first render. `render` and `decorators` are first
  renders: a port of a story with a play has to do what the play does.

## Elements

A React element is written as the component it makes and its props:

```jsonc
{ "$element": "Kbd", "module": "src/primitives/Kbd/Kbd.tsx", "props": { "children": "↵", "onFill": true } }
{ "$element": "div", "props": { "style": { "display": "grid", "gap": 16 }, "children": [ /* … */ ] } }
{ "$element": "MovingBoard", "local": true, "props": {}, "renders": { /* what it returns */ } }
```

- With **`module`**, a component a module of the kit exports, by that export:
  the one a port renders. `src/storybook/States.tsx` (`States`) and
  `src/storybook/ThreadFrame.tsx` are the Storybook frames the gallery has its
  own of.
- With neither `module` nor `local`, an HTML or SVG element (`div`, `span`,
  `rect`), or one of React's own: `Fragment`.
- With **`local`**, a component no module of the kit exports: the story's own
  (a harness with state, a row of examples). **`renders`** is its first render,
  followed up to four components deep; `{ "$thrown": "…" }` if it threw.
- `props` are sorted by name; `children` is a string, an element, or an array
  of them. `style` is React's (camelCase, numbers in pixels). `className` from a
  CSS module is `<its file from packages/ui>#<class>`, as
  `src/storybook/States.module.css#stage`, so its rules can be found.
- A first render answers each hook with its initial value: `useState` its
  initial state, `useMemo` its value, `useContext` the context's default,
  `useSyncExternalStore` its snapshot; effects don't run, setters do nothing,
  `useId` gives `«r0»`, `«r1»`… per story.

## Values

What JSON has is written as itself. Object keys keep the source's order,
which can be the order a list renders in; `args`, `defaults`, `argTypes`,
`parameters`, `globals`, props and a fixture file's exports are sorted.
`undefined` in an object is left out, as React reads it. Anything else is a
placeholder: an object whose first key starts with `$`.

| Placeholder | What it stands for |
| --- | --- |
| `{ "$fixture": "world/models#/MODEL_LIST/0" }` | An object of the demo world: the file `fixtures/world/models.json`, at that JSON pointer. Each such object is written once, where it is first met, and referred to everywhere else, so a story that shows a fixture's task says which. A reference always points at the value itself, never at another reference. |
| `{ "$arg": "items" }` | In `render` and `decorators`: the object that is the story's `args.items`. |
| `{ "$story": true }` | Where a decorator puts the story; `props` beside it when it passes any. |
| `{ "$fn": "onOpen" }` | A function: its own name, or, unnamed, the prop or key it is under. |
| `{ "$fn": "onClick", "mock": true }` | A mock from `storybook/test`'s `fn()`, by the arg it stands for: a handler a play can assert on. |
| `{ "$fn": "model", "module": "src/fixtures/world/models.ts" }` | A function or component the kit exports, by its export and module. |
| `{ "$element": … }` | A React element (above). |
| `{ "$date": "2026-12-10T00:00:00.000Z" }` | A `Date`, in UTC (`null` if invalid). |
| `{ "$set": [ … ] }`, `{ "$map": [[key, value], …] }` | A `Set`, a `Map`, in insertion order. |
| `{ "$undefined": true }` | `undefined` in an array, or as a default. |
| `{ "$number": "Infinity" }` | `Infinity`, `-Infinity` or `NaN`. |
| `{ "$instance": "TerminalSession" }` | An instance of a class; `fields` beside it when its fields are all plain values. |
| `{ "$code": "TaskStatus.Running" }` | A default that isn't a literal, as its source. |
| `{ "$thrown": "…" }` | A render, decorator or component that threw on its first render. |
| `{ "$cycle": true }` | An object inside itself, in a story. |
| `{ "$object": { … } }` | A plain object some of whose own keys start with `$`, so it isn't read as a placeholder. |
| `$bigint`, `$symbol`, `$regexp` (+ `flags`), `$error` (+ `message`), `$url`, `$promise`, `$bytes` (a length), `$blob` (+ `size`), `$node` (a DOM node's tag), `$context` | What each says; none is in the kit's stories or fixtures today. |

Strings are as the kit has them, in English: words come from `@althar/words`.
An asset a story imports by URL (`recording.gif?url`) is its path from the
repository's root.

## How the values are made

Each stories module is imported under Bun on jsdom, as the kit's story tests
import it under Vitest; Storybook's CSF tools read each file for its stories'
ids, names and order, as its indexer does. So that the files are the same on
every run and every machine:

- The clock reads one instant, `now` above (2026-12-10 12:00 UTC), and the
  time zone is UTC: a story's `Date.now() + 60_000` is written as that number.
- `Math.random` is seeded by the story's id.
- A fixture file is written after the fixtures it imports, so an object it has
  from one of them is a reference there.

Two exports of `outputs/ChangeSet/MergeNeeds.stories.tsx` make one id three
times over: data it exports (`BLOCKED`, `WAITING`, `ITS_OWN`) and the stories
`Blocked`, `Waiting`, `ItsOwn`. Storybook's index keeps the data's name, and
its preview renders the story; the story is what is written here.
