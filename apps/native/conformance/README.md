# Conformance

How the native app is held to the Electron app: the same thing rendered by
both, captured in one format, and compared ([the plan](../../../docs/plans/native.md#verification-the-conformance-suite)).
The Electron app and the React kit are the oracle.

```
conformance/
  web/        captures the React kit's stories in Chromium (Bun + Playwright)
  compare/    compares a web capture with a native one, and writes the report
  windows/    the two running apps, whole windows, on the same seeded home
  steps/      the two running apps at every step of the end-to-end specs, what shows and what is read aloud
  wander/     the native app used at random, and whether anything went wrong
  budget/     C4's memory budget: each app's window side on the same seeded scenarios
  held.json   stories that never settle, and when each is read
  accepted.json   differences accepted, each with its reason; it may only shrink
  elsewhere.json  stories the gallery doesn't draw, each with the window of the app compared in its place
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
  "focus": [ /* optional: Focus, one per Tab press from the start */ ],
  "play": { "steps": 7, "done": 3, "failed": { "step": 3, "why": "…" }, "unread": 0, "calls": 1, "synthetic": 0 }
}
```

`play`, where the story's play ran (on the web with `--plays`, or where
Storybook's own threw; one with no script stops at step -1): its steps and
how many ran to their end (native), the step it stopped at and why, `called`
steps it couldn't read (`unread`) and read (`calls`), and presses a person
couldn't have made (`synthetic`); natively also `unported` where the script
isn't the whole play and `diverged` (rule 7). Both sides then do what the
preview's `afterEach` does after every story, with a play or not, when
Storybook does it: 100 ms after the play's last step (after the story's first
frame where it has none), then once no finite animation still runs
(Storybook's `waitForAnimations`, before `afterEach`), focus is put down. What
a play leaves open that closes without focus (a composer's picks) so shows for
those 100 ms on both sides. A dialog
whose focus was put down doesn't take it back (a web dialog's focus scope
would, as code took its colours or a diagram was drawn, or not, by which came
first): the story rests unfocused, as natively. States forced on a story (`parameters.pseudo`, a
`States` cell) land at the same moment, since storybook-addon-pseudo-states
rewrites the stylesheets when Storybook says the story is rendered: at the
frame after 100 ms, or after the animations running then (an open popover's
entrance) have finished, and what they force eases in from there. Storybook
puts focus down the moment the last animation it waited for finishes, before
that animation's own end is heard, so focus an exit gives back as it ends (a
menu's, to its trigger) is given after and stays: the story rests with the
trigger focused. (On the web's still capture, which runs in real time, a
machine slow enough to end the exit before Storybook looks leaves it not
focused: a case that differs there differs by that.)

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
clipped away entirely, by an ancestor or by the frame) is left out; a line
partly past what clips it is whole.

A line is the inline text of one block on one line: a paragraph's bold word
and link are on its line, while a chip, a field, a flex item or anything
inline-block is a block of its own. Its text is as painted: after
`text-transform`, cut with "…" where `text-overflow` or a line clamp cuts it,
with a field's value or placeholder and generated content (`::before`,
`::after`) among it. A field's value that wraps is a line for each of its
lines, as any text is, and one painted in a transparent colour (a composer's,
over its own painted copy) is left out, as transparent text is. Its box runs
from its first printed character to its last (to its "…" where cut) and isn't
clipped; its `color` is its first run's, and in SVG the `fill` it is painted
with.

### `shot.png`

The story's frame: the whole viewport, at `scale` device pixels per CSS
pixel, opaque, in sRGB, with the story's background (Storybook's `page`
background, which is the kit's `--n-2`).

### `motion.json` (only for stories with motion)

What the story does over time: what moves from its first frame, through its
play, to where it settles.

