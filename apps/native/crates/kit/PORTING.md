# Porting the kit

> How a component of the web kit (`packages/ui`) becomes a component of the native kit, and how it is shown to match.
> Read [the plan](../../../../docs/plans/native.md) ("The kit", C1) and [the suite's README](../../conformance/README.md)
> first. Every porting agent follows this; change it here, not in a brief.

## Where things go

| Web | Native |
|---|---|
| `packages/ui/src/lib/<x>` | `althar_kit::<x>` (`crates/kit/src/<x>`): no `lib` module, as a crate's root is `lib.rs` |
| `foundations`, `seal`, `primitives` | `althar_kit::foundations`, `::seal`, `::primitives`, beside the theme, text, fonts and motion |
| the eleven areas of parts: `files`, `thread`, `composer`, `coordinator`, `board`, `dock`, `home`, `outputs`, `browser`, `chrome`, `setup` | `crates/kit-<area>` (`althar-kit-<area>`), on `althar-kit` alone: areas never import each other (`packages/ui/layers.js`) |
| the thread's reading parts other areas import (`layers.js`' READS: `Markdown`, `Code`, `Table`, `Diff`, `Reviewer/FindingNote`, `Lightbox`, `Checked`, `Shell`'s host) | `crates/kit-reads` (`althar-kit-reads`), under `thread`, `files`, `outputs`, `setup` |
| the other exceptions in `layers.js` | moved down as each one's `why` says: the load meter's words and peek, `FileChips` to primitives; `usageFigure`, `mergeLineText` to foundations; the artifact's head takes the title bar and the way back as slots |
| `screens` | `crates/kit-screens` (`althar-kit-screens`), on every area |
| `storybook/States`, `ThreadFrame`, `lane` | the gallery's own (`crates/gallery/src/storybook`) |
| `<Component>.stories.tsx` | nothing by hand where the data says it: the gallery draws every story from `crates/gallery/data/stories/<area>.json` (below). What a port writes is `crates/gallery/src/stories/<area>/<component>.rs`: how the JSON's props make the component |
| `src/fixtures/**`, the demo world | `crates/gallery/data/fixtures/**.json`, exported by `bun run stories`: never typed out by hand |
| `<Component>.module.css` | itself, compiled: the component's `render` names its module and its classes (`althar_kit::css`, [below](#styles-the-modules-compiled)). Nothing of it is written again in Rust |
| words from `@althar/words` | `althar_words::words()`, by the same path: never a literal string the person reads |
| `packages/ui/tests/**` for a component | Rust tests beside the component, the same cases |

A component is named as on the web (`Kbd`, `MenuItem`), in a snake_case module after its folder (`primitives/kbd.rs`,
or `primitives/menu/` with one file per web file). Its API reads as its React props do: `new` takes what it can't do
without, builder methods the rest, `Styled` what a `className` from outside sets. A child the web passes as `children`
or a slot is `impl IntoElement` (or `AnyElement`). Its data props are a struct deriving `serde::Deserialize`
(`#[serde(rename_all = "camelCase")]`, `Default` where the web has defaults), so a story's JSON reads straight into
it; a handler (`onClick`) is a builder method taking a closure, never in that struct. A date is a `jiff::Timestamp`
(read from the ISO string the gallery gives a `$date`), and the kit's clock (`althar_kit::clock::now()`) is the one
the gallery fixes at the export's `now`.

## Styles: the modules, compiled

A component's look is its CSS module, the same file the web kit reads. `bun run css` (`apps/native/scripts/css.ts`)
compiles every `*.module.css` under `packages/ui/src` and `styles/base.css` into `crates/kit/src/css/compiled.txt`,
never edited by hand; `bun run css:check` fails where it isn't what the modules make, and CI runs it. Run `bun run css`
after a module changes. The generator stops at CSS it doesn't know (an at-rule, a query's feature, nesting) rather
than pass it over: teach it, and the engine, the new thing.

What a port writes in Rust is the element tree, the props, the behaviour and the words:

