# Conformance

How the native app is held to the Electron app: the same thing rendered by
both, captured in one format, and compared ([the plan](../../../docs/plans/native.md#verification-the-conformance-suite)).
The Electron app and the React kit are the oracle.

```
conformance/
  web/        captures the React kit's stories in Chromium (Bun + Playwright)
  compare/    compares a web capture with a native one, and writes the report
  budget/     C4's memory budget: each app's window side on the same seeded scenarios
  accepted.json   differences accepted, each with its reason; it may only shrink
  out/        captures, reports and budget results (not kept in git)
```

The native side's captures come from `althar-gallery` (`../crates/gallery`).

## A case

A case is one story, in one appearance, at one scale, with any variants:
`<story id>/<theme>@<scale>[+<variant>…]`, such as `primitives-button--primary/dark@1`
or `thread-message--long/light@1+w360+reduced`. Story ids are Storybook's
(`index.json`); the themes are `light` and `dark`; the scales are `1` and `2`.
The variants, each optional: `w<px>` a viewport width other than 900 (container
queries need several), `reduced` with reduced motion, `nohover` as a pointer
that can't hover (`hover: none`), `inactive` with the window not focused,
`pseudo` in the pseudo-locale.

Both sides write the same three files for a case, under
`out/<side>/<story id>/<theme>@<scale>/`, where `<side>` is `web` or `native`:

### `case.json`

```jsonc
{
  "story": "primitives-button--primary",
  "theme": "light",            // "light" | "dark"
  "scale": 1,                  // device pixels per CSS pixel
  "viewport": { "width": 900, "height": 900 },  // CSS pixels: the frame the story is laid out in
  "layout": "padded",          // the story's Storybook layout: "padded" (16 px around), "centered" or "fullscreen"
  "root": { "x": 16, "y": 16, "width": 120, "height": 32 },  // the box of what the story drew, in the viewport
  "settled": true,             // every animation had finished (or was stepped to its end) when captured
  "nodes": [ /* Node, in reading order */ ],
  "texts": [ /* Text, in reading order */ ],
  "focus": [ /* optional: Focus, one per Tab press from the start */ ]
}
```

`root` is the union of the border boxes of the story's top-level elements (on
the web, inside the preview's own `.ch-root` wrapper). The web side also
writes `infinite`, how many infinite animations it paused at their start, and
`looping` where the page kept animating from script (`settled` is then
false); the comparison doesn't read them.

Every box is in CSS pixels, relative to `root`'s top-left corner, as
`{ "x", "y", "width", "height" }` rounded to 0.01.

A **Node** is one meaningful node of the accessibility tree **a screen reader
gets**: on the web side, Chromium's full accessibility tree through the
DevTools protocol; on the native side, the AccessKit tree GPUI publishes
(`Window::debug_a11y_tree_json()` after `simulate_accessibility_activation`),
never the test-support snapshots, which only show what we registered.

```jsonc
{
  "role": "button",            // the ARIA role name, lower case (see Roles)
  "name": "Save",              // the accessible name, whitespace collapsed; "" if none
  "description": "",           // the accessible description (aria-describedby), whitespace collapsed
  "value": null,               // a field's or a slider's value, as text, or null
  "level": null,               // a heading's level, or null
  "states": ["disabled"],      // sorted; from: checked, mixed, expanded, collapsed, selected, disabled,
                               // pressed, focused, readonly, required, invalid, busy, modal, multiline
  "props": {},                 // only those present: "current" ("page", "step", "true", …), "haspopup"
                               // ("menu", "listbox", "dialog", …), "live" ("polite" | "assertive"),
                               // "valuemin", "valuemax", "valuenow" (numbers)
  "box": { "x": 0, "y": 0, "width": 120, "height": 32 },
  "depth": 1,                  // how many meaningful ancestors it has, within its layer
  "layer": 0                   // 0 for the page; 1, 2, … for each overlay, in the order they opened
}
```

**Layers.** What floats over the page (a dialog, a menu, a listbox's popup,
a tooltip, a popover) sits at the end of `<body>` on the web and wherever GPUI
defers it natively, so the two trees order it differently. Each overlay's
nodes are a layer of their own, numbered in the order the overlays opened,
and layers are compared one by one.

Only meaningful nodes are kept: those whose role is in the list below, and
`group`, `region`, `img`, `figure` or `form` only when they have a name. Generic containers,
static text and inline text boxes are left out (text is in `texts`), so the
two engines' different wrappers don't matter.

**Roles kept:** alert, alertdialog, article, banner, button, checkbox,
columnheader, combobox, complementary, contentinfo, dialog, figure, form,
grid, gridcell, group, heading, img, link, list, listbox, listitem, log,
main, menu, menubar, menuitem, menuitemcheckbox, menuitemradio, meter,
navigation, note, option, progressbar, radio, radiogroup, region, row,
rowheader, scrollbar, search, searchbox, separator (when focusable), slider,
spinbutton, status, switch, tab, table, tablist, tabpanel, textbox, timer,
toolbar, tooltip, tree, treegrid, treeitem.

A list the person scrolls draws only some of its rows on both sides; it must
draw the same ones, so a virtualised list's window (rows above and below the
view) is part of what is ported.

A **Text** is one line of painted text:

```jsonc
{ "text": "Save changes", "box": { "x": 12, "y": 8, "width": 86.5, "height": 18 }, "color": "#141417" }
```

`color` is the line's ink, as its style gives it, in `#rrggbb` (with `aa`
when not opaque), or omitted where a side can't say.

A **Focus** is where one Tab press put focus: `{ "index": 3, "visible": true }`,
`index` into `nodes` (the nearest node at or above the focused element, or -1
when focus left the story) and `visible` whether a focus ring shows. Up to 30
presses, stopping when focus comes back to where it started or to where the
first press put it.