```jsonc
{
  "trigger": "play",           // "mount": from the story's first frame; "play": the same, with its play run from there
  "frame": 16.667,             // ms between frames: the page is drawn every 1/60 s while something moves, and at each sample
  "settled": true,             // nothing moved at the last sample; false where the window ended at its cap
  "items": [                   // what moves, once each: a node by its index into `nodes`, or a part
    { "index": 3, "role": "menu", "name": "Effort" },
    { "part": "indicator", "what": "span" },
    { "part": "card", "what": "tooltip \"61% of the context used\"", "gone": true }  // gone once everything settles
  ],
  "interactions": [            // the play's steps and when they came: hover, press, release, key (with `key`)
    { "t": 0, "kind": "key", "key": "Enter", "target": "button \"Effort: High\"" }
  ],
  "samples": [
    { "t": 0, "nodes": [
      { "index": 3, "opacity": 0, "dx": -4.4, "dy": -1.26, "scale": 0.96,
        "box": { "x": 0, "y": 40, "width": 211.2, "height": 160.3 } },
      { "part": "indicator", "opacity": 1, "dx": 149, "dy": 0, "scale": 1.0323,
        "box": { "x": 151, "y": 2, "width": 64, "height": 26 }, "color": "#141417" }
    ] },
    { "t": 16, "nodes": [ /* … */ ] }
  ]
}
```

**When.** `t` is milliseconds after the trigger, the first frame after the
story is first drawn (into Storybook's root, on the web). A story with a play
runs it from there on the same clock, so the motion its steps start (a menu
opened by Enter, a card moved by a press) is in the samples, at the times
`interactions` gives them; the native side takes the same steps at the same
times. Samples are taken at 0, 16, 33, 50, 75, 100, 150, 200, 300, 400, 500,
700 and 1000 ms, then every 500 ms until nothing moves, to 5000 ms at most.
Nothing moves when the play has finished, no finite animation runs, no frame
is asked for and nothing in the page changed since the last sample (what
Storybook puts there, its addons' marks and its background's fade once a play is
done, isn't the story's); an infinite animation (a
spinner) doesn't keep the window open. So a sample is always taken after the
play has finished. A play that stops at a step is played up to that step, on
both sides. Between samples
the page is drawn every 1/60 s from the trigger, while anything moves or asks
for a frame, and an animation starts, at its beginning, on the first frame
after it was made.

**The clock.** Both sides run the story on a clock the capture steps, so a
capture doesn't depend on how fast the machine is: the same story gives the
same file, byte for byte. On the web it is the capture's own, in the page
(`web/motionInPage.ts`): the document's timeline is frozen through DevTools
(`Animation.setPlaybackRate` 0) and every CSS transition, CSS animation and
Web Animation is moved by the clock, frame by frame, while `setTimeout`,
`setInterval`, `requestAnimationFrame`, `requestIdleCallback`,
`performance.now()` and `Date` are the clock's. It stands at 0 until the story
is drawn, then moves on only when the page has nothing left to do at the time
it is: every timer due has run, the page is idle, and its fetches,
stylesheets, fonts, pictures and workers' answers have come. What the story's
still capture loaded once it was drawn (a view the app loads when it is first
opened) is there before it is drawn on the clock, and the 300 ms React would hold
its fallback is none. A smooth scroll, which the browser
runs on its own clock, is made instant. (Chromium's virtual time,
`Emulation.setVirtualTimePolicy`, moves timers and `performance.now()` but
neither frames nor animations without begin-frame control, which Playwright's
pages don't have.) The native side advances its executor's clock to each frame
and sample.

**Held.** A story that never settles (a light that sways, lines drawn over and
over) has no still of its own: `held.json` says when it is read, in ms after
its first frame, at one of the samples' times. Both sides then take its still
on this clock, stopped there for good, its loops wherever they have got to,
and its motion's window ends there too, against where each thing stands then.
A play it has is done by then, or the capture fails.

The pointer is on nothing until a play puts it somewhere, as natively: the web's
capture takes the mouse off each page it opens, since Chromium has one at a new
page's corner and hovers what comes to lie there.

**What moves.** A thing moves when its own opacity or transforms (`transform`,
`translate`, `scale`, `rotate`) change, or its size, offsets (`margin-left`,
`margin-top`, `left`, `top`) or colours change as an animation, a transition
or a script moved them: a label that grows because its words changed hasn't
moved. What only moves with something around it (a menu's items as the menu
grows) isn't listed, nor what the layout only puts elsewhere (a composer under
a panel that opens above it): its own style never changed. A thing is named by `index` where it is the element of a
node in `nodes`, and by `part` otherwise: its `data-part`, its test id, or its
CSS module class as the kit wrote it (`indicator`, `Segmented.module.css`'s
`.indicator`); with none of those, its role or tag under the nearest named
ancestor's (`card div`). A second of the same name is `indicator#2`, and a
pseudo-element is its host's part with `::before` or `::after`. Each item's
`role` and `name`, or `what` (its role or tag and its label or words), are for
the reader; `gone` marks what isn't there once everything has settled (a menu
that closed).

