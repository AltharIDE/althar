# Conformance

How the native app is held to the Electron app: the same thing rendered by
both, captured in one format, and compared ([the plan](../../../docs/plans/native.md#verification-the-conformance-suite)).
The Electron app and the React kit are the oracle.

```
conformance/
  web/        captures the React kit's stories in Chromium (Bun + Playwright)
  compare/    compares a web capture with a native one, and writes the report
  accepted.json   differences accepted, each with its reason; it may only shrink
  out/        captures and reports (not kept in git)
```

The native side's captures come from `althar-gallery` (`../crates/gallery`).

## A case

A case is one story, in one appearance, at one scale: `<story id>/<theme>@<scale>`,
such as `primitives-button--primary/dark@1`. Story ids are Storybook's
(`index.json`); the themes are `light` and `dark`; the scales are `1` and `2`.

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
  "texts": [ /* Text, in reading order */ ]
}
```

Every box is in CSS pixels, relative to `root`'s top-left corner, as
`{ "x", "y", "width", "height" }` rounded to 0.01.

A **Node** is one meaningful node of the accessibility tree:

```jsonc
{
  "role": "button",            // the ARIA role name, lower case (see Roles)
  "name": "Save",              // the accessible name, whitespace collapsed; "" if none
  "value": null,               // a field's or a slider's value, as text, or null
  "level": null,               // a heading's level, or null
  "states": ["disabled"],      // sorted; from: checked, mixed, expanded, collapsed, selected, disabled,
                               // pressed, focused, readonly, required, invalid, busy, modal, multiline
  "box": { "x": 0, "y": 0, "width": 120, "height": 32 },
  "depth": 1                   // how many meaningful ancestors it has
}
```

Only meaningful nodes are kept: those whose role is in the list below, and
`group`, `region` or `img` only when they have a name. Generic containers,
static text and inline text boxes are left out (text is in `texts`), so the
two engines' different wrappers don't matter.

**Roles kept:** alert, alertdialog, button, checkbox, columnheader, combobox,
dialog, grid, gridcell, group, heading, img, link, list, listbox, listitem,
log, menu, menubar, menuitem, menuitemcheckbox, menuitemradio, meter,
navigation, option, progressbar, radio, radiogroup, region, row, rowheader,
scrollbar, searchbox, separator (when focusable), slider, spinbutton, status,
switch, tab, table, tablist, tabpanel, textbox, timer, toolbar, tooltip,
tree, treegrid, treeitem.

A **Text** is one line of painted text:

```jsonc
{ "text": "Save changes", "box": { "x": 12, "y": 8, "width": 86.5, "height": 18 } }
```

One entry per laid-out line, whitespace collapsed, in reading order (top to
bottom, then left to right). Text that is painted but hidden (opacity 0, or
clipped away entirely) is left out.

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
100, 150, 200, 300, 400, 600 and 1000 ms, with the web side's animations
paused and stepped and the native side's clock advanced. `index` points into
`nodes`; `dx`/`dy` are its translation from where it settles, `scale` its
scale, `opacity` its effective opacity.

## Roles

Chromium's accessibility roles and GPUI's (AccessKit's) are both mapped to
the ARIA names above by `compare/roles.ts`: for example Chromium's
`MenuItemCheckBox` and AccessKit's `Role::MenuItemCheckBox` both become
`menuitemcheckbox`, and a `heading` keeps its level.

## Passing

A case passes when:

1. **The trees match:** the same nodes in the same order, with the same role,
   name, value, level and states.
2. **The boxes match:** every node's box within 1 px on each edge, and every
   text line's within 2 px; `root` within 1 px.
3. **The texts match:** the same lines with the same text.
4. **The pixels are close:** under 0.5% of the frame's pixels differ by more
   than the anti-aliasing tolerance (a colour distance of 0.1 in YIQ, the
   measure pixelmatch uses), unless the area's own threshold in
   `accepted.json` says otherwise.
5. **The motion matches:** each sample's values within 2% of their range, and
   opacity within 0.02.

A case that fails is either fixed, or listed in `accepted.json` with its
reason and who accepted it. The report lists every case with what failed,
and a side-by-side picture: web, native and their difference.

## Running it

```bash
# The web side: every story, or those whose id matches
bun apps/native/conformance/web/capture.ts --stories 'primitives-*' --themes light,dark --scales 1

# The native side
CARGO_TARGET_DIR=/home/user/native-target cargo run --release -p althar-gallery -- \
  capture --stories 'primitives-*' --themes light,dark --scales 1 --out apps/native/conformance/out/native

# The comparison and its report
bun apps/native/conformance/compare/compare.ts
```
