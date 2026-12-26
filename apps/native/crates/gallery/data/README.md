# The kit's stories and demo world, as data

Every story of the React kit (`packages/ui/src/**/*.stories.tsx`) and every
export of its demo world (`packages/ui/src/fixtures`), written as JSON so the
gallery renders the same case from the same values rather than a hand copy
([the plan](../../../../../docs/plans/native.md), "The kit").

Everything here but this README is generated: `stories/` and `fixtures/` by
[`scripts/stories.ts`](../../../scripts/stories.ts), `plays/` by
[`scripts/plays.ts`](../../../scripts/plays.ts) ([Plays](#plays)):

```
bun run stories          # in apps/native: writes stories/ and fixtures/
bun run stories:check    # writes nothing; fails if a file there is stale or written by nothing
bun scripts/stories.ts --index <storybook-static>/index.json   # also holds the ids to a Storybook build's
bun run plays            # writes plays/, and says how much of each area's plays it could write
bun run plays:check      # writes nothing; fails if a file there is stale or written by nothing
```

Don't edit the JSON by hand: change the story or the fixture and run it again.
A JSON file in a script's folders that it doesn't write is removed when it runs.

```
stories/<area>.json         the stories of packages/ui/src/<area>, e.g. stories/thread.json
fixtures/<folder>/<module>.json   one per module of src/fixtures, e.g. fixtures/world/models.json
plays/<area>.json           the plays of that area's stories, as scripts, e.g. plays/thread.json
```

What Electron has no counterpart of has no story in the kit either. Its stories
are native's own, written by hand in [`own/<area>.json`](../own) in the same
form and added to the area's (`browser-enginescene--*`: the browser engine on
its way, which Electron comes with).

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
    "entry": "@althar/ui/primitives",   // the kit's entry that exports it, or null
    "display": "inline-flex"            // its root's display, given the story's args (Elements)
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
{ "$element": "Kbd", "module": "src/primitives/Kbd/Kbd.tsx", "display": "inline-flex", "props": { "children": "↵", "onFill": true } }
{ "$element": "div", "props": { "style": { "display": "grid", "gap": 16 }, "children": [ /* … */ ] } }
{ "$element": "MovingBoard", "local": true, "props": {}, "renders": { /* what it returns */ } }
```

- With **`module`**, a component a module of the kit exports, by that export:
  the one a port renders. `src/storybook/States.tsx` (`States`) and
  `src/storybook/ThreadFrame.tsx` are the Storybook frames the gallery has its
  own of. **`display`** is the `display` its root has on the web, so the
  gallery lays it out as Chromium does among what's around it (an inline-level
  one lies in a line, as wide as it is): its first render, followed through the
  components it makes (a provider's children, a Radix trigger's `asChild`
  child) to the first HTML element, whose inline style, CSS-module classes (a
  rule of the class alone, outside any at-rule) or tag give it; `contents`
  where it renders nothing of its own but what a portal floats, and absent
  where it couldn't be followed (a part that must be inside its parent's
  context, as a menu's item).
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
`undefined` in an object is left out, as React reads it, but in a story's `args`, where it says what the story takes away. Anything else is a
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
| `{ "$undefined": true }` | `undefined` in an array, as a default, or as a story's arg. |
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

## Plays

A story's play drives it after it renders, through Testing Library and
user-event, and the web side's capture is the state it leaves the story in.
The native gallery can't run Testing Library, so each play is written here as a
script of steps both sides run: find an element as Testing Library finds it,
act on it as a person would, wait, and check what the person would see or what
the story's handlers were called with. The web side runs a script through
Playwright ([`conformance/web/plays.ts`](../../../conformance/web/plays.ts),
`capture.ts --plays real`), the gallery through its driver.

```jsonc
// plays/chrome.json
{
  "format": 1,
  "plays": {
    "chrome-attachpullrequest--attaching": {
      "file": "src/chrome/AttachPullRequest/AttachPullRequest.stories.tsx",
      "export": "Attaching",
      "steps": [
        { "do": "type", "target": { "role": "textbox", "name": "Its link or number", "wait": true, "in": "document" },
          "text": "https://github.com/AltharIDE/althar/pull/185{Enter}" },
        { "called": "onAttach", "with": ["https://github.com/AltharIDE/althar/pull/185", false] }
      ]
    }
  }
}
```

is this play:

```ts
play: async ({ args }) => {
  const page = within(document.body)
  await userEvent.type(await page.findByRole('textbox', { name: 'Its link or number' }), 'https://github.com/AltharIDE/althar/pull/185{Enter}')
  await expect(args.onAttach).toHaveBeenCalledWith('https://github.com/AltharIDE/althar/pull/185', false)
}
```

A play is keyed by its story's id; `unported: true` beside its steps says one
or more of them is `unported` (below), so the script isn't the whole play.
Every story with a play has an entry, the plays its story reuses
(`await Other.play(context)`) and the helpers it calls followed into it.

### Targets

A target is an element found the way Testing Library finds it. One of these
says how, with Testing Library's meaning:

| Key | Query | With |
| --- | --- | --- |
| `role` | `getByRole` | `name`, `description` (Text); `level`, `selected`, `checked`, `pressed`, `expanded`, `current`, `busy`, `hidden` |
| `text` | `getByText` | `matching`, its `selector`: only an element matching it; `ignore`: none matching it |
| `label`, `placeholder`, `title`, `displayValue`, `altText`, `testId` | `getByLabelText`, `getByPlaceholderText`, … `getByTestId` | |
| `ref` | one found before, by a `find` step's `as` | `index` where what was kept is a list |
| `focused: true` | whatever has focus (`document.activeElement`) | |
| `root: true` | the story's root itself (`canvasElement`) | |
| `body: true` | the document's body | |
| `closest` | the nearest element holding `of` (a target), or `of` itself, with this role, its own or its tag's (`li` is `listitem`); or, `{ "selector": "[data-status]" }`, matching that CSS selector (`closest()`) | |
| `selector` | the elements a CSS selector matches (`querySelector`, and with `all`, `querySelectorAll`) | |
| `js` | the element (or, with `all`, the list) an [expression](#expressions) comes to | |
| `walk` | a step through the document from `of`: `parent`, `previous`, `next` (`parentElement`, `previousElementSibling`, `nextElementSibling`) or, with `all`, `children` | |

A Text is a string, matched as Testing Library matches one (the whole text,
whitespace collapsed; any part and any case with `exact: false`), or a pattern,
`{ "regexp": "^Connect ", "flags": "i" }`.

- **`in`** is where it is looked for: the story's root when left out
  (`within(canvasElement)`), `"document"` for the whole document, where what
  floats over the story is (a menu, a dialog, a tooltip: `screen`,
  `within(document.body)`), or a target to look within.
- **`all: true`** finds every match (`getAllBy…`), and with **`index`** the one
  at that place, from the end when negative (`getAllBy…()[1]`, `.at(-1)`).
- **`wait`** says it may not be there yet (`findBy…`): `true` for 1000 ms, or
  that many.

A single target finds exactly one element, or fails, as `getBy…` does.

A selector, a walk and a `closest` by a selector read the document's
elements themselves. The gallery has those the kit's CSS engine drew (their
tags, their module classes by name, their attributes), so it finds an element
only among them, and says so where a walk starts from one that isn't: words
found by what they say are in the innermost of them their lines were painted
in. A `closest` by a role looks up the accessibility tree first, then among
those elements by the tags that have the role.

### Steps

| Step | What it does |
| --- | --- |
| `{ "find": Target, "as": "row", "optional"?: true }` | Finds an element (or, with `all`, a list) and keeps it, so later steps act on the very one found then (`{ "ref": "row" }`). `optional` is `queryBy…`: it may find nothing. |
| `{ "do": …, … }` | An action (below). |
| `{ "assert": …, "target": Target, …, "not"?: true }` | A check of the page (below). |
| `{ "called": "onSend", … }` | A check of a story's mock handler (below). |
| `{ "waitFor": [steps], "timeout"?: ms }` | Testing Library's `waitFor`: the steps again every 50 ms until they all hold, for up to 1000 ms or `timeout`. |
| `{ "step": "label", "steps": [steps] }` | Storybook's `step()`: its steps, under a label. |
| `{ "if": check, "steps": [steps], "else"?: [steps] }` | The play branched on what the page shows: `if` is an `assert` step (`present`, `absent`, a `measure`), and the steps that follow are those its answer chose. A test of several (`a == null \|\| box.width === 0`) is one `if` inside another, in the order the play asks them; where the play returns on it, `else` is the rest of the play. |
| `{ "let": "before", "js": Expression }` | What an [expression](#expressions) comes to now, kept as the play's `const` keeps it, for later expressions to read (`{ "n": "before" }`). |
| `{ "expect": Expression, "to": "toEqual", "args": [Expressions], "not"?: true }` | expect's matcher of any value, on what expressions come to. An `if` may ask one. |
| `{ "loop": "row", "of": Expression, "steps": [steps] }` | A loop over a list the page works out: the steps for each of what it holds, kept under the name in turn. |
| `{ "each": Target, "as": "card", "steps": [steps] }` | A loop over what a query finds: the steps for each element in turn, kept as `as`. |
| `{ "measure": Measure, "as": "width" }` | A number kept, as the play's `const` keeps it (below); `{ "measure": { "rect": Target }, "as": "from" }` keeps a whole box. |
| `{ "known": "<expect(…)>", "holds": true }` | A check the play makes of values it has without the page (a fixture's length); `holds` says whether it does. |
| `{ "fail": "<source>" }` | The play throws here. |
| `{ "unported": "<source>", "why": "…" }` | What couldn't be said as a step, its source and why: never left out. |

A loop over values the play knows (a list of names, a fixture) is unrolled into
the steps of each; a helper the stories file defines is followed into its
steps; a value the play works out without the page (a fixture's title, a date
from the clock, an arg) is written as the value.

#### Actions

| `do` | With | As user-event (or Testing Library) does it |
| --- | --- | --- |
| `click`, `dblClick`, `tripleClick`, `hover`, `unhover` | `target` | A press, or the pointer over it or off it. |
| `type` | `target`, `text`; `skipClick`, `initialSelectionStart`, `initialSelectionEnd` | Clicks the target (unless `skipClick`), then types at the end of what it holds. |
| `keyboard` | `keys` | Keys on what has focus. |
| `clear` | `target` | Selects what the field holds and deletes it. |
| `tab` | `shift` | Tab, or Shift-Tab. |
| `paste` | `text` | A paste of the text into what has focus. |
| `select`, `deselect` | `target`, `options` | Options of a `select`, by their values, or as targets to press. |
| `upload` | `target`, `files` | Files given to a file input: `{ "$file": "notes.md", "type": "text/markdown", "size": 12 }`. |
| `focus`, `blur` | `target` | The element's `focus()`, `blur()`. |
| `fire` | `event`, `target`, `init` | `fireEvent[event](target, init)`: a DOM event, as the play fired it. |
| `scroll` | `target`; `top`, `left`, `into`, `centre` | The element's `scrollTop`, `scrollLeft` set, or `scrollIntoView()`, into the middle with `centre`. |
| `pointer` | `actions` | `user.pointer([…])`: each presses (`"keys": "[MouseLeft>]"`) or lets go (`[/MouseLeft]`) at a place in the window (`coords`, an expression) or on a `target`, or just moves there. The button stays down from one step to the next. |
| `selectWords` | `target` | The words of an element selected (`range.selectNodeContents()`, `selection.addRange()`), as dragging over them selects them. |
| `caret` | `target`, `start`, `end` | `setSelectionRange`; `"end"` is the end of its value. |
| `wait` | `ms` and `clock: "real"`, or `frames` | The play waited that long on the real clock (`setTimeout`), or that many animation frames. No play uses fake timers. |
| `clearCalls` | `spy`; `local`, `prop` | A mock's calls forgotten (`mockClear()`), by its arg, or as a `called` step says a mock that isn't one. |

A `scroll`'s `top` and `left` are measures. A `fire`'s `init` may be an expression, `{ "js": Expression }`, where the
event says where on the page it is.

`text` and `keys` are user-event's: characters as typed, `{Enter}` a key
pressed and let go, `{Shift>}` held until `{/Shift}`, `{{` a brace. A key held
stays down into later steps, as the play's do, until it is let go or the play
ends.

#### Checks

| `assert` | With | expect's |
| --- | --- | --- |
| `present`, `absent` | | `toBeInTheDocument()`, or `queryBy…` finding none (`toBeNull()`, `not.toBeInTheDocument()`) |
| `visible`, `focused`, `disabled`, `checked`, `mixed`, `required`, `invalid`, `empty` | | `toBeVisible()`, `toHaveFocus()`, `toBeDisabled()` (`not`: `toBeEnabled()`), `toBeChecked()`, `toBePartiallyChecked()`, `toBeRequired()`, `toBeInvalid()`, `toBeEmptyDOMElement()` |
| `text` | `text` (Text), or `equals`; `times` | `toHaveTextContent(text)`; its `textContent` exactly; with `times`, how many times its text has the pattern (`text.match(/done/g)` has that length) |
| `attribute` | `name`, `value` (Text) | `toHaveAttribute(name, value)`; without `value`, that it has it |
| `style` | `property`, `value`; `inline` | `toHaveStyle({ property: value })`, its computed style; with `inline`, its own (`el.style.width`), where a property not set is `""` |
| `value`, `displayValue` | `value` | `toHaveValue(value)`, `toHaveDisplayValue([Text…])` |
| `name`, `description` | `text` (Text) | `toHaveAccessibleName`, `toHaveAccessibleDescription` |
| `count` | `count`, or `min` and `max` | how many an `all` target finds |
| `texts` | `texts` | the `textContent` of each an `all` target finds, `toEqual` |
| `focusWithin` | | focus is in it (`contains(document.activeElement)`) |
| `same`, `contains` | `other` (a target) | `toBe(other)`, `toContainElement(other)` |
| `role` | `role` | its role, its own or its tag's (`tagName` was `'LI'`) |
| `before` | `other` | it comes before `other` in the document (`compareDocumentPosition`) |
| `measure` | `left`, `is`, `right`, `digits` | two measures compared (below) |

`not: true` turns any of them round (`expect(…).not`).

A **measure** is a number: itself; an element's box now,
`{ "box": "top", "of": Target }` (`left`, `bottom`, `right`, `width`,
`height`, `x`, `y`: `getBoundingClientRect()`), or of a box kept,
`{ "box": "top", "measured": "from" }`; its scroll, client or offset size,
`{ "scroll": "width", "of": Target }` (`scrollWidth`; `client`, `offset`;
`width`, `height`, `top`, `left`); a number kept, `{ "measured": "width" }`; or
worked out, `{ "op": "-", "of": [measure, measure] }` (`+ - * /`, and `abs`,
`min`, `max`, `round`, `floor`, `ceil`). `is` is `==`, `>`, `>=`, `<`, `<=`, or
`≈`, expect's `toBeCloseTo`: closer than half of 10 to the minus `digits`
(2 when left out). `{ "js": Expression }` is the number an expression comes to.

#### Expressions

What a play works out from the page with JavaScript of its own (`rows(canvas).map((one) => one.dataset.row)`) is said as
that expression, with what the play knows without the page written in as values and its helpers written in as functions,
and each runner works it out on the page as it is then. It only reads: one that would do something to the page, or wait,
isn't said so. It is an object with one of:

| Key | Comes to |
| --- | --- |
| `v` | the value, as data has it (`$regexp`, `$undefined`, expect's matchers among them) |
| `n` | what a name stands for: a function's parameter, or what a `let` or a `loop` kept |
| `q` | what a target finds: an element, or its list with `all`; with `maybe`, `null` where nothing is there. A target in it may hold an expression (`"in": { "js": … }`) |
| `one` | the one element of a list, or a failure where it holds none or several |
| `get` | `[of, key]`: `of.key`, of nothing where `of` is nothing |
| `do` | `[of, method, [args]]`: `of.method(…args)`, the same |
| `call` | `[function, [args]]` |
| `global` | something of the browser's: `Array`, `Math`, `Number`, `getComputedStyle` |
| `fn` | a function of these parameters, that comes to `is` or runs the statements `does` |
| `op` | `[operator, left, right?]`, JavaScript's |
| `pick` | `[test, yes, no]` |
| `list`, `object` | made of these, `{ "spread": … }` among them |
| `m`, `rect` | a measure's number, a box kept by a `measure` step |
| `spy` | a mock handler, for `.mock.calls` |

A function's statements are `{ "let", "be" }`, `{ "set", "be" }`, `{ "ret" }`, `{ "when", "yes", "no" }`, `{ "for", "of",
"do" }` and `{ "throw" }`. The gallery knows the properties and methods of an element, a list and a text that plays read
([`plays/work.rs`](../src/plays/work.rs)), and says which it doesn't.

A **`called`** step checks a mock handler of the story's args, by the arg it
is (`question.onAnswer` for one inside another, `needs.1.onOpen` for one of a
list's, `run.props.onRun` for one an element among the args is given): that it
was called (`toHaveBeenCalled`), `times` times, `with` those arguments
(`toHaveBeenCalledWith`), the `last` time with them, or the `nth`. Its
arguments are values as above, and expect's asymmetric matchers as
placeholders: `{ "$anything": true }`, `{ "$any": "String" }`,
`{ "$objectContaining": { … } }`, `{ "$arrayContaining": [ … ] }`,
`{ "$stringContaining": "…" }`, `{ "$stringMatching": Text }`.

**`local`** says a runner may not be able to read the mock by that, and says
so rather than failing where it can't (`clearCalls` has it too):

- The mock is one the stories file makes for itself, not an arg, named as the
  play names it (`opened`). The page can't reach it. **`prop`** beside it is
  the prop the story hands it to a component as (`onOpen={opened}`), or hands a
  function that calls it with just what it was given
  (`onOpen={(id) => { opened(id); close() }}`), where that is the only function
  the story hands anything under that name: the gallery, which draws the story
  from its render and logs each function's calls by its key, reads the mock's
  calls as that prop's. Without `prop` nothing drawn stands for it.
- The mock is an arg, by its path, but the args have another function under
  the same key (each of `needs` has its own `onOpen`). The page reads it by its
  path. The gallery's log can't tell whose call was whose, so it answers only
  what is so either way (none of them was called, so this one wasn't) and
  leaves the rest unread.

### Running a script

As the web runner does, so that a script means what its play means:

- The story is drawn with its play left out (Storybook's `embed=true`), then
  the steps run in order, stopping at the first that fails.
- Actions are a person's (the pointer moved and pressed, keys pressed), as the
  native driver's are. After each, a frame and a task, as user-event waits a
  task after its own: what the action set going (a render, focus moved back) is
  done. A press no pointer can make where the play made it (an element outside
  the viewport) is made as the play made it.
- A target a step needs is looked for up to 1000 ms, and a check or a `called`
  is given up to 1000 ms to hold: input from outside the page comes at its own
  pace, a frame later than user-event's. Inside a `waitFor`, each is tried once
  and the `waitFor` tries again, on every change to the page and every 50 ms, as
  Testing Library's does.
- After the last step the pointer is taken off the page, unless the play last
  rested it somewhere (`hover`): user-event's pointer leaves no `:hover`
  behind, a person's stays where it pressed. Then what the preview's
  `afterEach` does after a play: animations let finish, then focus put down
  (`blur`).

The web runner can also make the actions as the play did, through user-event
in the page (`--input testing-library`), the whole script run there so that
nothing comes between its steps but what the play waited; the motion capture
runs a script so, on its clock, from the story's first frame.

### What isn't said yet

`bun run plays` says per area how many plays it wrote with every step, and what
its unported steps most often are; `--unported` lists each. Today they are a
value worked out from the page that no step says (a branch on a measure, a
list mapped to something), a text selection made by hand (`createRange`,
`getSelection`), a drag with coordinates (user-event's `pointer`), and a
computed style read outright (`getComputedStyle`).