```rust
static STYLES: Module = Module::new("primitives/Notice/Notice.module.css");

el(&STYLES, "notice")                                   // <div className={s.notice} role="note">
    .on(div().id(self.id).role(Role::Note))             //   the GPUI element that carries the role and the handlers
    .observed()
    .refine(&self.style)                                //   what a consumer sets through `Styled`
    .child(el(&STYLES, "mark").tag("svg").styling(Icon::new(icon).size(14.)))   // <Icon className={s.mark} />
    .child(
        el(&STYLES, "words").tag("span")
            .child(el(&STYLES, "title").tag("span").element(self.title)),
    )
```

- **The tree is the web's.** Each element with its tag (`.tag("button")`; a `div` unless said), its classes
  (`el(&STYLES, "button small")`, `.class(&OTHER, "action")` for one a consumer's module gives), the attributes its
  selectors read (`.attr("aria-checked", "true")`, `.attr("data-tone", tone)`) and its inline style
  (`.style("--key", "90px")`, `.style("width", …)`), in the web's order: `:first-child`, `+`, `>`, `:has()` and
  `:empty` read the tree. `.child(El)` is an element selectors see; `.text(…)` words; `.element(…)` anything else GPUI
  draws (another component, a slot); `.inline(…)` the same in a line of text. An `El` made inside a foreign element
  (a `Button` in a `Dialog`'s footer) still stands under the elements around it: their classes, states and custom
  properties reach it, and it takes the foreign element's place among its siblings (`+`, `:first-child`, `:has()`).
- **States.** A component that follows the pointer itself says so: `.pointer(pointer)` (`Pressable`'s `Pointer`,
  forced states with it), `.disabled(…)`, `.state(State::Checked, on)`. `:hover` and `:active` on an element that
  doesn't say them (`.row:hover .action`) are followed by the engine, where the element has an `.id(…)` or is under
  one that has.
- **Behaviour** stays the component's: the host it gives (`.on(…)`) carries the role, the focus, the keys and the
  handlers; `.finish(|host| host.aria(…).observe().into_any_element())` is what wraps it once it is dressed.
- **The engine does the rest**: the cascade (specificity, order, `!important`, a consumer's class over the part's
  own), `var()` and custom properties, the tokens by theme, `@media` (reduced motion, `hover: none`, the viewport),
  `@container` (a container is measured as it is drawn; its queries hold from the next frame), `::before` and
  `::after` with `content`, `display: contents`, flex (`align-items: baseline` too) and grid (`grid-template-columns`
  with `repeat()`, `minmax()`, `fr`; placement by line, by `grid-area` and by `grid-template-areas`' names, and the
  `grid-template` shorthand), block margins collapsing (Taffy's block layout), inline content (words, `<b>`-like
  spans and inline boxes in one run of `althar_kit::text::inline`, with `text-wrap: balance` and `pretty` broken as
  Chromium's `ScoreLineBreaker` breaks them, `text-overflow: ellipsis` and `-webkit-line-clamp` cut as its
  `LineTruncator` cuts them, across spans and boxes, and spaces kept by `pre` and `pre-wrap` at a paragraph's end
  taking their room), a link among words (an inline element on a host with a role: a span of their lines, its host
  a node of its own over its box on its first line), any other inline element that carries a role (an inline box in
  its line), `translate` and `transform: translate()` by a share of the element's own size and by fractions of a
  pixel, `calc()` of a percentage and px in an inset of what is placed absolutely and in a move, a list item's
  `::marker` (a disc, a circle or a square drawn as Chromium's shapes, sized from the item's font, or its number, on
  the item's first line; neither is a line of text a capture reads, as the web's reads none), `<img>` at its natural
  size and ratio (vendor patch 0011), `transition` (colours, shadows, opacity, `transform`, `translate`, `scale`, a
  `width` or `height` between lengths) and `animation` with its `@keyframes`, on the kit's clock, stilled by reduced
  motion as base.css stills them, and the focus ring (`outline`). A background eases in Oklab to or from a colour
  `color-mix()` made (a token's too), as Chromium eases one, and in sRGB between two legacy colours. Styles are kept
  by what applied, so a frame that changes nothing resolves nothing anew.
- **What it doesn't draw**, said in `css/el.rs`'s doc: a transition of a margin or of a size to or from `auto`,
  `@starting-style`, a `transform` that rotates, `z-index`, `pointer-events`, a border of more than one colour, and
  `calc()` of a percentage and px in a size, a margin or a padding (GPUI's lengths are one or the other, and Taffy's
  calc isn't reached from GPUI: it isn't read, so what was declared before it stands, and `unread` names it); a link
  that wraps is reached by the pointer on its first line only. `Css::unread` names every declaration the reader
  couldn't read: a test of your component's classes should find it empty (`css/resolve.rs`'s tests show how). Where a
  part needs one of these, write that part in Rust beside its `El` (the knob's slide, a spinner's arc) and say so in
  its doc.
- **Held to Chromium.** `crates/kit/tests/css.rs` resolves every element of a few stories and holds what it gets to
  what Chromium computed for it (`bun run css:golden` writes `tests/css/golden.json` from the built Storybook). Add
  your component's all-states story to `CASES` in `scripts/cssGolden.ts` when it leans on something new.

`Notice`, `Button`, `Switch` and `KeyValues` are written this way; a component written before on GPUI's style API
moves over when it is next touched.

## How the gallery draws a story

`althar-gallery` reads the exported stories and fixtures (`crates/gallery/src/data`, an area's file only when one of its
stories is asked for), resolves their placeholders (a `$fixture` to its value, an `$arg` to the story's arg, a `$date`
to its ISO string, a `$set` or `$map` to an array, a `$fn` to a handler that records its calls for plays), and draws
each story as Storybook does: the story's `render` tree, or its component given its `args` over its `defaults`, inside
its `decorators` (the first innermost), in the preview's frame and layout. A story whose `globals` set the dark theme is
drawn dark in both captures, as the web's are.

The tree is drawn by a registry (`crates/gallery/src/tree`). Each area's `stories/<area>/mod.rs` has a
`register(registry: &mut Registry)`, and a port adds its lines there:

- an HTML element (`div`, `span`, `li`, `code`, `button`, `svg`, …) by the gallery itself: its inline `style` read as
  CSS (`var(--token)` through the theme, `px`, `em`, `%`, `calc()`), over Chromium's defaults for the tag, with text
  styles inherited as CSS inherits them;
- a kit component by what its area registered for its `module` and export:
  `registry.component("src/primitives/Kbd/Kbd.tsx", "Kbd", build)`, where `build` is a
  `fn(&Props, &mut Window, &mut App) -> AnyElement` that reads its props:
  - `props.de::<KbdProps>()` for the whole of them (panics naming the story and the path if they don't read),
    `props.get::<T>("key")` for one, and `str`, `text` (a string or what a child's text joins to), `bool`, `f32`;
  - `props.node("icon")` and `props.children()` for what the web passes as a slot or `children`, drawn as the tree
    draws them, and `props.list("items")` / `props.at("item")` for nested props;
  - `props.handler("onClick")`, a `Handler` whose `listener()` or `call(args)` records the call in the story's log;
  - `props.id()` for an element id stable across frames, `props.frame()` for the frame's width, and
    `props.appearance()` / `props.theme()`;
- a CSS module's class a story uses (`src/foundations/Icon/Icon.stories.module.css#grid`) by
  `registry.class(class, "display: grid; gap: 8px")`, its declarations as the module has them, or `registry.class_with(class, style)`
  for what CSS text can't say;
- a story's own component (`local`) by `registry.local(file, name, build)`, or, until one is written, from its first
  render, which the export follows four components deep; a meta's `component` that is the stories file's own (a
  harness, `component: Kestrel`) is one too, and the export doesn't follow it;
- a story that can't be drawn from its data (a harness with state its play drives) by `registry.story(id, build)`.

A story is ported when everything in its tree has a builder; `althar-gallery list --missing` says what each story still
lacks, with counts by area and by what is missing (`list --ported` lists those that lack nothing), and `capture` draws
only stories that lack nothing (and says why it skipped one).

The kit's clock (`althar_kit::clock::now()`) reads the export's `now` (2026-12-10T12:00:00Z, in UTC) while the gallery
captures, and the real time in the app.

`States` cells force hover, focus and pressed as storybook-addon-pseudo-states does on the web (`parameters.pseudo`,
`data-force`). The gallery installs a forcer while it builds the cell, and an interactive part asks it as it is made:
`althar_kit::forced::take(Kind::new("button").role("switch").attr("aria-label", label))` gives the `Forced` states
(`hover`, `focus`, `focus_visible`, `focus_within`, `pressed`) whose selectors' last compound matches that tag, role and
attributes, and whose place among the cell's parts (`:nth-of-type`, `:last-of-type`) matches. The part shows a forced
state with the same style as the real one (`.when(forced.hover, |e| e.bg(x)).hover(|s| s.bg(x))`), so its forced look
is the same code as its hovered one; the module's doc says more.

## The loop, for each component

1. **Read** its `.tsx`, `.module.css`, stories and tests, and every component it renders. Note every state (hover,
   focus-visible, pressed, disabled, open, selected, busy), every motion (transitions, keyframes, Web Animations,
   frame loops) and its reduced-motion form, every `data-*` a test or a parent reads, and its accessible role, name,
   description and states.
2. **Write** it: its element tree on its compiled module ([above](#styles-the-modules-compiled)), so its lengths,
   colours, radii, shadows, durations and easings are the module's own. What Rust still sets by hand (a part the
   engine doesn't draw) comes from `althar_tokens`, a colour through the theme, never a literal.
   Text goes through the kit's text (`text.rs`: the type scale, the root's tracking, Chromium's line box). Motion goes
   through the kit's motion (`motion.rs`: pop and press scale; enter and exit; springs sampled as their `linear()`
   tokens), with its reduced-motion form. Accessibility through gpui-base's roles and states, so the AccessKit tree
   has what the web's has. Behaviour (keys, focus moving, typeahead, dismissing, a popover's placement) as the web's,
   which is mostly Radix's: read Radix's source for what it does, not only the kit's.
3. **Register** it in the gallery (`stories/<area>/<component>.rs`), with every CSS-module class and local component
   its stories use.
4. **Capture and compare**, light and dark, scale 1 (and 2 for a part whose edges matter):

   ```bash
   cd apps/native
   CARGO_TARGET_DIR=/home/user/native-target cargo build --release -p althar-gallery --no-default-features --features <area>
   /home/user/native-target/release/althar-gallery capture --stories '<area>-<component>--*' --themes light,dark --scales 1
   bun run compare --cases '<area>-<component>--*'
   ```

   (`primitives` and `foundations` are in `althar-kit` and need no feature.) The web side is captured in
   `conformance/out/web` at scale 1; for scale 2, or a story that changed, run
   `bun run capture --static /tmp/sb-static --stories '<glob>' --themes light,dark --scales 2 --pages 1`.
5. **Fix until every case passes.** Read `conformance/out/report.md` and the side-by-sides in `conformance/out/compare`.
   A difference two engines can't close (a path's anti-aliasing, an emoji's raster) may be accepted in
   `conformance/accepted.json`, with the component, the rule or a threshold and area, and the reason. A difference the
   port could close is never accepted.
6. **Port its tests** as Rust tests beside it, and its plays as `crates/gallery/data/plays` has them, once the native
   play runner runs them; until then, a play's assertions as a Rust test in GPUI's test context.
7. **Mark it** in `conformance/ledger.json`: the component, its stories, how many pass, what's accepted, what's owed.

## When GPUI can't

Say so in the component's doc and in the ledger, with what the web does; never approximate silently. What GPUI lacks
and how each is met is the plan's table; a gap not in it is a patch to `apps/native/vendor` (its README says how), small,
said in your report, with a story that shows it.

## Rules

- Build with `CARGO_TARGET_DIR=/home/user/native-target`, your area's feature alone; never `cargo clean`. Builds share
  one target and wait on each other: build when you need to, not in a loop.
- Other agents work in this tree at the same time. Edit only your crate and your folder of the gallery's stories; a
  change to `althar-kit` or the gallery's own code is small, made where nobody else is, and said in your report.
- A crate several porters share (`althar-kit`) always builds. A module you're still writing goes behind your own
  switch in its `Cargo.toml` (`#[cfg(feature = "wip-overlays")] mod select;`, built with
  `--features althar-kit/wip-overlays`), and the switch comes off once it compiles and passes clippy.
- `cargo fmt` and `cargo clippy --release -p <your crates> --all-targets -- -D warnings` before you hand back.
- Never commit: the lead commits once it has checked your work.