One entry per laid-out line, whitespace collapsed, in reading order (top to
bottom, then left to right). Text that is painted but hidden (opacity 0, or
clipped away entirely, by an ancestor or by the frame) is left out.

A line is the inline text of one block on one line: a paragraph's bold word
and link are on its line, while a chip, a field, a flex item or anything
inline-block is a block of its own. Its text is as painted: after
`text-transform`, cut with "…" where `text-overflow` or a line clamp cuts it,
with a field's value or placeholder and generated content (`::before`,
`::after`) among it. Its box runs from its first printed character to its last
(to its "…" where cut) and isn't clipped; its `color` is its first run's.

### `shot.png`

The story's frame: the whole viewport, at `scale` device pixels per CSS
pixel, opaque, in sRGB, with the story's background (Storybook's `page`
background, which is the kit's `--n-2`).

### `motion.json` (only for stories with motion)

```jsonc
{
  "trigger": "mount",          // "mount" | "hover:<node index>" | "press:<node index>" | "play"
  "samples": [
    { "t": 0,   "nodes": [ { "index": 3, "opacity": 0, "dx": 0, "dy": 8, "scale": 0.96 } ] },
    { "t": 50,  "nodes": [ /* … */ ] }
  ]
}
```

`t` is milliseconds after the trigger. Samples are taken at 0, 25, 50, 75,
100, 150, 200, 300, 400, 600 and 1000 ms. The web side runs on Chromium's
virtual time (the DevTools protocol's `Emulation.setVirtualTimePolicy` with
begin-frame control), so animations, frame loops and timers all step
together; the native side advances its executor's clock. `index` points into
`nodes`, or a sample names a part by its test id (`"part": "segment-highlight"`)
where what moves isn't in the accessibility tree, as most decoration isn't.
`dx`/`dy` are its translation from where it settles, `scale` its scale,
`opacity` its effective opacity, and `color`/`background` its colours where
they change. Triggers beyond mount, hover and press (an exit, a change of
props, a drag) come with the stories that need them.

## Roles

Chromium's accessibility roles and GPUI's (AccessKit's) are both mapped to
the ARIA names above by `compare/roles.ts`: for example Chromium's
`MenuItemCheckBox` and AccessKit's `Role::MenuItemCheckBox` both become
`menuitemcheckbox`, and a `heading` keeps its level.

## Passing

A case passes when:

1. **The trees match:** layer by layer, the same nodes in the same order,
   with the same role, name, description, value, level, states and props.
2. **The boxes match:** every node's box within 1 px on each edge, and every
   text line's within 2 px; `root` within 1 px.
3. **The texts match:** the same lines with the same text, except that where
   a line is cut with "…" it may keep one grapheme more or less; and the same
   `color` where both sides give one.
4. **The pixels are close**, inside `root` only, with every text line's box
   masked out (text is held by rules 2 and 3, since two engines anti-alias
   glyphs differently): under 0.5% of those pixels differ by more than a
   colour distance of 0.1 in YIQ (pixelmatch's measure), anti-aliased edges
   excepted.
5. **Focus walks the same way**, where both sides recorded it.
6. **The motion matches:** each sample's values within 1% of their range
   (a spring's half-percent overshoot must show), and opacity within 0.02.

A case that fails is fixed, or listed in `accepted.json` with its reason,
who accepted it and the component it belongs to. A component's entries are
frozen when it is marked done, and from then on may only shrink. The report
lists every case with what failed, and a side-by-side picture: web, native and
their difference.

```jsonc
[
  {
    "case": "primitives-button--busy/*@*",  // a case's key, or a glob over keys
    "component": "Button",
    "rules": ["pixels"],      // the rules whose failure it accepts; or, in their place,
    "threshold": 0.02,        // the share of the judged pixels that may differ, and with
    "area": { "x": 0, "y": 0, "width": 24, "height": 24 },  // an area (frame CSS px), only there
    "reason": "The spinner's arc is drawn by each engine's own path rasteriser",
    "by": "…"
  }
]
```

## Running it

```bash
# The web side: every story, or those whose id matches (--variants none,w360,reduced adds variants)
bun apps/native/conformance/web/capture.ts --stories 'primitives-*' --themes light,dark --scales 1

# The native side
CARGO_TARGET_DIR=/home/user/native-target cargo run --release -p althar-gallery -- \
  capture --stories 'primitives-*' --themes light,dark --scales 1 --out apps/native/conformance/out/native

# The comparison and its report
bun apps/native/conformance/compare/compare.ts
```

## The memory budget

C4 ([the plan](../../../docs/plans/native.md#c4-budgets)) measures each app's
window side, its processes less the runtime, on the same scenarios: a profile
seeded through the desktop's end-to-end fixtures, the app brought to a screen,
and its memory sampled once the screen has settled and again after the
scenario's interaction (PSS on Linux; `phys_footprint` on macOS and the private
working set on Windows are named in `budget/memory.ts`, to be filled in).
`budget/budget.ts` says each option.

```bash
# The scenarios
bun run budget --list

# Electron, the desktop's build (built first with --build), on every scenario
bun run budget all --shots

# The native app on one, by its command
bun run budget thread-282 --app native -- /path/to/althar-native

# The native app's results held to the budget beside Electron's; non-zero when one fails
bun run budget --compare
```

Results go to `out/budget/<scenario>/<app>.json`, with the seeded profiles in
`out/budget/seeds/`. The native app has no driver yet, so it can't take a
scenario's steps: `--undriven` measures its window as it opens, and `--compare`
won't hold such a result to the budget.