**The values**, for each thing at each sample where it is drawn:

- `opacity`: its effective opacity, its own times its ancestors'.
- `box`: its painted box, after every transform on it and above it, relative
  to `root` (a pseudo-element has none).
- `dx`, `dy`: its box's centre from its centre where it settles; `scale`: its
  box's width over its width where it settles (its height's where it has no
  width). Where it settles is its box once everything has, as `case.json` has
  it (finite animations finished, infinite ones at their start); for something
  gone by then, its last box with its own transform undone. A pseudo-element,
  and anything that turns, take `scale` (and a pseudo-element `dx` and `dy`)
  from its own transform instead, since a turned box's bounds grow.
- `rotate`: its own turn, in degrees, where it turns.
- `color`, `background`: its colours, `#rrggbb` (`aa` when not opaque), where
  they change.

Natively (`crates/gallery/src/motion.rs`) the story is drawn a second time
on the stepped clock, its play run by the driver with its ticks split at each
sample, and each sample reads what the kit records of the frame
(`althar_kit::observe`): each node's box as drawn and the opacity it was
painted at, and the same of each part that moves without a role, which the
kit names as the web does with `.part("indicator")` (`ObservePart`). A node
is listed where it moves by itself, not only as its parent's move and scale
carry it or as something that grew before it pushed it along (the rows under a
fold that opens), and where it settles is where it was last drawn. A node whose
box changed in one frame alone, or jumped with no box between, was laid out anew,
not moved (the list a play's press makes narrower), as the web lists a size only
where something eased it. So is any thing the layout only puts elsewhere at once,
its size kept (a composer under a panel that opens above it), one laid out
otherwise for a frame inside what carries it (a popup's rows in its first frame,
before it is placed), and one whose colours change at once (a box ticked): a
transition takes a colour through the colours between, frame after frame. An element the kit's CSS engine draws is sampled as the
element it is, whatever its name becomes as its classes change (a step's bar,
`now i` then `done i`), its pseudo-element with it; and a loop that moves says its
own move from where its round starts (`Looped::shift`), where the web has it
settle. It doesn't write
`color`, `background` or `rotate` yet, and a node gone by the end, which the
web names by its part, is left out unless the kit names it.

Opacity is rounded to 0.001, scale to 0.0001, the rest to 0.01. The web side
also writes `infinite`, how many infinite animations it left at their start
once the window ended; `impatient`, what the page waited on in real time that
the clock went on without after five seconds (a capture that may not repeat);
and `treeDiffers` where the tree on the clock wasn't the case's, so an index
may name another node. Where the motion capture itself fails, the web side
writes `motion-error.txt` beside the case instead.

**Reduced motion.** The `reduced` variant is captured the same way, and shows
what reduced motion leaves: usually fades alone, or nothing, and a story where
nothing moves has no `motion.json`.

**Not captured yet.** What a canvas draws as it animates (the light, the
halftone mark), a `clip-path` or a `filter` as it animates, and what layout
alone carries along (the rows a growing box pushes down; the box's own size is
captured). Triggers beyond the story's first frame and its play (a hover or a
press of the suite's own, an exit, a change of props, a drag) come with the
stories that need them.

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
   A line native paints in pieces (each word a box of its own, as it fades in)
   is the line they make, where they stand side by side in its box, in one
   colour, and say its words.
4. **The pixels are close**, inside `root` only, with every text line's box
   masked out (text is held by rules 2 and 3, since two engines anti-alias
   glyphs differently): under 0.5% of those pixels differ by more than a
   colour distance of 0.1 in YIQ (pixelmatch's measure), anti-aliased edges
   excepted.
   And no small spot differs strongly, words included, which a share of the
   whole hides: a focus ring that isn't drawn, an icon in another ink, a light
   drawn twice. The frame is read in squares of 10 px, overlapping by half; each
   one's mean colour is looked for in the other frame, there and up to 2 px
   round it, and where it is over 8 of 255 away on a channel wherever it is
   looked for, on either side, that is a spot. That tells the two apart that a
   difference of pixels can't: words set a pixel off, or cut by another
   rasteriser, have as much ink as they had and are found beside where they
   were; a thing missing, added or in another colour is found nowhere
   (`apps/desktop/tests/scripts/nativePixels.test.ts`). A spot in an area
   `accepted.json` names is left to that area's threshold.
5. **Focus walks the same way**, where both sides recorded it.
6. **The motion matches:** the same samples, and at each the same things
   drawn; opacity within 0.02, and each other value (`dx`, `dy`, `scale`, the
   box's width and height, `rotate`) within 1% of its range over the web's
   samples of that thing, or 0.02 px, 0.001 and 0.1° where that is less (the
   size a thing settles at may be 0.25 px off, as two text engines add up a
   line's widths a little apart, and its way there is compared from it); the
   same colours; and where the web passes the value a thing settles at (a
   spring's half-percent overshoot), native passes it too, on the same side.
   Where a thing is wholly transparent on both sides, its place then (`dx`,
   `dy`) isn't compared, as nobody sees it; nor, but at rest, a part one side
   alone draws so. Parts of one name are paired by where they come to rest,
   not by their numbers, and as many must rest on each side.
7. **The play ran through**, where the story has one: `case.json`'s `play`
   says how it went (its steps, how many ran, the step it stopped at and why).
   A play Storybook's user-event can't play in Chromium (it threw) is played
   there by its script, as a person would, and where that stops too the case is
   what stood there. Native fails this rule where its play stops at another step
   than the web's, as does a tape the pixels' window took another way than the
   tree's (`diverged`).

A case that fails is fixed, or listed in `accepted.json` with its reason,
who accepted it and the component it belongs to. An entry says what differs
(`saying`) or where (`area`), so that a fault of ours in the same story still
fails; one that can say neither gives why as `whole`, and `compare` refuses one
without. A component's entries are
frozen when it is marked done, and from then on may only shrink. The report
lists every case with what failed, and a side-by-side picture: web, native and
their difference.

No story goes uncounted. The comparison says how many of the web's it skipped,
which the gallery doesn't draw, and fails on one `elsewhere.json` doesn't name:
its window (`bun run windows`), which holds what the story shows in the app
itself, and why it is no story here.

```jsonc
[
  {
    "case": "primitives-button--busy/*@*",  // a case's key, or a glob over keys
    "component": "Button",
    "rules": ["pixels"],      // the rules whose failure it accepts, of which
    "saying": ["a spot at *"],  // only the differences that say one of these, globs; or, in their place,
    "threshold": 0.02,        // the share of the judged pixels that may differ, and with
    "area": { "x": 0, "y": 0, "width": 24, "height": 24 },  // an area (frame CSS px), only there
    "reason": "The spinner's arc is drawn by each engine's own path rasteriser",
    "by": "…"
  }
]
```

## Running it

```bash
# The web side: every story, or those whose id matches (--variants none,w360,reduced adds variants). A story
# that moves is opened a second time on the motion clock for its motion.json (--no-motion leaves that out).
bun apps/native/conformance/web/capture.ts --stories 'primitives-*' --themes light,dark --scales 1

# The native side (--variants none,reduced adds reduced motion, the only variant it draws yet). Its data
# (crates/gallery/data: `bun run stories`, `bun run plays`) is generated first. A target dir serves one checkout:
# Cargo takes another worktree's artifacts there for this one's, so a second checkout builds into its own.
CARGO_TARGET_DIR=/home/user/native-target cargo run --release -p althar-gallery -- \
  capture --stories 'primitives-*' --themes light,dark --scales 1 --out apps/native/conformance/out/native

# The comparison and its report: per component how many cases pass, and a line for each failing case with its
# first failing rule and why (--full: every difference; --cases takes globs, comma-separated)
bun apps/native/conformance/compare/compare.ts

# The ledger, from the gallery's stories and the last comparison
bun run ledger   # in apps/native
```

## The ledger

How far the port is is generated, never kept by hand: `bun run ledger` (in
`apps/native`) writes `ledger.json` here from the gallery's stories
(`althar-gallery list --json`: each story's area, file, whether it has a play
and what it lacks to be ported) and the last comparison (`out/compare.json`,
which `compare.ts` writes beside `report.md`). For each component (a story's
id before `--`, Storybook's title) it gives its stories file; its `stories`:
how many, how many ported, how many with a play; its `cases`: how many were
compared and how many pass, are accepted, fail or are errors, and how many
only the web has; its `checks`: for each rule, how many cases pass, fail or
have the failure accepted; and what it `owed`: each story not ported with
what it lacks, each failing case with the rules it fails, and each error. A
component is done in `totals` when every story is ported and every case of it
passes or is accepted. Run the comparison over everything first: the ledger
counts only the cases the last comparison compared. Make the gallery's data
before it (`bun run stories`, `bun run plays`): it isn't kept in git, and what an
older checkout left draws older stories, or lacks the new ones.

## Parity
What Electron's app is made of, each with where the native app has it, read
from the code of both and never from a plan: `ledger/parity.ts` lists the
channels between Electron's window and its main process (`ledger/channels.ts`
says each one's counterpart and what reaches it), every class and `@keyframes`
of the style modules both apps draw from (one no Rust names is a part or a
state native may never draw; `ledger/drawn.ts` says how those few are), the
screens, the settings and the keys each part answers. `parity.test.ts` fails
where one has no place in native, so what Electron gains, native owes.

What a test or a picture reaches is measured. With `ALTHAR_REACHED` naming a
file, a build with the driver, or the gallery, writes there each class it
draws. `bun conformance/ledger/parity.ts --specs <a file for each spec>
--stories <the gallery's>` writes `parity.json`: the specs that draw each
module, and the classes nothing has drawn. `--more <the gallery's>`, with no
specs, takes out of those what new stories draw. The kit's of those are sorted by why in
`ledger/unseen.ts`: carried by a part of native's own, in a state nothing shows, or dead.

## Whole windows

The stories hold the parts; `windows/` holds the apps put together. It seeds one home with the specs' fake agents and
fake GitHub (`windows/seed.ts`: a project, a task reviewed and fixed, one with an artifact, one whose change is several
files, an automation) and another with what waits on the person (a question, a failed step, a project with nothing in it), opens Electron's app on it and then the native one, and brings each by the same steps, through the specs' driver
(`apps/desktop/e2e/driver`), to every screen of `windows/screens.ts`: Home, a project's conversation, board and
artifacts, a task's thread, graph, outputs and an open file, the finder, the menus and dialogs, each page of a project's
settings and of Althar's, what waits on the person, and the welcome. Each is read at 1280×840 and 880×600, in light and dark, as a story is
([A case](#a-case), its root the whole window), and `compare.ts` holds the two by the rules under [Passing](#passing).

```bash
cd apps/native
bun run --cwd ../desktop build                                         # Electron's app
# The native one, or ALTHAR_NATIVE_APP, and what draws its pages, beside it.
cargo build --release -p althar-native -p althar-web-helper --features althar-native/test-hooks
bun run windows                                                        # both apps, every screen, then the comparison
bun run windows --app native --screens 'task--*' --sizes 1280x840 --themes light
bun run windows --screens 'waiting--*' --scales 1,2                      # at a denser screen's 2x too
bun run windows --list                                                 # the screens, by name
```

On Windows a scale but 1 is the display's own, put at it for the run and back after: the app has its scale from nothing else there.

Results go to `out/windows`: `report.md`, `compare/<screen>/<case>/side.png` with both and their difference, and
`failed/` with what a screen that couldn't be reached showed. What can't be closed is in `windows/accepted.json`, as
[accepted.json](#passing) has a story's.

`--words long|asian|right|marks` has the same homes say what people really write (`windows/words.ts`): 200 letters with no
space; Chinese, Japanese, Korean and Thai; Arabic and Hebrew with English inside; emoji with joiners, combining marks, a tab
and a line break in a title, quotes. Every title, message and summary, a branch and a file are hard then. Each set is seeded
and read apart, in `out/windows/<words>`, some ten minutes a set:

```bash
bun run windows --words right --screens 'home--*,project--both'
```

What would differ by itself is taken away: the seeded home is put back before each app opens it, all it says of when is
moved three days back, the computer is always as busy (`ALTHAR_FAKE_LOAD`), motion is reduced, the pointer is on the
bar, and a screen is read once two reads of it say the same.

The native app draws an artifact on the engine its built-in browser runs on, which it fetches: the first run waits for it
and keeps it in `out/windows/web`, or `ALTHAR_NATIVE_WEB` names a folder that has one.


## Every step of the specs

`windows/` looks at screens; `steps/` looks at whatever the end-to-end specs pass through. It runs them in each app and,
before each press, key and picture a spec makes, keeps the window's picture and what a screen reader is given of it, line
by line (`apps/desktop/e2e/driver/steps.ts`). Then it pairs the two apps' steps and puts them in order:

```sh
bun run steps --parts 2                              # both apps, every spec, then the comparison: some two hours
bun run steps --specs 'home*,goals' --app native     # one app's again, held to what the other left
bun run steps --look dark,880x600                    # every window in dark, at a size; kept apart from the rest
bun run steps --no-run --top 100                     # the comparison alone
```

`out/steps/<look>/report.txt` lists the steps by how far their pictures are apart, first those where both apps read the
same aloud, which are of one moment and should look the same, with the first of them in `top/`, Electron's left; then what one app reads aloud and the other doesn't, only in steps whose pictures are
alike, since in the others one app was a moment ahead; then what both read in another order. It judges nothing: a project's
colour, a meter and a clock differ by chance, and the two are never at the same instant. It says where to look first.

## Used at random

The specs press what someone thought of. `wander/` presses whatever the window shows, by a seeded chance: controls, menus,
fields (long words, right to left, emoji, several lines), every key and shortcut, the wheel, a drag, another size, dark and
light. After each step it asks whether the app is there and answered within two seconds, whether its log says a panic, an
error or a part drawn stale (`ALTHAR_STALE`), and whether the window has one focus, no layer with nothing in it and no words
past its edge; now and then it puts everything away, and with `--quiet`, where no agent works, holds the window at rest to
asking for no frame. It says what it holds in memory each time it comes back to Home. Every line of the log that says something went wrong is
kept whole in `heard.log`, and `--no-stale` walks without looking for what is drawn stale.

```sh
bun run wander --seed 7 --steps 1000              # one walk; each fault with its steps, cut down to the shortest that shows it
bun run wander --quiet --seed 7 --minutes 20      # walk after walk, with no agent at work
bun run wander --seed 7 --less-motion --dark --size 880x600 --zoom 2   # the window started so (--zoom=-2 zooms out)
bun run wander --take out/wander/7-1.json --app electron   # the same steps in Electron, a picture of each: is it the kit's?
```

What reaches outside the window, or ends it, is kept out by name (`steps.ts`). An hour of it on all three systems is run by
hand: `native.yml` with `specs=smoke` and `wander=[1]`, a list of the seeds to start from.

## The memory budget

C4 ([the plan](../../../docs/plans/native.md#c4-budgets)) measures each app's
window side, its processes less the runtime, on the same scenarios: a profile
seeded through the desktop's end-to-end fixtures, the app brought to a screen,
and its memory sampled once the screen has settled and again after the
scenario's interaction (on Linux each page the window side maps counted once,
beside PSS; `phys_footprint` on macOS and the private working set on Windows are
named in `budget/memory.ts`, to be filled in). [budget/README.md](budget/README.md)
says what is the same on both apps and why the budget counts as it does;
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
`out/budget/seeds/`. The native app is driven through its `test-hooks` build;
one without it can't take a scenario's steps: `--undriven` measures its window
as it opens, and `--compare` won't hold such a result to the budget.
