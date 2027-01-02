# Vendored crates

GPUI, and the crates our patches to it reach, as crates.io published them, with our patches applied. The workspace
takes them in place of the published crates through `[patch.crates-io]` (`../Cargo.toml`); they aren't members of it,
so `cargo fmt --all` and the workspace's clippy and tests don't descend into them, and Vite+'s format and lint skip
this folder (the root `vite.config.ts`). Which patches could be offered upstream, by number, is in [the
architecture](../ARCHITECTURE.md#the-vendored-patches); when one lands, the pin moves and the patch goes ([the
plan](../../../docs/plans/native.md), "What GPUI lacks"; [the gates](../../../docs/research/native-gates.md)).

| Crate | Version | Upstream | Licence |
|---|---|---|---|
| `gpui` | 0.3.0 | [zed-industries/zed](https://github.com/zed-industries/zed) `531fd5df2f7fb9c6f8406f885c5254dfa5755ba9`, `crates/gpui` | Apache-2.0 |
| `gpui_renderer_wgpu` | 0.3.0 | the same commit, `crates/gpui_renderer_wgpu` | Apache-2.0 |
| `cosmic-text` | 0.19.0 | [pop-os/cosmic-text](https://github.com/pop-os/cosmic-text) `c24886c2471e5606587c46090cd25dbbf209186b` | MIT OR Apache-2.0 |
| `gpui-base` | 1.0.0 | [longbridge/gpui-component](https://github.com/longbridge/gpui-component) `9c586e3a6ee147841a75aed97a33dcc8f47a870f`, `crates/base` | Apache-2.0 |
| `gpui-component` | 1.0.0 | the same commit, `crates/component` | Apache-2.0 |
| `gpui_platform_apple` | 0.3.0 | `gpui`'s commit, `crates/gpui_platform_apple` | Apache-2.0 |
| `gpui_platform_macos` | 0.3.0 | the same, `crates/gpui_platform_macos` | Apache-2.0 |
| `gpui_platform_linux` | 0.3.0 | the same, `crates/gpui_platform_linux` | Apache-2.0 |
| `gpui_platform_windows` | 0.3.0 | the same, `crates/gpui_platform_windows` | Apache-2.0 |
| `gpui_renderer_d3d11` | 0.3.0 | the same, `crates/gpui_renderer_d3d11` | Apache-2.0 |
| `taffy` | 0.16.1 | [DioxusLabs/taffy](https://github.com/DioxusLabs/taffy) | MIT |
| `markdown` | 1.0.0 | [wooorm/markdown-rs](https://github.com/wooorm/markdown-rs) `1506572f9b406431402928f3a8b3df0b4ae2d8f5` | MIT |
| `accesskit_atspi_common` | 0.19.1 | [AccessKit/accesskit](https://github.com/AccessKit/accesskit), `platforms/atspi-common` | MIT OR Apache-2.0 |
| `accesskit_macos` | 0.26.3 | the same, `platforms/macos` | MIT OR Apache-2.0 |

The commit is the one each `.crate` names in its `.cargo_vcs_info.json`. Each crate keeps its licence files.

## The patches

In `patches/`, in the order they apply, each a commit made with `git format-patch`. The first two are the
[wave-0 spike's](../../../docs/research/native-gates.md#text-metrics-letter-spacing-and-variable-weights), formatted
with rustfmt; the scale patch also tests a glyph against the clip where it's drawn.

1. **Text as Chromium sets it** (`gpui`, `gpui_renderer_wgpu`, `cosmic-text`). GPUI on Linux set no letter-spacing,
   drew every weight of a variable font at its default, centred the baseline with unrounded metrics, and lost kerning
   across spaces: up to 187 px off Chromium on the kit's type sheet. `Font` and `TextStyle` gain CSS's
   `letter-spacing` (an em resolved where it is set and inherited as px), which the Linux text system adds to each
   cluster; each weight is shaped and drawn at its exact `wght`; a line's height is kept in 64ths of a pixel and its
   baseline is Chromium's (`gpui::baseline_in_line`); a line cut with "…" keeps as many graphemes as Chromium does;
   and cosmic-text can shape a span whole (`FontSystem::shape_whole_spans`). After it the sheet's widths are within
   0.15 px and its baselines exact.
2. **A uniform scale about a point at paint time** (`gpui`). `scaled(child, scale).origin(…)` lays the child out
   unscaled and paints it scaled about its origin, as CSS's `transform: scale()`: quads, borders, shadows, images and
   masks through the scale, glyphs rasterised at the scaled size. A hitbox keeps the scale it was painted at, and the
   pointer is unmapped through it. For overlays popping from `--scale-pop` and presses to `--scale-press`
   (`althar_kit::motion`).
3. **gpui-base and gpui-component on the patched GPUI**. `Font` and `Hitbox` gain public fields, which their struct
   literals now give: eight in gpui-base's tests, with none, and the font of gpui-component's gutter, with the
   body's letter-spacing, so its numbers are spaced as the text beside them. The baseline gpui-base's inline flow
   and gpui-component's gutter and shimmer work out is the one GPUI now paints at, so each sits on its line's text.
4. **The ellipsis where Chromium sets it** (`gpui`). Shaped with the text before it, "…" was kerned against the last
   letter kept ("v…" by 0.054em) and sat up to 2.8 px from where Chromium puts it, on 78 of the sheet's lines. The
   line now keeps its glyphs where the whole line placed them and sets the "…", shaped alone, where the first
   character cut away was (`LineLayout::cut_with_affix`), as Chromium does.
5. **Lines wrap as CSS wraps them** (`gpui`). Spaces at the end of a line hang past its edge, so a word that fits
   exactly stays on its line; and `TextStyle` gains `overflow-wrap`. GPUI's own wrapping, which breaks a word too
   wide for its line between letters, is `anywhere`, and stays the default; the kit's root sets `normal`, a
   browser's default, under which such a word overflows a line of its own.
6. **Boxes kept in 64ths of a pixel, and snapped as Chromium paints them** (`gpui`). GPUI rounded every box to the
   device's pixels as it laid it out, so a 10.5 px line left the box after it at 33 rather than 32.5, an 11 px icon
   centred in a 24 px button sat at 6 rather than 6.5, and a story drifted from Chromium by a pixel every few rows.
   Layout now keeps Chromium's `LayoutUnit`s, 64ths of a device pixel: an authored length truncated to one, a
   measured text rounded up to one (`ShapeResult::SnappedWidth`), a centring truncated (a flex share too, until patch 204), a border
   whole device pixels rounded down (`ClampLineWidth`), and a line's height as `ComputedLineHeightAsFixed` gives it,
   with CSS's `normal` (`gpui::line_height_normal()`) from the font's own ascent, descent and line gap, each rounded
   (11 px of JetBrains Mono is 14 px). A text has a min-content width, its widest run between break opportunities,
   so a flex item of text shrinks to it and wraps after a hyphen. Boxes, borders and clips are snapped only as
   they're painted, as `ToPixelSnappedRect` snaps them (edges rounded a half up, a pixel kept by a box over 4/64
   across); a shadow is that box moved and spread; a line's glyphs are drawn from its top rounded to a pixel
   (`TextFragmentPainter`), at the nearest quarter pixel across, as Skia places them. Hitboxes, clips and scrolling
   keep the unsnapped boxes.
7. **Lines painted, for tests that read what was drawn** (`gpui`, `test-support` only). A window can keep each line
   of text it paints (`Window::keep_painted_text`, `take_painted_text`): its text, its line box from its first
   printed glyph (a space before it, after another element on its line, isn't its, as a browser measures a range of
   words), baseline, ascent and descent, colour, clip, opacity and paint scale. The gallery's capture reads every line
   a frame drew this way, whichever element drew it. And an element's paint can be read for the opacity it was
   painted at, its own times its ancestors' (`Window::painted_opacity`), as the gallery samples how a part fades.
8. **CSS grid: track lists, line placement and justification** (`gpui`). A grid's tracks as CSS writes them, passed
   to Taffy: `grid_template_columns` and `grid_template_rows` take a list of tracks (`GridTrack`), each one track or
   a `repeat()` by a count, `auto-fill` or `auto-fit` (`GridRepetition`), each track a `minmax()` of a length, a
   share, `fr`, `auto`, `min-content`, `max-content` or `fit-content` (`TrackSize`); `grid_auto_columns`,
   `grid_auto_rows` and `grid_auto_flow` size and fill the tracks the items make; `justify_items` and `justify_self`
   place an item across its cell. GPUI's `grid_cols` and `grid_rows`, a count of equal tracks, stay. The kit's CSS
   engine lays out `display: grid` with it (`althar_kit::css`). Its test (`taffy.rs`) lays out fixed, `fr` and
   `max-content` tracks, `repeat(auto-fill, minmax())`, spans by line, and items justified in their cells.
9. **First baselines for Taffy, and lines broken by Chromium's ASCII table** (`gpui`). A leaf's measure function
   says where its first baseline is (`Window::report_first_baseline`) and layout gives it to Taffy, so
   `align-items: baseline` aligns text of several sizes, and boxes that hold text, by their first lines, as CSS
   does: without one Taffy took each item's bottom, and words beside an icon sat a few pixels off. GPUI's own text
   reports its first line's, and the kit's inline formatting context its own. Patch 5's wrapping breaks where
   Chromium does: between two ASCII characters by Chromium's own table (`ascii_line_break`: never after a slash,
   after a hyphen or a question mark, before an opening bracket), by UAX #14 elsewhere
   (`line_break_opportunities`). And an element that paints one line in several pieces can make one record of them
   for patch 7's tests (`Window::painted_text_mut`).
10. **Text reports its first baseline when its measure is cached** (`gpui`). A text measured again at the widths it
   was measured at gave its size from the cache and no baseline, and Taffy aligned it by its bottom: GPUI measures a
   line cut with "…" again at the width it was cut at, so a truncated label in a row with `align-items: baseline`
   sat off its neighbours' text. The cached path reports the first measure's baseline.
11. **Images take their natural size as CSS gives it** (`gpui`). An `img` with neither width nor height was given
   both its natural width and height, so `max-width: 100%` narrowed it and left it as tall, and one given a share
   of its parent's width kept its natural height. As CSS sizes a replaced element, it takes its natural width
   alone, and its height, or whichever dimension isn't set beside one that is, follows through its ratio.
12. **A line cut with its affix starts at the line's start** (`gpui`). A line too long for its box, cut short with
   "…", was set by its `text-align`, so a right-aligned table cell's cut words stood off its left edge by what the
   cut left over. CSS sets a line that overflows at its start, and so does Chromium; a clamped paragraph's last
   line keeps its alignment, as Chromium's does.
13. **An element's given label** (`gpui`). `Interactivity::given_label` reads the accessible label an element was
   given, so the kit names a link by its words only where nothing else has named it, as an accessible name is
   worked out: an `aria-label` first, the content after.
14. **An underline as far below the baseline as its style says** (`gpui`, and the struct literals of `gpui-base`
   and `gpui-component`). GPUI drew every underline at a share of the font's descent. `UnderlineStyle::offset`
   says where its top is, from the baseline the line's glyphs are drawn on, so CSS's `text-underline-offset` is
   drawn where Chromium draws it; `None` keeps GPUI's own place. The kit gives it and the thickness in whole
   device pixels, rounded as Chromium rounds them (`Css::underlined`).
15. **A corner's radius as a share of its box** (`gpui`). A radius was a length alone, so `border-radius: 50%`
   could only be worked out against a width written in px. `Style::corner_shares` keeps a corner as a share, and
   `Style::corner_radii_in` works it out against the box as it is painted, whatever sized it: its width, its
   insets, what it holds. A box's background, border and shadows and an `img`'s corners take it.
16. **A quarter turn about a point at paint time** (`gpui`). `Window::with_paint_turn(pivot, …)` turns what is
   painted inside it a quarter clockwise about `pivot`, as `with_paint_scale` scales it: boxes with their corners,
   borders, shadows and gradients, glyphs and SVGs through their sprite's transformation, an underline as a bar,
   and the content mask around them. CSS's `writing-mode: vertical-rl` is a line set across the page and turned
   (the kit's `css/turned.rs`). A line kept for a test has the box it was drawn in, turned, and
   `Window::painted_glyph_bounds` says where each glyph's sprite lands (`test-support` only).
17. **CoreText sets letter-spacing and draws variable weights exactly** (`gpui_platform_apple`). Patch 1's
   `Font::letter_spacing` is part of a font's `FontId` and is added to every cluster's advance as a line is laid out,
   the last one's too; a face variable on `wght` is drawn at the weight asked for (a copy carrying
   `kCTFontVariationAttribute`), not the nearest named instance. Unverified on a Mac but by CI's build and tests.
18. **DirectWrite sets letter-spacing** (`gpui_platform_windows`). The crate didn't build against patch 1's `Font`;
   now its letter-spacing is part of the font's identity and added to every cluster's advance, as on Linux. Variable
   weights at their exact `wght` come with patch 27.
19. **An editor's description and read-only** (`gpui`, `gpui-base`). Elements gain `aria_readonly`, AccessKit's
   read-only flag; `InputAccessibility` gains a description (read after the editor's name, role and value) and
   read-only, which an editor made read-only exposes anyway. The composer needs both.
20. **DirectWrite's text system made alone** (`gpui_platform_windows`). Exported, as CoreText's is, for text shaped
   without a platform: Windows' headless platform has no real text system, and the kit's tests that hold text to
   Chromium's need one.
21. **A window that stands as a panel** (`gpui`, `gpui_platform_macos`, `gpui_platform_windows`). `PlatformWindow`
   gains `set_mouse_passthrough`, `set_focusable`, `set_shadow` and `set_visible`, nothing where a platform can't,
   and `Window` calls them: on macOS `setIgnoresMouseEvents:`, `canBecomeKeyWindow` answering an ivar the window holds,
   `setHasShadow:`, `orderOut:` and `orderFront:`; on Windows `WS_EX_NOACTIVATE`, `SW_HIDE` and `SW_SHOWNOACTIVATE`
   (letting the pointer through and the shadow come with patch 29). The edge's island round a Mac's notch needs them
   ([gpui.md](../../../docs/plans/native/gpui.md), 5.1), and the tray's sheet kept hidden between clicks.
22. **DirectWrite groups the app's fonts by their typographic families** (`gpui_platform_windows`). The kit's fonts
   are one face per weight, each `Inter Variable` with the subfamily `450` and so on; DirectWrite's default
   weight-stretch-style model made each a family of its own (`Inter Variable 450`), so a lookup of `Inter Variable`
   fell back to Segoe UI, 7% narrower than Chromium's. The app's collection is now of the typographic model
   (`IDWriteFactory6`, Windows 10 1903 and later), as CoreText and fontconfig group them.
23. **`box-sizing: content-box`** (`gpui`). `Style` gains `box_sizing` (`BoxSizing::BorderBox`, the default, or
   `ContentBox`), which Taffy takes: an element's `size`, `min_size` and `max_size` are then its content box's, its
   padding and border added around them, a share of the containing block's too, so a row `width: 100%` with a
   padding either side and as much negative margin reaches into its parent's gutters, as the kit's rows do.
24. **SVG text in the app's fonts, and in a substitute for a family the system lacks** (`gpui`). usvg's font
   database held the system's fonts only and matched names only, so a document's `<text>` in `Helvetica, Arial`
   on a system with neither fell to a serif. `SvgRenderer::add_fonts` gives it fonts from bytes, as the text
   system has them, and `SvgRenderer::alias_font_family` the families to try, in order, for a generic family or a
   name no font has: the kit names what Chromium on Linux finds (`althar_kit::fonts`).
25. **A line may break after a run of spaces, whatever follows** (`gpui`). UAX #14 keeps a full stop, a comma, a
   slash or a closing bracket with the word before the space; Chromium asks nothing of what follows a space
   (`line_break_opportunities`), so a word that starts with one moves down whole, and `overflow-wrap: anywhere`
   breaks inside it only where it is too wide alone.
26. **DirectWrite matches the app's own fonts by their families itself** (`gpui_platform_windows`). Patch 22 wasn't
   enough: a font is found with `IDWriteFontSet::GetMatchingFonts`, which knows a family by its weight-stretch-style
   name whichever model its collection was made with, so `Inter Variable` still matched nothing and Segoe UI was
   drawn (its ascent, 2210/2048, where Inter's is 1984/2048; a line 105.8 px wide where Chromium's is 113.78). The
   app's fonts are now matched in the text system, by every family name their name tables give them (typographic,
   weight-stretch-style and Win32), the nearest in style and then in weight as CSS orders them. Each is laid out
   from a collection of its own (`AddFontFaceReference`, `CreateFontCollectionFromFontSet`), under the name, weight,
   style and stretch it has there, so a layout is handed that face and simulates nothing; and a face the renderer
   is handed as another object is known for the font it equals (`IDWriteFontFace5::Equals`).
27. **DirectWrite draws a font variable on `wght` at the weight asked for** (`gpui_platform_windows`). A family
   lists a variable font's named instances, so a weight between two was drawn at the nearer: Bahnschrift at 450 as
   at 400. The font's resource makes a reference at any value of its axes
   (`IDWriteFontResource::CreateFontFaceReference`), and the face is laid out from a collection of that one
   reference, by patch 26's route, so the layout hands back the same instance; one of the app's own fonts that
   varies in weight answers for every weight of its axis. The kit's `tests/directwrite.rs` holds both patches on
   Windows: the kit's fonts by their own metrics, each weight wider than the one before, and one of Windows' own
   variable fonts wider at each of seven weights, of which its family names three (every one installed is measured
   and said; Bahnschrift's letters are as wide at 400, 600 and 700, so it proves nothing either way).
28. **DirectWrite kerns a font given features** (`gpui_platform_windows`). A range of a layout given a typography is
   shaped with that typography's features alone, and the one made for every font named `liga`, `clig` and `calt`
   but not `kern`: once patch 26 drew Inter, every pair was set unkerned, "Reads ana's branch" 115.09 px wide where
   Chromium's is 113.78 (HarfBuzz without `kern` is as much wider). Kerning is among the defaults given back, off
   only where a font's features turn it off.
29. **Windows lets the pointer through a window, and turns its shadow off** (`gpui_platform_windows`). Patch 21 left
   both as nothing there. `set_mouse_passthrough` is `WS_EX_LAYERED | WS_EX_TRANSPARENT`, as Electron's
   `setIgnoreMouseEvents`: a window drawn through DirectComposition has no redirection bitmap for the layering to
   hide, so it draws as before (one drawn without it is given its whole opacity as a layered window). `set_shadow`
   is the window manager's drawing of the non-client area (`DWMWA_NCRENDERING_POLICY`), off or left to the window's
   style. The kit's `tests/panel.rs` asks the system on a real desktop: the window under a point, the screen's pixel
   after the window changed colour, and the window manager's own attribute.
30. **A line kept for a test says how it was turned** (`gpui`, `test-support` only). A line painted under patch 16's
   quarter turn is kept with its box turned, and nothing said so: what read its baseline, ascent and descent took
   them down from the box's top, as on a line set across, and a rail's name down the board was read 16 px tall and
   as wide as its line. `PaintedText::turns` is the quarter turns clockwise it was painted under, so the gallery
   reads a vertical line's glyphs leftwards from its box's right.
31. **A line kept for a test is boxed in LayoutUnits** (`gpui`, `test-support` only). The kept line's box ran from
   its first glyph's start to its last's end as floats, so words that are a whole row were a hair narrower than
   layout has them and than Chromium's range box: its left is rounded down to a 64th of a device pixel and its
   right rounded up, as `ShapeResult::SnappedWidth` rounds a text's width.
32. **An element's address** (`gpui`). A link's node had no URL: elements gain `aria_url`, AccessKit's `url`,
   which the kit gives a link from its `href`, as a browser's link says where it goes.
33. **A row that shrinks to fit is no wider than what there is** (`taffy`). Taffy gave a flex row sized to its content
   the length of its longest line, though there was less room: one in a column that aligns to its start, or placed
   absolutely, ran past its box, and the text in it never wrapped. A row's width is now CSS's `fit-content`: what
   there is where its items are wider, and no less than they need at their narrowest. A height isn't fitted.
34. **A drop shadow is cut out of its box, and its corners grow with its spread** (`gpui`, `gpui_renderer_wgpu`,
   `gpui_platform_apple`). GPUI painted a drop shadow whole, so a translucent box was darkened by its own. CSS paints
   none of it inside the border box; under an opaque background it runs a pixel under the edge, as Chromium has it,
   so no seam shows. A spread shadow's corners are its box's grown by the spread, where GPUI kept the box's.
35. **What takes focus and what scrolls, kept for a test** (`gpui`, `test-support` only). An element that takes focus
   with no id has no accessibility node, and nothing said how far one had scrolled. While lines of text are kept
   (patch 7), `Window::kept_interactive` lists what a frame laid out that does either, each before what it holds: its
   box, its focus handle, its scroll offset (shared, so setting it scrolls it) and how large its content is. The
   gallery's plays focus and scroll by it.
36. **When what is drawn shows, for a motion a test steps** (`gpui`, `test-support` only). A test draws what an event
   or a timer changes at once, where a person's window draws it at the display's next frame, so a motion started a
   fraction of a frame early. `BackgroundExecutor::draw_at` has `now()`, which motions read, answer when what is drawn
   at a time shows; timers still run on the clock itself, which
   `clock_now()` reads. The gallery's motion capture steps frames by it.
37. **An observed element says it is transparent** (`gpui-base`, `test-support` only). One with an opacity of 0 read
   as hidden, as `visibility: hidden` does; Playwright counts it as visible, since it is there and takes a press, as
   a tab's × does before it is pointed at. `ElementSnapshot::transparent` says so, and the app's driver reads it.
38. **Glyphs and SVGs rotated by any angle at paint time** (`gpui`). Patch 16 turns what an element paints by quarters;
   a chevron turning over is at every angle between. `Window::with_paint_rotation` rotates the glyphs and SVGs painted
   in it about a point, composed with the scale and turn they are painted under; boxes, borders and shadows are not.
39. **What is painted fades along its box by a linear mask** (`gpui`). GPUI has no `mask-image`. `Window::with_paint_fade`
   takes a box, a side and stops, each a share of that side and how opaque what is painted there is, and the scene
   cuts each primitive painted in it into strips along whole pixels, each as opaque as the mask is there. (Where two
   overlap it fades as one since patch 73.)
40. **An observed element says whether the focus it tracks is on it** (`gpui`, `gpui-base`, `test-support` only). One
   that calls `track_focus` before it is observed read as not known, so a driver's `toBeFocused` never held for it.
   `Interactivity::tracked_focus` gives the handle, and `ElementSnapshot::focused` reads it where it was given none.
41. **A translucent underline is painted as its colour says** (`gpui_renderer_wgpu`). The shader multiplied an underline's
   opacity by itself, so one at 18% was drawn at 3%: a link's line was hardly there on Linux and in the gallery. Metal
   has it right.
42. **A text area's rows run to its edge, and its placeholder wraps** (`gpui-base`). Every input that wraps kept 10px
   free at the end of its rows for the caret, so a text area broke lines a browser doesn't; now only a code editor
   does. A placeholder was one line however long, cut at the field's edge.
43. **What moves for ever is moved by the scene** (`gpui`). A frame asked for by `request_animation_frame` notifies the
   view that asked, and with it every view it is in: the window was laid out and painted again for each frame of a
   spinner, some 12 ms of a processor on a task's screen. `Window::paint_looped` paints it once as it rests, and before
   each frame shows, the scene writes what was painted where a `LoopMotion` has it by then: moved, scaled, turned and
   faded, a loop in a loop and a fade between them too (`src/looped.rs`), as a browser's compositor does for an
   animation of `transform` and `opacity`. What it covers over a round finds its place among what is drawn. A path, a
   surface, a native view and a box turned can't be moved so, which it says. `LoopMotion::every` holds it to so many
   frames a second, and a stretch it stands still for needs none. `frames_presented` counts a window's frames, and
   `advance_scene` (`test-support` only) moves the scene as the next frame would. Its own tests are in that file; the
   kit's `tests/looped.rs` and `tests/looped_same.rs` hold it to what drawing anew shows.
44. **Where the pointer is now** (`gpui`). A window that lets the pointer through hears none, and the one call that asked
   the system afresh, `bounds_changed`, also asked for a frame. `Window::pointer_now` only asks.
45. **A list draws its overdraw where the page is read whole** (`gpui`). A list only measured the rows beyond its view, so
   a screen reader and a driver found nothing a person had scrolled past, which a browser still has on the page.
   `Window::is_read_whole` says whether assistive technology, or a test that keeps the painted text, reads the
   window; then those rows are drawn, clipped. Nothing more is drawn for anyone else.
46. **What a Mac's window shows, read back in a release too** (`gpui`, `gpui_platform_apple`, `gpui_platform_macos`).
   `Window::render_to_image` was a test build's alone; a report's picture of the window is one (crates/app/src/picture.rs).
47. **Borders and underlines dashed and dotted as Chromium strokes them** (`gpui`, `gpui_renderer_wgpu`,
   `gpui_platform_apple`, and the struct literals of `gpui-base` and `gpui-component`). GPUI's dashes were two and one
   times the border's width whatever that was; Chromium's are three and two times it under 3px. They are laid round
   the outer edge from the end of its top left corner, or along each side of a square box, their gap stretched to the
   count that keeps it nearest (`StyledStrokeData::SetupPaintDashPathEffect`). `BorderStyle` gains `Dotted`, square
   dots as Chromium draws them up to 3px, and `UnderlineStyle` a `line`: a broken underline is painted as the top
   border of a box as tall as it, so one shader breaks up both. A dotted line over 3px, whose dots are round, isn't
   drawn so, and Metal's half is checked by CI's build alone.
48. **Glyphs filled with a gradient across a box** (`gpui`). CSS's `background-clip: text`: `Window::with_paint_ink`
   takes a box and stops across it, each with its colour, and the scene cuts each glyph and underline painted in it
   into strips along whole pixels, each in the colour there. Colours that run down or at an angle have no way in.
49. **An italic a family lacks is slanted on Linux** (`gpui_renderer_wgpu`). A font asked for in italics whose face is
   upright is another `FontId` of the same face, its glyphs slanted by a quarter as they're rasterised and its
   advances its own, as Chromium draws one (`font-synthesis`). CoreText and DirectWrite are as they were.
50. **Sizes of what a box holds, and of a fraction and pixels** (`gpui`, `gpui-base`, `gpui-component`, `taffy`).
   `Length` gains `MaxContent`, `MinContent` and `FitContent`, the sizing keywords Taffy already lays a box out by, and
   `Calc`, so many pixels and a fraction of the parent's size: a size, a margin or an inset of `calc(100% - 24px)`.
   Taffy holds a `calc()` as a handle, whose bits are the two, and its tree, which gave back 0, now reads them.
51. **What is laid out on its own keeps its place to a fraction of a pixel** (`gpui`). An element laid out as a root and
   placed (`prepaint_at`: a box in a line of text, a list's row, a cached view) was moved to the nearest whole pixel,
   up to half a pixel off what Chromium draws. It keeps its place, and is snapped as it's painted, like everything
   else; what scrolls is offset by whole pixels, as before.
52. **A transition interrupted goes on from what the last frame showed** (`gpui-base`). It started the next from where it
   would be at the frame that shows the change, a frame further on than a browser, whose style changes are made between
   two frames. One no frame drew for longer than one lasts is still read where it is now.
53. **A grid's least width counts an item with a least size of its own by that** (`taffy`). Asked for its least width, a
   grid sized its `auto` columns by the longest word of what they hold, whatever least size that says. Chromium takes
   `min-width: 0` at its word there, as Taffy already did a scroll container's zero, so a line cut short in nested
   grids holds none of them open.
54. **Direct3D draws the scene as the other two do** (`gpui_renderer_d3d11`). Patches 34 and 47 taught Metal's and wgpu's
   shaders a record they lengthened and a border's new style, and Windows' weren't here to teach: every shadow of a batch
   after its first was read from the wrong place, a button's edge as a cyan box, and dashes were Zed's. Its shaders have
   both now, and the renderer doesn't build where a record is longer or shorter than they read it.
55. **What a box holds is cut to its round corners** (`gpui`, `gpui_renderer_wgpu`, `gpui_platform_apple`). A content
   mask is a rectangle, so a picture, a header or a last row showed square past the corners of a card that hides its
   overflow. `Window::with_rounded_mask` is `with_content_mask` with radii, and a `div` whose overflow is hidden both
   ways uses it with its own corners, inside its border. The scene keeps the round clip and gives it (`Rounding`) to
   each primitive that comes to one of its corners as it is inserted; the shaders cut that one, a pixel's edge part way
   through. One that comes to none keeps no radii and is drawn as before, on its fast path. A box in another carries its
   own corners, and the other's where they share one: where an inner box reaches a corner of the outer's that it doesn't
   share, only the inner's are cut. What the scene moves (43, 44) goes with a clip painted in its loop, and one that
   turns is left to the window. The pointer is tested against the rectangle, and a native view isn't cut. Windows'
   shaders are patch 62's. Two tests of `gpui`'s own that didn't build, or didn't round, since 47 and 48 are put right.
56. **What is painted and hit stacks by level** (`gpui`). Elements painted in the order of the tree, so a `z-index` did
   nothing and a cover laid over a row took the press meant for a button on it. `Window::with_stacking` puts what an
   element prepaints and paints at a level among what is around it. Hitboxes and paint operations stay in the order
   they were made, which cached views, the reading order and an event's way up go by; the pointer's test and the scene
   read them in the stacked order (`src/stacking.rs`), worked out only where something is out of it. A paint layer and
   a loop are kept whole. What CSS places with no `z-index`, over what isn't placed, has no level of its own.
57. **A flex item's base size isn't clamped** (`taffy`). A block measured for it was cut to its own `min-width` and
   `max-width` first, so a long line with a `max-width` gave up too large a share of the room missing.
58. **A line cut short is kept with all it says** (`gpui`, `test-support` only). `PaintedText::whole` is a line's words
   from its start, where an ellipsis stands for the rest: a browser's `textContent`, which an end-to-end spec reads.
59. **The app answers before the system ends it** (`gpui`, `gpui_platform_macos`, `gpui_platform_windows`). A Mac's Dock,
   a logout and a shutdown ended the app at once, and Windows ended its session with no say of the app's, so Quit's
   question was never asked and the runtime never stopped cleanly. Where the app takes `App::on_end_asked`, the system
   waits until it quits (`App::quit`) or goes on (`App::stay`): `applicationShouldTerminate:` answers later, and
   `WM_QUERYENDSESSION` holds the session with a reason Windows shows.
60. **A box can blur what is behind it** (`gpui`, `gpui_renderer_wgpu`, `gpui_platform_apple`): CSS's
    `backdrop-filter: blur() saturate()`, as `Style::backdrop` or `Window::paint_backdrop`. The renderers drew a frame in
    one pass, which can't read what it draws. A frame with such a box ends its pass there, halves what is under the box
    until its blur is 4px of standard deviation or less, blurs that across and down, mirrored at the box's edges as
    Chromium does, and goes on in a pass that starts with the box, cut to its corners. A frame with none is drawn as it
    was, in one pass, and nothing is made for it.

    What it costs while one shows: about a third of the box's own pixels in textures (4 bytes each: 1.2 MB for a panel
    360 by 600 at 2x), let go with the frame that shows none. On Linux a window's own texture can't be read,
    so the frame is drawn in one as large and copied: 4 bytes a pixel more, 5 MB for a window 1440 by 900 at 1x and
    21 MB at 2x. On macOS the drawable is read, so there is no such texture, but the layer can't be compressed for the
    display meanwhile (`framebufferOnly`). A paint fade doesn't cut one. This also gives a macOS test of the renderer's
    own a field it has lacked since 55.
61. **Text on Linux is corrected as Skia corrects it, and icons aren't** (`gpui`, `gpui_renderer_wgpu`). A glyph's
    coverage went through DirectWrite's contrast and gamma, for every platform `gpui_renderer_wgpu` draws, which made
    text on Linux 2% to 9% heavier than Chromium's, most where it is light on dark. There it goes through Skia's now, with
    Chromium's gamma (1.2) and contrast (0.2) for Linux. `GPUI_FONTS_*` still asks for the other. An icon is a shape and
    not text, so its coverage is drawn as it is, as a browser fills a path, on every platform
    (`SpriteAnimationId::of_a_shape`). Windows' text keeps DirectWrite's.
62. **Direct3D cuts to round corners too** (`gpui_renderer_d3d11`). Patch 55's `Rounding` in each record of its shaders, and
   what it cuts, as wgpu's have it.
63. **Windows' Basic Render Driver is software** (`gpui_renderer_d3d11`). Where a computer has no graphics driver it is the
   display's own adapter, and doesn't say so: `gpu_specs` knows it by its vendor and device, and what moves for ever goes
   at the pace of a window the processor draws (`althar_kit::foundations::loops::pace`).
64. **Direct3D blurs what is behind a box too** (`gpui`, `gpui_renderer_d3d11`, `gpui_renderer_wgpu`,
    `gpui_platform_apple`). Patch 60's blur in Windows' own renderer, which didn't build without it. What is under the box
    is copied out of the window's texture, so it costs the box's own pixels once and a third more. What each renderer's
    passes are told (`Backdrop::plan`) is worked out once, in `gpui`. An icon's coverage is drawn as it is there as well
    (61).
65. **A file dragged over a window is the mouse's** (`gpui`). A hitbox isn't hovered while the last input was a key, and a
    file dragged in from another app comes with no mouse moves, so one dropped after typing was dropped on nothing.
66. **The accessibility tree's dump says what of a text is selected** (`gpui`). `Window::debug_a11y_tree_json` had a field's
   text and not its selection, which a story's play reads as `selectionStart` and `selectionEnd`.
67. **An input's text for the element that stands for it** (`gpui-base`). The kit's fields are nodes of their own round an
   input that has none, and only the input's own node was given its text runs, so a screen reader heard a field's value
   and not where its caret was. `InputBaseState::accessible_text` gives them to that element.

68. **The space at the end of a field's row hangs past its edge** (`gpui-base`, `gpui`). A text area counted the space after
    a word in the word's width, so a word that fits its row without it went to the next. As patch 5 has it for text that
    isn't edited, spaces at a row's end hang. The import `gpui`'s debug overlay has lacked since 55 is there again.
69. **A picture that moves keeps its bytes and two frames, not all of them** (`gpui`). Every frame of a GIF or a WebP was
    decoded at once, 1.6 MB each for one of 800 by 500: a README of ten was 1.73 GB, and the system ended the app. One is
    kept as a browser keeps it now (`animated_image.rs`): its bytes, the frame shown and the one after, decoded off the
    window's thread as it is come to, forward alone, and again from the bytes at a round's end. The atlas has a tile for
    the frame drawn, and for the last while the next takes its place. The view that shows it is drawn again when a frame
    is due, not for each the display has. Out of the window's sight or in a hidden window nothing is decoded, and a second
    later its decoder and the frame after are let go; under reduced motion it stays at the frame it is at. It plays the
    rounds its file says and then stays at its last frame, a delay of 10 ms or less is 100, and one drawn twice is at one
    frame, as in Chromium; a PNG that moves does too. `RenderImage::frame_count` is 1 for one that moves, and `as_bytes`
    gives the frame it is at.

70. **A large still picture keeps its bytes and one copy as large as it is drawn** (`gpui`). A screenshot of 3000 by 3000 was
    36 MB decoded and as much again in the atlas, however small it was shown. One of more than a million pixels
    (`fitted_image.rs`) is decoded off the window's thread once it is in sight, scaled to the size it is drawn at the
    window's scale, each pixel the mean of those it covers, and made again where it is drawn larger, or at under half. Its
    size is known before. `RenderImage::play`, before `Window::paint_image`, says how large it is drawn and has it drawn
    again once it is there: what paints one without it paints nothing. `as_bytes` decodes all of it for whoever asks.
71. **An element hears its hover by every handler bound to it** (`gpui`). A second `on_hover` took the first's place in a
    release, and stopped a debug build. Each is called now, in the order bound, so a component's own is heard beside the
    one the kit's CSS engine follows the pointer by.

72. **A large plain rectangle in a round box is cut only in its corners' rows** (`gpui`). A window's background, or a
    picture, that came to a round corner (patch 55) had every pixel read its record and measure the corners, and an
    opaque one hid nothing under it, which the software renderer pays for. `Scene` draws it as three now, and only the
    rows the corners are in are cut.
73. **What a faded box holds fades as one** (`gpui`, `gpui_renderer_wgpu`, `gpui_platform_apple`,
    `gpui_renderer_d3d11`). Each thing in a box with an `opacity`, or under `with_paint_fade`, was drawn that faded on its
    own, so where two overlapped the lower showed through the upper. `Scene` notes where such a group starts and ends
    (`start_group`), and where one thing in it is over another it is put together again as it is finished: a copy of what
    is under the group is kept (`BackdropKind::Keep`), the group drawn whole, and the copy laid back over it as opaque as
    the group isn't (`LayBack`), in strips where it fades along its box. The rest is drawn as before, as is what fades in
    a layer or a loop. On Linux a frame with one is drawn in a texture of its own, as one with a backdrop is.

74. **Scrollbars for whatever scrolls** (`gpui`, `taffy`, `gpui-base`). GPUI scrolled and drew nothing for it. An app
    that calls `App::set_scrollbars` has one on every scrolling div and list of every window (`elements/scrollbars.rs`),
    as Chromium draws it and answers the pointer: on Windows and Linux with its arrows, beside the content; on a Mac the
    system's, over it while it scrolls or beside it always, as the person has set. One beside the content takes its room
    only where the content overflows, worked out in the same layout (`Style::auto_scrollbars` in Taffy). A list's rows
    not measured yet stand as tall as the others are on average, so its thumb is true from the start. A text area wraps
    beside its own, which was `gpui-base`'s (`scrollbars_over`). How far a box with a border scrolls had left the border
    out, and stopped short of its end by it. What doesn't overflow costs a comparison.

75. **A list scrolled to above an item draws what stands there** (`gpui`). `ListState::scroll_to` with an offset over its
    item's top, as one brought in with room above it, left that room blank until the person scrolled. The items before it
    are measured up to the view's top, and the list's place is in the one there.
76. **Files copied in a file manager are pasted as files on Linux** (`gpui_platform_linux`). The clipboard was read as a
    picture or as text alone, so a file manager's files came as their paths' text. Their list (`text/uri-list`) is read
    first, on X11 and on Wayland, with the paths as text beside it for a field that takes no files, as on a Mac; one of
    links is read as text still. A long list dragged in on X11 was cut at 4 KB, and is read whole.
77. **What fades as one is drawn into the window's own texture** (`gpui_renderer_wgpu`), where the platform lets it be
    copied from. Patch 73 drew a frame that has a faded group into a texture as large as the window, and that to the
    window: 10 MB of the ten tasks' screen on Linux for good, as the allocator keeps what a view's fade took. A frame
    with a blur is still drawn so, since a blur samples what is under it; and a pipeline is made as it is first taken.
78. **A flex item is held to its least and largest sizes without its margins** (`taffy`). What an item gives a container
    sized by its content was held to its `min-height` or `max-width` with its margins in it, so one with margins of less
    than none made its column taller than it stood, and one with a `max-width` lost its margins from its row.
79. **A grid item wider than its area is as tall as at its own width** (`taffy`). An item that nothing stretches, and whose
    content is wider at its narrowest than its track, stood at its own width and as tall as at the track's.
80. **A click in a Mac's scrollbar goes there where the person has set it so** (`gpui`, `gpui_platform_macos`). "Click in
    the scroll bar to" is read as the bar is pressed (`Platform::scrollbars_jump`); Option does the other, as in Chromium.
81. **A window's picture on Linux is the renderer's own** (`gpui`, `gpui_renderer_wgpu`, `gpui_platform_linux`).
    `Window::render_to_image` is there in a release on Linux too, on X11 and Wayland: the last frame is drawn again into a
    texture and read back, as on a Mac. Wayland gives an app no picture of its window without asking the person, and X11,
    where nothing composites the screen, one with what lies over it.
82. **What fades as one over one colour keeps no copy** (`gpui`). Patch 73 kept a copy of what is under a faded group.
    Under a view that fades in is its window's ground, one colour: that colour laid over it, as opaque as it isn't, gives
    the same pixels. The ten tasks' screen holds 8 MB less for it than with the copy, on Linux.
83. **Full screen asked for as a Mac's window moves is done once it has** (`gpui_platform_macos`). AppKit hears no
    `toggleFullScreen:` while it takes a window into full screen or out of it: a second press was lost. It is kept, and asked
    again as the first is done, as Electron does.
84. **What scrolls scrolls by the keys too** (`gpui`). The arrows, Page Up and Page Down, Home, End and Space did nothing
    outside what handles them itself. They scroll the innermost box around the focus that can go that way, or the one
    pressed last, as in Chromium, once nothing else has taken the key: a component that handles one stops it. A field
    keeps all but Page Up and Page Down.
85. **A box scrolls to the end of what it holds** (`gpui`, `taffy`). How far a box scrolled was the span of what it held, so
    a wash standing over its top and left made it scroll, and the margin before its first child was lost from its end. It
    is where the furthest of them ends now, with its margin and the box's padding (`TaffyTree::scroll_range`); less than
    half a pixel makes no scrollbar.
86. **Pickers say what they are for, and a window says it is minimized** (`gpui`, `gpui_platform_linux`,
    `gpui_platform_macos`, `gpui_platform_windows`). `PathPromptOptions` takes a title, a message over the files (a Mac's
    alone), the folder it opens in and whether hidden files show, which Electron's `dialog.showOpenDialog` takes.
    `Window::is_minimized` says so on X11, a Mac and Windows; Wayland never tells a client.
87. **A Mac's Edit and Help menus are whole** (`gpui`, `gpui-base`, `gpui-component`, `gpui_platform_macos`). `OsAction`
    gains Paste and Match Style and Delete, sent as AppKit's selectors, so a page with the focus hears them as well; a
    field pastes the clipboard's text alone by `PasteAsText` and deletes what is selected by `DeleteSelection`. The Help
    menu is said to AppKit, which puts its search of the menus there. A pop-up is transient, so Mission Control leaves
    it out, as Electron's `hiddenInMissionControl`.
88. **A picture that moves holds one frame until it is in sight** (`gpui`). Patch 69 kept its second frame and its decoder
    from when it was read, so nine pictures below a README's first held 29 MB no one had seen.
89. **A window says how long each frame and each press took** (`gpui`). `Window::on_took` hears a frame's time, from when
    it was asked for until it was handed to the system, and a press's until the frame it changed was, or until it was
    handled where it changed nothing. The app logs its slow ones by it (`app/src/slow_frames.rs`); GPUI's own profiler,
    which measures more, isn't built in.
90. **A save dialog offers one kind of file** (`gpui`, `gpui_platform_linux`, `gpui_platform_macos`,
    `gpui_platform_windows`). `App::prompt_for_new_file` asks where a file of one kind goes, by its name and extension,
    as Electron's `showSaveDialog` does.
91. **A redraw asked for as the window is drawn comes after it** (`gpui`). `Window::refresh` was lost while a frame was laid
    out or painted, which is where what goes by a measured size asks for it: after the window changed size, a container
    query or a line cut to its room kept the last size's until something else drew. The next frame draws it now.
93. **A box is hit as CSS hits one** (`gpui`). Every hitbox under the pointer heard a press, so what floats over a button
    pressed it too. An element that says so (`pointer_box`) is the only one hit where it is the topmost, with those it
    stands in (`Window::within_hitbox`), for presses, hover, titles and cursors; the wheel is for what scrolls among them,
    or else behind, as in Chromium. `pointer_events` lets the pointer through an element and what is in it.
94. **Text on Linux is smoothed by the screen's colours only where the system says so** (`gpui_platform_linux`). It always
    was, with coloured fringes; most systems ask for grey. As in Chromium, `Xft.rgba` says, else fontconfig.
95. **A press on nothing that takes the focus lets go of it** (`gpui`), as in a browser: a key after a click on empty page
    went to the field or the button left behind. What takes the focus, or prevents a press's default, is as it was.
96. **A picture larger than an icon is drawn from a copy as small as it is** (`gpui`). Patch 70 did so past a megapixel; a
    smaller one, drawn at a sixth of its size, passed most of its pixels over. It starts at 256 by 256.
97. **Tab goes on from where focus was, and shows what it reaches** (`gpui`). Where the element focused went from the
    window, or was blurred, Tab started again at the window's first; it goes on from its place among those left now. What
    it reaches is scrolled into view, to the nearest edge where a part of it shows and else to the middle, as Chromium's.
98. **What shows in turn doesn't show all at once** (`gpui`). Pictures shown one after another by a loop each all showed
    where the scene had yet to move them, as in a picture taken of the window, or couldn't: a spinner was a closed ring.
    `LoopMotion::hidden_at_rest` keeps all but the first from showing there.
99. **A picker shows the kinds of file it is for** (`gpui`, `gpui_platform_linux`, `gpui_platform_macos`,
    `gpui_platform_windows`). `PathPromptOptions::kinds` are shown first, all as one, and every file can be chosen after,
    as Chromium's picker has it for a file input's `accept`: a filter on Linux and Windows, a pop-up button under a Mac's
    panel, which nobody has seen.
100. **A block sets its children in columns** (`gpui`, `taffy`). CSS's `columns` had to be made up of flex columns, dealt
    out from the heights each child was last drawn at: a frame late, and wrong until then. `Style::columns` deals them out
    as they are laid out. It breaks no child between two columns, as if every one said `break-inside: avoid`.
101. **What is scaled is drawn from a whole pixel** (`gpui`), as Chromium puts an element with a `transform` on one before
    it transforms it, its boxes snapped there and then scaled; it was scaled from the fraction it was laid out at. A
    box of one colour covers part of the pixels its edges then fall in, where the shaders drew them whole or not at all.
102. **A box that ends where a round corner does is cut once** (`gpui`). Patch 72 split one off the corner for ever, where
    its edge and the corner's end differed by the last bit of a float, until the stack ran out.
103. **A slow press says the role of what it was on** (`gpui`). `Took::Press` has the role of the innermost that hears
    clicks where it was: a button, a menu's item. Never its name or its id, which can hold what a person wrote.
104. **A picture drawn larger than it is ends in its own colours** (`gpui_renderer_wgpu`, `gpui_platform_apple`,
    `gpui_renderer_d3d11`). It was read past its outer texels' middles, partly from the clear texels round it in the
    atlas, which drew a dark line inside its edges.
105. **What has the focus shows it until the next press** (`gpui`). Its ring went with the first move of the mouse after a
    key, as hover comes back; a browser's `:focus-visible` stays until a press. `Window::focus_is_visible` says so.
106. **Tab goes round inside a box without scrolling what is outside it** (`gpui`). A dialog or a popover kept Tab in it by
    going round the window's stops until one was inside, and since patch 97 each one passed was scrolled into view, so the
    page behind moved. `Window::focus_next_in` finds the next one inside before the focus moves.
107. **A part of a frame is drawn from the last one while nothing it is drawn from changed** (`gpui`, `taffy`). GPUI drew
    every element of a window for each frame, whatever changed in it. `kept(id, key, draw)` and `Entity::kept` draw theirs
    anew only when the key differs, an entity it read was notified, what it asked (whether something has the focus, whether
    the pointer is over it, how far a box is scrolled) answers otherwise, or it stands elsewhere or is painted through
    something else (`src/kept.rs`). Otherwise its layout nodes stay as they were laid out, and its hitboxes, listeners,
    primitives and accessibility nodes are copied from the last frame. A part in it that alone changed is drawn alone, in
    its place, and the rest copied around it, while it takes the room it did. What an app's elements read of those above
    them, which GPUI doesn't know of, is set around it again (`App::set_surroundings`); one that `stays` waits, as a page
    behind a dialog does, until it is let go. `Entity::cached`, which the app used nowhere, keeps its views by the same
    records: it wasn't drawn anew by an entity it only read, and lost its accessibility nodes.
    `Window::refresh` draws again what read the entities its handler updated, and the whole window where a global changed or
    nothing says what did (`src/touched.rs`; `refresh_whole` always does); a press, the focus and the switch between keys
    and pointer draw again what asked about them. `Window::stale_in_frame`, for tests, compares a frame with one drawn whole.
108. **A box a scale leaves between pixels hides what is under it** (`gpui`), on the pixels all its own: they are drawn as a
    plain rectangle, and only those its edges cross are cut to it (patch 101).
109. **Assistive technology is given the words, what can be pressed, and a dialog alone** (`gpui`). Text without an id had
    no node, so a screen reader heard the buttons and nothing written between them: `Window::accessible_text` gives the
    words GPUI's text draws, and the kit's own, but in a control whose name says them. What opens by the pointer going
    down, or by its keys, says it can be pressed, and is by its keys, wherever it is scrolled to.
    `accessibility_modal` leaves only a dialog and what is live, `accessibility_focus` gives a field its input's focus,
    `accessibility_option` is the option a field is on, `accessible_separator` a line between groups, and
    `accessibility_hidden` is `aria-hidden`.
110. **No pipeline is built for a video no one draws** (`gpui_renderer_wgpu`). Only a Mac's renderer draws surfaces: this
    one built their pipeline with the others as it started and drew nothing with it, and a software driver kept what it
    compiled of it for good.
111. **An inline-size container has no width of its own** (`taffy`, `gpui`). `container-type: inline-size` contains a box's
    inline size: what holds it is sized as if the box held nothing, and it takes its width from what holds it or from its
    own style. Taffy sized it by what it held, so a card with such a foot asked for more room in a row than the web's.
    `Contain` gains `INLINE_SIZE`, and GPUI's style `contain_inline_size`.
112. **Hover stays through typing** (`gpui`). A key ended every hover until the mouse next moved, so what the pointer
    rested on went plain as the person typed. As a browser's `:hover`, it goes by the pointer and what is under it alone,
    and `HoverListenerMode`, which chose between the two, is gone. A tooltip still goes at a key.
113. **Words and icons lean** (`gpui`), as CSS's `skewX()` leans them (`Window::with_paint_skew`); a box stays upright.
    And a glyph or an icon that leans or turns (`gpui_renderer_wgpu`, `gpui_platform_apple`, `gpui_renderer_d3d11`) is
    read no further than its outer texels' middles, as patch 104 has it for pictures, where it showed specks of its
    neighbours in the atlas; and is drawn a pixel larger all round, fading out there, where its own picture cut it off.
114. **A row in a list's overdraw keeps what it kept** (`gpui`). It is only measured there, so what its elements kept went
    with the first frame that didn't make them: a round opened in a thread was closed again once it had been scrolled past,
    where the web keeps what it draws near the view. The list has the window keep the states a row used for as long as the
    row is in the overdraw; past it they go, as a page's do.
115. **A press on X11 shows at once where the window rested** (`gpui_platform_linux`). Frames there come from a timer of
    ours, so a press waited half a beat on average for no display's sake. A key pressed, or a button let go, brings the next
    frame forward where the last was shown a beat ago or more, and the ones after beat from there: no two are nearer than
    they were, and a press let go of before a frame showed it down has one. A key held, whose presses come less than 60 ms
    apart, keeps the beat it had, and so has no more frames than it had.
116. **A box with a border or round corners covers its share of its outermost pixels** (`gpui`, `gpui_renderer_wgpu`,
    `gpui_platform_apple`, `gpui_renderer_d3d11`), where a scale leaves it between them. It and the strips it is drawn in
    are over the whole pixels it touches; one whose middle was outside it was left out, and a border there was thinner
    than Chromium's.
117. **An icon in a scaled box is where the scale puts it, and what fades holds what stacks in it** (`gpui`). An icon was
    put on whole pixels under a scale too, up to half a pixel off and grown to a whole size, so its strokes were dimmer
    than Chromium's (`Window::drawn_bounds` and `without_paint_scale` let the kit's own drawings do the same). And what a
    faded box holds at a `z-index` was painted after the box's fade had ended, whole.
118. **A list's wheel goes as far as it says** (`gpui`), over items never measured too: each stands as tall as the
    scrollbar's guess (patch 74), where it stood as nothing, and one long turn up a thread stopped a screen on.
119. **A Mac's files copied by their addresses are pasted** (`gpui_platform_macos`). Only the list of names a program gave
    before each file was an item was read, which one that writes files by today's pasteboard doesn't give: they pasted as
    nothing. The addresses are read first. `tests/finder.sh` tries it with Finder's own Copy, on a runner.
120. **A small drawing's strokes cover their pixels as Chromium's do** (`gpui`). tiny-skia puts an edge to a quarter of a
    pixel each way, where Skia does so down alone and works out what it covers across, so an icon's stroke 1.25 pixels
    wide was drawn as 1. An SVG no larger than an icon, its strokes all wider than a pixel, is drawn four times as wide and
    averaged; one a pixel wide or less stays the hairline both draw.
121. **What a scale moves says where it shows** (`gpui`, `gpui-base`). A node's box, that of its words and what the tests
    read of both were where it is laid out: a card drawn at nine tenths told a screen reader of a box it isn't in, and
    was pressed for it there.
122. **What assistive technology is told: all of a control on Linux and a Mac, and the page again once a dialog closes**
    (`accesskit_atspi_common`, `accesskit_macos`, `gpui`). AccessKit's tree has what opens, what is open, where one is and
    a heading's level, and its Windows adapter says it; these two left it out, in their latest releases too (0.21.2,
    0.27.3). Each is said as Chromium says it on that system; and a Mac's heading has the role VoiceOver knows one by,
    `AXHeading`, where it had `Heading`. And with a part of a frame drawn from the last one (a patch above), the page kept
    behind a modal dialog named nodes the system had let go of once it closed, which AccessKit panics on: the app went
    with a screen reader on. A tree a dialog covers part of, or that says which option a field is on, is read whole, as is
    the one after. Words with no id are known by their view, so a part drawn alone gives them the ids they had. For a test
    (`test-support` only), `Window::read_accessibility_tree` gives the tree as it is now, and from then on, as where a
    screen reader runs.
123. **A picture drawn small is read from a half of it** (`gpui`), the one nearest the size it is drawn at, as Chromium reads
    one from its mip levels. Read at four texels to a pixel, a screenshot under half its size lost the stems of its
    letters. Each half is made once; one that moves, or is decoded at the size it is drawn, has none.
124. **A window keeps the textures of fewer pictures it shows no more** (`gpui`). It kept 64 MB of them, a few screens'
    worth of what had gone by, and an hour's use held them all; it keeps 16 MB.
125. **A flex item's base size isn't clamped, whatever lays it out** (`taffy`). Patch 57 did it for a block; a flex
    container and a grid were still cut to their own `min-width` and `max-width` first, so a tab with a long name shrank
    with the others where the web's keeps the most a tab may take.
126. **A picture's next frame takes its place on show** (`gpui`). `Window::swap_image(old, new)` draws `new` wherever the
    frame on show drew `old` and presents it, with nothing laid out or painted again, a part copied from that frame
    after it too. It says `false` where the window has to be drawn: a draw already due, another size, one drawn in part
    or not at all. A page beside a conversation gives sixty frames a second, and each had the whole window drawn.
127. **Tab reaches the rows a list only measured** (`gpui`). The rows of a list's overdraw left no tab stop, so Tab went
    from before a thread to its first row in view, past those a browser has on the page and scrolls to. While the person
    moves by Tab (`Window::focus_next`, `focus_prev`) they are drawn, as where the page is read whole; the first such move
    waits for the frame that draws them, and a press or another key ends it. `focus_next_in` doesn't ask for them.
128. **What a part told those around it is told again as it is copied** (`gpui`). Some start afresh each frame and hear what is
    drawn in them: where a list's items stand, the words that can be selected. A kept part copied from the last frame (patch
    107) says nothing, and was taken for gone. What tells them says so by `Window::note`, and what hears empties its `Notes`:
    the copy tells it again, in its place among the rest, only where it was emptied since.
129. **Words that read from the right wrap, and stand where they are seen** (`gpui`, `gpui_renderer_wgpu`, `gpui-base`,
    and a field in `gpui_platform_apple`'s and `gpui_platform_windows`'s lines). A line was wrapped by walking its glyphs
    from the left, so one in Arabic or Hebrew never did. A line with such words now keeps its letters in the order they are
    read (`text_system/bidi.rs`): it is wrapped over them, each row is put in the order UAX #9 has it seen, and the rows
    stand one after another along the line as any other's do. The caret, a press, a selection (a stretch of it on each side
    of words that read the other way), a cut's "…" and a run's colours go by the same letters. A paragraph that starts with
    such a word starts at its right, and in a field Left goes on through it. A line with none is asked only whether it has
    any.
130. **Keys in a field as a browser has them** (`gpui-base`). Home and End, and what selects or deletes to a line's ends, go
    to the ends of the row the caret is on in a text field too, not in code alone, and stay there pressed again; a Mac's
    Control+A, E and K keep to the paragraph. Backspace takes a letter's last mark alone (an accent, a vowel sign, a
    point), and an emoji whole. A row ends where Chromium ends one, by its table rather than by UAX #14's: "a/b" and "a|b"
    are whole.
131. **What an input method gives up is taken away** (`gpui_platform_linux`). On X11, Escape while composing left the letters
    in the field, and a terminal lost the next Enter to them. An input method says it by ending its composing ("preedit
    done"), which wasn't heard; and ibus (1.5.29) says nothing at all, so an Escape it took while composing, with nothing
    heard from it by the key's release, is one that gave the letters up.
132. **A fallback font as a browser chooses and draws one** (`cosmic-text`, `gpui_renderer_wgpu`). Only a face at exactly the
    weight asked for was looked at in a script's own family, so Arabic at a title's weight fell to a monospaced font: the
    nearest is taken. It is drawn at that weight where it varies, or bolder and slanted as Skia draws a face with no bold
    or italic, where a fallback was drawn regular and upright. Words of two scripts are shaped apart: Hindi after a Latin
    word was shaped by Latin's rules, its vowel signs out of place. And an emoji's cluster (a flag, a keycap, what a
    variation selector asks for) is drawn in colour, whichever text font has its characters.
133. **A window is zoomed as a browser zooms a page** (`gpui`, `gpui-base`). Zoomed by its painting alone, a window was still
    asked for its size unzoomed: a layout for less room was never taken, a popover didn't know the window's edge, and the
    pointer was said in px its elements weren't laid out in. `Window::set_page_zoom` has the zoom in the window's scale
    factor, as Chromium's is: its size, the pointer, files dragged in and a scroll are in its own px, larger ones, and an
    input method's place in the screen's. A scrollbar is as thick on the screen however far it is zoomed, as Chromium's. And
    `Window::next_tab_stop_in` says where Tab would go in a part, for what gives it the focus without scrolling to it.
134. **What is zoomed is drawn on whole pixels** (`gpui`). A box under CSS's `zoom` is laid out at the size it is drawn, so
    Chromium puts its edges and its borders on whole pixels there; it was drawn between them, as what a transform scales
    is, its edges blurred. `PaintScale::zoomed` says which a scale is; what a transform draws in a zoom, or round one,
    is as it was.
135. **A word that breaks where its line ends counts whole in its min-content width** (`gpui`). CSS's `overflow-wrap:
    break-word` breaks a word too wide for its line as `anywhere` does, but what holds it is never narrower than its
    longest word: only `anywhere` counts a letter there. `OverflowWrap` gains `BreakWord`.
136. **What Tab reaches keeps clear of its scroller's `scroll-padding`** (`gpui`). What Tab reached was scrolled to the
    scroller's own edge, or its middle, so in a thread it stood under the fade at the top, and 15 px from where Chromium
    puts it. `Style` gains `scroll_padding`, and the box a stop is brought into view in is what that leaves, for one taller
    than it too.
137. **A picture of a window has what the scene moves where it is** (`gpui`). `Window::render_to_image` drew the last frame as
    it was painted, and one drawn and not presented yet, as a test driver's is, had all that loops at rest: a halo was a
    whole disc. It is posed by the app's clock, as for the screen.
138. **gpui-base's own tests hold on the patched crates** (`gpui-base`): they ran nowhere. A row's fill covers whole device
    pixels, a length is laid out in 64ths of one, a press on nothing that takes the focus lets go of it, a toast on its way
    stands between two pixels, and the text a menu's Delete is tried on ends with a line of its own.
139. **What is painted can have less of its colour** (`gpui`, `gpui_renderer_wgpu`, `gpui_renderer_d3d11`,
    `gpui_platform_apple`), as CSS's `filter: saturate()` and `grayscale()` (`Window::with_paint_saturation`). Fills,
    borders, glyphs and shadows are mixed with their grey as they are painted and pictures in the renderers, where
    `PolychromeSprite::grayscale` says how much. The mix is linear, so draining each thing drains the whole.
140. **Words that start from the right are set from there on Windows** (`gpui_platform_windows`). DirectWrite set every
    line from the left, so brackets round English in an Arabic or Hebrew sentence kept the shape they have among English,
    and stood the wrong way round once the line was put in the order it is seen (129). A line whose first letter reads
    from the right is set from there.
141. **A field shows its start again once it is left** (`gpui-base`). What was typed past a one-line field's end left it
    scrolled there after focus moved on, where Chromium puts it back at its start.
142. **A field's placeholder wraps by its words as drawn** (`gpui-base`), as the text typed over it does. It was wrapped by
    what its letters add up to, so a kerned one that fits its row broke a word early.
143. **A character no font of the words' has is drawn in Chromium's** (`cosmic-text`, `gpui_renderer_wgpu`). On Linux it was
    looked for in a list of families by its script, Noto's first, so Hebrew stood in another font than the web's wherever
    both were installed. Chromium takes the generic family the stack ends in (`sans-serif`, `monospace`), then its standard
    font, then the first font fontconfig has for the page's language, and so does this, read on a thread of its own.
145. **Words go on the clipboard as HTML beside their text** (`gpui`, and each `gpui_platform_*`). `ClipboardString` had
    text alone, so what was copied lost its bold, links, lists and tables where it was pasted. It may have HTML too, written
    as each system has it: `text/html` on X11 and Wayland, `public.html` on a Mac, and Windows' "HTML Format" with its head
    of offsets. It is only written: a paste into the app reads the text.
146. **Words are dragged in from another app, and Linux has its primary selection** (`gpui`, `gpui-base`, and each
     `gpui_platform_*`). Only files could be: X11 took a drag of words as one of no files, Wayland and Windows refused it,
     and macOS never asked to hear of it. `FileDropEvent::TextEntered` brings an `ExternalText`, a drag like any of GPUI's,
     in `on_drop` and `drag_over`: a link's address where it is a link. Of what is offered, files are taken before links, and
     links before words, whatever the order they are named in. A field of gpui-base's takes them where they are let go, a caret
     showing where (`App::active_drag_of`), as a paste does. On Linux and FreeBSD what is selected in a field, by the pointer
     or the keys, is the primary selection, but never a password's, and the middle button pastes it where it is pressed.
147. **On macOS a mark for the direction takes no room** (`gpui_platform_apple`). CoreText gives one its font lacks (U+200F,
    U+200E, U+061C, and those that embed, override and isolate) the room of a space, so a paragraph of Hebrew that begins
    with one stood 3.6 px in from its edge. That room is taken back from what follows, and the mark takes no letter spacing.
    The spaces that end a line read from its right hang before 0, though the line's width counts them: it starts at 0 with them.
148. **What the elements of a hidden view keep is held** (`gpui`). An element's state goes with the first frame it isn't in,
    so a screen left for another lost what was picked, unfolded and scrolled in it. `Kept::holding` keeps the states of a
    view's elements in a `HeldStates` while the view isn't drawn, and gives them back as it is, for as long as somebody has
    it. A state that acts as it is let go of, or for as long as it is asked for, is made with `Window::use_passing_state`
    and goes as ever: a tooltip's life is one, and what a test finds an element by (`gpui-component`, `gpui-base`).
    What a pointer does to an element that hasn't scrolled isn't held, nor where a transition was (`gpui-base`): most of a
    screen's states are those, and nothing of them is there once it is hidden.
149. **The Dock is heard whatever is open, and a window comes forward by a token given for it** (`gpui`,
    `gpui_platform_macos`, `gpui_platform_linux`). A press on the Dock's icon was passed on only with no window open, and
    AppKit counts a panel round the notch as one, so it opened nothing. And a notification's daemon or a launcher on Wayland
    gives a token with the click, by which alone another program's window may come forward: `Window::activate_window_with`
    takes it.
150. **Rich text is laid out as plain text is** (`gpui-base`). Its flow of text, code and pictures (`InlineFlow`) kept its own
    copy of a line's height and of where the letters stand in it, and counted the space at a line's end. It asks the text
    system for the height, stands its letters on whole device pixels, and lets that space hang past the width.
151. **What goes by a size only known as it is drawn is right in the frame that shows** (`gpui`). Patch 91 draws it by that
    size in the next frame, so what came on show stood for one frame as the window's own width would have it: a board with
    every lane open, a settings page in its wide layout. `Window::refresh_before_shown` has the parts that ask for it drawn
    anew at once, in the frame's place, as patch 107 does with a part that turns out to be under the pointer.
152. **A list knows how tall what it doesn't show is** (`gpui`). One it doesn't show is as tall as it was last measured, for
    its scrollbar too, and `remeasure_items` measures only what comes near the view: `ListState::measure_again` has the
    items it names laid out at the next layout, wherever they are, once. At another width, one not laid out yet stands as
    tall as it was at the last, not as tall as the items are on average.
153. **A line's "…" has no letter-spacing** (`gpui`). Chromium shapes the "…" of a line it cuts by the font alone; it was
    measured and drawn with the words' own spacing, so where that is negative a line kept a letter more than the web's.
154. **A list's row that comes to take more room is laid out with its list** (`gpui`). A part drawn alone is laid out in the
    room it has, and nothing around a list's row says what room that is: one that came to be taller or shorter left the
    rows under it where they were until something else drew the window. The layout says what room it takes now, and one
    that takes another is drawn with its list; one that takes what it did is drawn alone still.
156. **The system's box for a question is made apart from being shown** (`gpui_platform_macos`, `gpui_platform_windows`).
    What a Mac's alert and Windows' task dialog say, their words and buttons, is put together by a function of its own, so
    a test reads it with no box on the screen: on a Mac in a program of its own (`tests/question.rs`), as AppKit makes one
    on the main thread alone.
157. **What scrolls does by the middle button** (`gpui`), on Windows, as Chromium has it there alone
     (`App::set_middle_button_scrolls`). Pressed over a box with room to scroll, its content goes the way the pointer is from
     the press, at Chromium's speed for how far, until the next press, which presses nothing else, or Escape; let go further
     off than 15 px, it ends there. A press that something stops starts none. The cursor is the system's own for
     sizing up and down, or across: Chromium's, with a dot between its arrows, is a picture of its own.
158. **A grid item's baseline is where it is at its columns' width** (`taffy`). It was measured at its least width before
    any column was sized, and never again: a name that may break anywhere wrapped to a line a letter there, and what
    stood beside it by its baseline was set by the last of them.
159. **A Mac's pickers are sheets of the window they are asked from** (`gpui_platform_macos`), as Electron has them: the
     app's main window, where it has no sheet over it already, else by themselves as they were. What an alias stands for is
     picked, not the alias. `tests/panel.rs` holds the sheet, on a real window.
160. **A drag goes out of the app to others, on every system** (`gpui`, and each `gpui_platform_*`). X11 and Windows took none
     out, macOS and Wayland only files. `Window::drag_out` hands the system what would be copied
     (`ExternalDragPayload::Item`): a file, a web address as a link, words with their HTML. X11 is spoken to as XDND's
     source has it (`x11/drag_out.rs`), the window with the button down telling each it goes over; Windows drags with the
     shell's own object and loop. A payload an element already gave by `external_drag_payload` goes out there too.
161. **A fallback family named is drawn at its nearest weight** (`cosmic-text`, tested in `gpui_renderer_wgpu`). A family
    of the words' list with no face at exactly their weight was passed over for the font the system finds for the
    character: Inter's files at 500 and 600 drew no arrow among words at 550, and another font's stood there. Its nearest face is
    taken, as a browser takes it.
162. **Words are struck through where Chromium strikes them** (`gpui`). The line stood a pixel low. Its middle is two thirds
    of the font's ascent under the top of the words, its top rounded to a device pixel, and it is as many whole pixels
    thick as its thickness has.
163. **No line is drawn under a "…" or through it** (`gpui`). The "…" of a line cut short took the underline and the
    strike-through of the words before it, where Chromium draws neither.
164. **A monospaced font added later is known as one** (`cosmic-text`, tested in `gpui_renderer_wgpu`). Which fonts are was
    noted as the text system starts, before an app adds its own, so a "✖" the kit's mono lacks was drawn in a
    proportional font, and what follows it stood further right.
165. **What a paint paints is traced** (`gpui`). Between `Window::start_trace` and `end_trace`, the boxes painted with a fill, a
   border or a shadow, and each row of each line, where they were laid out, whatever mask or opacity kept them from
   showing: what the welcome's scenes are traced in pencil from, as the web's are from their elements' boxes.
166. **A path under a turn is clipped where it shows** (`gpui`). A quarter turn at paint time (patch 16) turns no
    path, but turned back the clip round what it does turn, and a path was cut by that: the countdown ring in a task's
    launch card, by the card's footer stood on its end. A path is cut by the clip as the window has it.
167. **An app goes on after a panic in its own code** (`gpui`, and the three platforms' main-thread tasks). A panic
    unwound through the platform's loop and ended the process. An app that says so (`App::carry_on_after_panics`) goes on:
    what an update hands out is put back as the panic passes, and it ends the window's update, the effect, the listener, the
    task or the platform's call it was in. A window that was being drawn is given up, and closes once the app was told. A
    panic while another unwinds, a stack overflow and an abort end the process still.
169. **What hangs under a line is drawn as the line goes off the top** (`gpui`). Whether a glyph is in sight was asked of
    its font's box laid from the top of the line, not round the glyph's baseline, so the feet of a line's letters went a
    few pixels before they left the window.
170. **A link dragged out is kept by its words, on Windows as a shortcut** (`gpui`, `gpui_platform_windows`,
    `gpui_platform_macos`). Explorer makes a file of a dragged link only where the drag offers one, named and with its
    contents, as Chromium's do: let go on the desktop or in a folder, one of ours made nothing. An address with a line's end
    in it is offered none. Finder kept one by its address, and names it now by the words it was shown with.
171. **A press by assistive technology is the one its part takes** (`gpui`). A screen reader's press on a part that takes
    the focus was Enter whatever it was, since patch 109. A radio, a checkbox and a switch take Space and no Enter, so
    nothing happened, and a field sent what it held. The first three are pressed by Space, and a field is given the focus
    alone, as Chromium does.
172. **A press goes to what is there as the pointer comes** (`gpui`). A press was heard by what the last frame drew, so one in
    the same frame as the pointer's coming missed a button its coming showed, and a tap, which brought no pointer before
    it, missed every one. What changed is drawn before a press is heard, as it is before a key, and a tap brings the
    pointer first, as a browser's does.
173. **A picture copied on Wayland is offered as one** (`gpui_platform_linux`). Whatever was copied was offered to other
    programs as words alone, so a picture, which has none, pasted as nothing.
174. **A screen on Wayland is as large as it is under a fractional scale** (`gpui_platform_linux`). A display's bounds were
    its pixels over its whole-number scale, which 1.25 is rounded up from: they are asked of the compositor (xdg-output).
175. **A keyboard with no keymap ends no app on Wayland** (`gpui_platform_linux`). A compositor may give a keyboard with no
    keymap, as one a program makes until it presses something, and its modifiers and keys unwrapped one. They are passed
    by, and a keymap that can't be read leaves the one before.
176. **A wrong word is marked as Chromium marks it** (`gpui`, `gpui_renderer_wgpu`, `gpui_renderer_d3d11`,
    `gpui_platform_apple`). GPUI's wave is nine pixels long and hangs from the font's descent.
    `UnderlineStyle::spelling_mark` is Chromium's: six pixels long, begun at its top, and as far under the baseline as
    Chromium puts it at each scale, the same under text of any size.
177. **What a picture may do is what it is in a browser** (`gpui`). An SVG drawn as a picture shows the pictures written in it
    alone: usvg read a file by the path an `<image>` named, whoever wrote it, and waited on a pipe for ever. A picture that
    says it is larger than 1 GB decoded, one in an SVG and a GIF's frame among them, can't be drawn: its buffer was made by
    its header's word, which ended the app. An SVG packed with gzip is unpacked only where what it makes can be held.
178. **A window on Wayland has its own icon** (`gpui_platform_linux`). GPUI gave a window's icon to X11 alone. A desktop that
    takes one on Wayland (xdg-toplevel-icon, as KDE's does) is given it, as Chromium gives its own: without it, an AppImage,
    which no desktop entry stands for, shows none.
179. **A box scrolls to what a box inside it shows past its own edges** (`taffy`). Patch 85's scroll range counted a
    box's children alone, so what overflowed a box inside one, visibly, couldn't be scrolled to: a column wider than
    its side. As CSS's scrollable overflow has it, that counts too; what a box clips still doesn't.
180. **An input marks its wrong words as Chromium does** (`gpui-base`). With patch 176's mark, where they had an editor's
    diagnostic.
181. **What is kept goes where it is scrolled to** (`gpui`, `gpui-base`). A kept part (patch 107) that moved was drawn
    again in every frame of a scroll, a tall row whole. One that says it travels (`Kept::travels`) is put there from the
    last frame: what it painted, its hitboxes and its tab stops, by whole device pixels, cut where its scroller now cuts it
    (`PaintOperation::Cut`); it is painted up to 600 px past that, to have what comes into sight. The closures of its
    elements hold where they were drawn, so it is drawn where it is before anything but the wheel is heard
    (`Window::settle`), and once it has rested for 80 ms. It isn't put but drawn there with a button down, with something
    over the window, by part of a pixel, with a blur, a path or an animation in it, read whole, or where an
    element says its look or what it tells goes by where it stands (`Window::stands_here`). What is in sight is asked of
    `Window::shown_mask`.
182. **What is live is said to be, and what can be pressed is out of reach behind a dialog** (`gpui`). A status and an alert
    are live by their role, as ARIA has it, where AccessKit reads out only what a node says is live. Behind a modal
    dialog what is live still speaks (patch 109), and what holds it was kept with it: a Copy button, for the region in it
    that says it copied, could still be reached and pressed. What is live in what can be pressed is read alone.
    What had the focus in the dialog gone, the focus is said to be on the dialog, not on the window.
183. **What has the focus in a window nothing was pressed in shows it** (`gpui`). What takes the focus by itself as a window
    opens, as the button a question starts on, matches `:focus-visible` in a page until a pointer is pressed in it. A press puts
    that away only as it gives something the focus itself, as Chromium's does: one whose default is prevented, or on what has
    the focus already, keeps it, so a list opened by a press after typing gives the focus back to a button that shows it.
184. **A frame draws what it changed of the last** (`gpui`, `gpui_renderer_wgpu`), where the processor draws: with a
    graphics card it is drawn whole as ever. The window is cut into squares of 64 device px (`gpui::Squares`), all that is
    drawn in one is folded into a number in the order it is drawn, and those whose number is another are drawn again over
    the frame kept, which is then copied to the window. What an opaque box hides doesn't count. Where much changed, what
    scrolled is looked for: how far most of it went, and in what it is cut to; that is moved in the frame kept
    (`gpui::Moved`), and what doesn't fit is drawn. So no one that paints says what they changed. A blur or a surface in
    the scene, another size or almost all of the window changing draws all; a group that fades as one is drawn again whole;
    a picture the atlas has put where another was is known by its upload. Frames are presented
    from a thread of their own there, and what one took is freed before the next is submitted, as Mesa's software driver has
    both wait for the drawing. They go
    without waiting for the screen's beat, at once where the window can, which takes a picture less than `Mailbox`; a
    device made after one is lost has the way the window asked for, not the lost one's. Telling what changed is itself done
    every frame: the bytes are read in four chains at once, a path's shape once for all the frames that share it, and what
    scrolled is looked for in room that is kept; and a scene put together again takes what nothing is around as it is.
    `GPUI_KEEP_FRAME` says `1` or `0` over the adapter, and `GPUI_CHECK_KEPT_FRAME=<file>` has the headless renderer draw every frame both ways and write whether
    they are the same, to the pixel: `GPUI_CHECK_KEPT_FRAME=out.log althar-gallery capture …` does that over the stories.
185. **An old software Vulkan comes after OpenGL** (`gpui_renderer_wgpu`). Mesa's Vulkan on the processor before 25, as
    Ubuntu 22.04 and Debian 12 have it, opens a window and shows nothing in it, while the same Mesa's OpenGL draws it whole.
186. **What a transform moves is scrolled to where it is shown** (`taffy`, `gpui`). Patch 179 counted a box where it is laid
    out. A conversation's wide picture begins at the middle of its column and is moved back by half of itself, so the
    conversation scrolled sideways and kept the room of a scrollbar at its foot, where its last line was cut. A style says
    how far its transform moves it at rest (`Style::moved`), and what holds it scrolls by that. The room it takes in the
    flow of what scrolls it itself stays, with the space after it, as Chromium keeps it.
188. **X11 shows a frame while more is still being heard** (`gpui_platform_linux`). What the X server sends is heard until nothing
    more waits, and only then has the timer frames come from its turn. Each key draws a frame before the next is heard, so
    where that takes as long as the next key takes to come, as in a comment on a change of thousands of lines, nothing showed
    until the typing stopped. A window that has shown nothing for 50 ms has its frame before the next is heard, if one waits.
189. **A window whose GPU doesn't come back is drawn by software** (`gpui_renderer_wgpu`). Once a device was lost, only another
    GPU was taken for it, looked for each frame for as long as it took: a computer whose GPU is gone (an external one
    unplugged, a driver that stays down), or that never had one, showed its last frame for good. Software is taken after ten
    tries, or at once where it was software that drew, as Chromium goes over to it.
190. **A window on X11 follows the desktop's scale as it changes** (`gpui_platform_linux`). A desktop's text size and scale come
    by `Xft.dpi`, which was read once, as the app started. The root window's resources are listened to, and each window is
    drawn at the new scale where it is, as Chromium draws its own. The least a window may be was said in pixels of scale 1, too.
191. **Work asked for as Windows ends the process is let be** (`gpui_platform_windows`). A value a thread keeps for itself is
    dropped as the process ends, and may ask for work or a timer as it goes. The thread pool raises an exception at that
    (0xC000000D), by which an app that quit as it was asked to had crashed: Windows reported it, and Althar's next launch
    said so.
192. **What the app gives the focus can be scrolled to** (`gpui`). A browser scrolls to what a page focuses itself, and only
    what Tab reached was (`Window::reveal_focus`).
193. **A list scrolls by whole pixels** (`gpui`). Its rows were painted at the fraction of a pixel its scroll stood at, where
    every other box is offset by whole ones and Chromium keeps any scroll to the display's pixels: each row's words and
    lines were snapped on their own from there, and half of them stood a pixel off. The rows are painted from the scroll
    rounded to a device pixel; the scroll itself keeps its fraction, so a slow one adds up.
194. **A line keeps the foot of its letters on a dense display on Linux** (`gpui`). Over a scale of 1, Chromium gives a font
    whose descent is rounded down a pixel of its ascent (`SimpleFontData`), as it places glyphs between pixels there. A line
    at many sizes stood a pixel lower than its, and a row of two sizes on one baseline was a pixel taller. The app says where
    it is so (`gpui::keep_descenders`), which the gallery's captures, set as headless Chromium sets them, don't. What
    is kept of a painted line for a test says its baseline by the display's pixels, as it is drawn.
195. **Letters are set apart by clusters, and not where they join** (`cosmic-text`, `gpui`, `gpui_platform_apple`,
    `gpui_platform_windows`). Letter-spacing was added after each glyph on Linux, so that an accent or a Thai vowel was
    pushed off its letter; it is added once a cluster, after its last glyph, as the other two systems already had it. On all
    three none is set between letters of a script whose letters join (Arabic, Syriac and nine more), nor beside the figures
    and the points among them, but after a space, as a browser sets it (CSS Text, "cursive scripts": `letters_join`).
196. **A face with no bold is thickened as much as Chromium does** (`gpui_renderer_wgpu`). Its outline grew by a 24th to a
    32nd of the size on each side, twice Skia's, and up and to the right alone: it grows by half that on either side.
197. **A sign with a skin tone is one emoji** (`gpui_renderer_wgpu`). ✍🏾 was a sign, as ✍ is by itself, and a box.
198. **A field's tabs stop every eight spaces** (`gpui-base`). They stopped every two, which an editor of code indents by; a
    browser's field has `tab-size: 8` (`tab_stops`).
199. **A line breaks where Chromium's ICU breaks it** (`gpui`). By Unicode 17's rules, `line-break: normal`: Japanese before a
    small kana and before `ー`, Chinese around its quotes and Hebrew after its hyphens. And between the words of Thai, Lao,
    Khmer and Burmese, where the app says how to find them (`find_words_with`): GPUI has no list of their words.
200. **What a frame does after it is drawn goes by what changed** (`gpui`). Four things were done in every frame for all that
    is in the window. A scene in which something stacks out of the order it was painted in, or a group has one thing over
    another, was put together as it was painted and then again: after a frame that had to be, the next keeps only its
    operations until it is finished (`Scene::put_together_once`). It was put together in new room each time, and is now in
    what the last one left. Every entity read was told off and told again, and every element's state was moved from one
    frame's table to the next's: now only those that came or went are.
202. **A font is set at the size Chromium cuts it to** (`gpui`, `gpui_renderer_wgpu`). Blink keeps its fonts by hundredths of
    a device pixel, cut and cut again (`FontDescription::EffectiveFontSize`, `FontCacheKey::PrecisionMultiplier`), and on
    Linux Skia cuts to the 64ths of one that a font is scaled by. A window's text system asks for that size of all it sets
    and measures, `ch` too (`PlatformTextSystem::scaled_font_size`). At a scale between whole ones a line was up to 0.2%
    wider than its, so it wrapped elsewhere. Read from Chromium on Linux at every hundredth from 8 to 40px; Windows and
    macOS have the cut to hundredths, which is Blink's own, and it is not measured there.
203. **Scrollbars and a growing field are measured in the display's whole pixels** (`gpui`, `gpui-base`). A scrollbar's
    thickness and how far in its thumb is are rounded to them, as Chromium's theme has them: 10px are 13 of them at a
    scale of 1.25, which moved what was centred beside one. A field that grows can be held at a browser's `scrollHeight`,
    no more than some height, as a page's script holds one (`grow_by_scroll_height`). And a box can be drawn from the whole
    pixel its corner is nearest, though nothing scales it, as Chromium draws one under `will-change: transform`
    (`Window::with_paint_on_pixel`): a square of 12.5 pixels is 13 wherever it stands, not 12 at every other place.
204. **A line a LayoutUnit over its room is whole, and a flex share is rounded** (`gpui`, `taffy`). Chromium wraps and cuts a
    line where it is more than a 64th of a device pixel over the width it has (`LineBreaker::AvailableWidthToFit`); GPUI's
    text did a 2048th over. And a flexed item's share of the free space is rounded to a LayoutUnit there
    (`LayoutUnit::FromFloatRound`), where it was truncated here (patch 6): a title beside words that give way first lost
    its last letter to "…" though it fitted.
205. **A window resized draws what goes by its size** (`gpui`, `gpui-base`). A new size drew the whole window anew. A kept part
    now says it went by the window's size, or by where the window is, as it says what else it asked (`Window::viewport_size`,
    `bounds`), and one that didn't is copied where it stands; `viewport_size_unasked` is for what says so itself. What is
    around a part can end elsewhere, as the box that scrolls it does: it stands where all that comes near it of that cut,
    square and round, is the same. The check for what is stale compares each thing drawn by its cut as far as that reaches it.
206. **What the window takes for a moment goes back to the system** (`gpui_renderer_wgpu`). A fade or a blur takes textures of
    the window's size, which, let go of, stood in blocks of up to 64 MB among what stays: their pages were kept until
    Althar quit. Blocks are 4 MB, the least wgpu makes, and go back whole; the glyphs' first texture is made with the atlas;
    and what draws a blur goes once none has shown for ten seconds. The launch had cost 5.1 MB for good, and costs 2.1.
207. **An emoji is as faint as its text** (`gpui`). Its colours are its own, but Chromium draws it by its text's alpha; GPUI drew
    it whole. In the composer, whose field goes clear under the words being heard, an emoji after the caret stayed under them.
208. **A key takes as long as its letter takes to show, on a Mac too** (`gpui`). AppKit gives a field its letter once the key's
    own event is over, so `Window::on_took` said each letter had shown at once, and the log of slow presses never had one. A
    key that leaves nothing to draw is said a turn of the main thread later, by when its letter has asked for its frame.
209. **A row that wraps is no wider than what there is** (`taffy`). Patch 33 had a row sized to its content take what there
    is; one that wraps still took its longest line, though a line's one item may be wider than that. New project's column
    was pushed out of its page by a repository's long name.
210. **A keycap and a sign with a skin tone are one emoji on Windows too** (`gpui`, `gpui_platform_windows`,
    `gpui_renderer_wgpu`). 1️⃣ was the words' own 1 in an empty box, and ✍🏾 a hand and a swatch: DirectWrite took each
    character from the first font that has it. What Linux draws as one emoji (patches 132 and 197) is asked of Segoe UI
    Emoji there, by the same rule, now `gpui::emoji_clusters`.
212. **Each element of one id is told of the pointer by itself** (`gpui`). What an element was last told of the pointer is
   kept by its id, and two of one id in a frame shared it: with the pointer over one, each frame found that wrong for one
   of them and told it (`on_hover`), which drew the next, a core at work for as long as the pointer stayed. Each has its
   own now, by the order they are painted in, as a browser's `:hover` is the element's and not its name's. Its test
   (`elements::div`) puts the pointer on one, the other and neither, and draws on: each hears of it once. What else is kept
   by an id, such as the focus and a press, two still share.
213. **A Mac's window is created where it opens** (`gpui_platform_macos`). Its top edge was given as its bottom one, and put right a
    moment later. But AppKit puts a window back where it was created whenever a screen comes or goes, so there it went up under
    the menu bar, wherever the person had it.
214. **An edit of a text's events is found by its place** (`markdown`). Each change to what was read was looked for among all
    those before it, so a text took time growing with its square: a megabyte of code four seconds, fifty thousand lines over
    an underline five, on the window's thread. A map says where each is. What is read is the same.
215. **A double-click is told by when it was made** (`gpui_platform_linux`, `gpui_platform_windows`). X11, Wayland and Windows
     counted a second press by when the window came to hear it, so a long frame between two quick clicks lost a double-click,
     and two slow ones heard together made one. They go by the time the system gave each; AppKit counts by itself.
216. **An element painted twice is one tab stop** (`gpui`). A screen going away is painted under the one it becomes, and what
    both hold was in the tab order twice, under one handle: Tab came round some of the window's stops for ever and never to
    the rest, and in a dialog, which looks for its own until it is back at the first it saw, the window froze (New project,
    Althar settings, Shift-Tab). Each handle is a stop once, where it was painted last.
217. **A press that asks twice draws what it changed** (`gpui`). `Window::refresh` has drawn again what read the entities
   its handler updated, and the whole window where nothing says what did. A handler that asks twice with nothing updated
   between, as one that shuts a menu whose shutting shuts another, found nothing the second time and had all of it drawn:
   on a full board 227 parts and 110 ms for a menu, where 12 and 20 do. Having told once in a handler, an empty list says
   nothing more changed; one that never told anything still has the window drawn whole. What asks for a frame as it is
   drawn over the window (a popover's content) has the part that put it there drawn, not all, and a focus that moved as a
   frame was drawn has drawn what asked where it is (`Window::draw_what_changed`). A handler that tells of one change and
   then asks for another nothing sees, as a `Cell`, has to update an entity or ask for all (`refresh_whole`).
   What a handler puts off, and each that waits for the next frame, begins as a handler of its own, and has told nothing yet.
218. **A sign drawn before its letters is where they start, on a Mac too** (`gpui`, `gpui_platform_apple`). CoreText names the
    vowel sign of क्षि by its own place and draws it first, so words selected from their line's left edge were copied
    without its letters. Each glyph of what reads from the left is now at no later a place than those drawn after it, as
    HarfBuzz has it.
219. **What goes as it is no longer painted leaves its drawing, fading** (`gpui`). A modal's place stops drawing it to close
    it, and then nothing of it was left to draw: it vanished at once, unless its place went on drawing it as it went, which
    most didn't. What a `leaving` element paints is marked in the scene, and the frame without the mark keeps what the last
    one painted there and draws that, fading, under what is over it. It answers nothing, and a frame it fades in draws no
    element anew. One that comes takes its place, and one that goes at the very instant it came, which no one saw, leaves
    nothing.
220. **What is under a group that fades is seen through what it holds** (`gpui`). A renderer that keeps its last frame (184)
    draws again the squares whose drawing changed, and what is under an opaque box is left out, as hidden. In a group that
    fades as one it shows through all of it, so a change there was never drawn. An opaque box hides nothing in one.
221. **A window that can't be drawn from its first frame is given up too** (`gpui`). A window is drawn once as it opens,
    outside the update that hears of a panic. One there ended the opening: what opened it waited for ever, and an app that
    goes on after panics was never told. It is caught as any other is: the app is told, the window closes, and what opened
    it goes on.
222. **A long line of figures costs its length to shape** (`cosmic-text`). The letter-spacing after a figure goes by the script
    of the letter before it (patch 195), looked for back to the start of the line, for each figure in it: the first field of
    several lines an app draws finds its font's widths by a line of thousands of one, and took 300 ms, between the press that
    opened it and its frame. A line of ASCII alone has no letters that join, and isn't looked through.
223. **A blurred box costs a kept frame its box, not the window** (`gpui`, `gpui_renderer_wgpu`). A frame with a backdrop
    blur in it was drawn whole where a software renderer keeps its last (184), so a card on frosted ground had the window
    drawn again for each frame it came in by. A blur shows what is under its own box alone: that is drawn again, whole, where
    anything in it changed, and what is opaque over it hides no change under it.
224. **What a key pressed shows before what it asked for is drawn** (`gpui`). A key let go of before the frame its press asked
    for has the window drawn, to be heard by what is there now. That frame wasn't shown, and where it asked for another as
    it was drawn, the other was drawn in its place: text made larger showed after two drawings of the window, now and then.
    It is shown first, and no other is drawn for the next key let go of.
225. **What draws a blur is kept for a minute** (`gpui_renderer_wgpu`), rather than ten seconds: some 2 MB, where making it
    again costs the frame that needs it some 70 ms.
226. **A letter the words' font lacks is drawn on Windows and a Mac in Chromium's face** (`gpui_platform_windows`,
    `gpui_platform_apple`, `gpui`). Windows' was the stack's or DirectWrite's own fallback, so Japanese and Thai stood
    narrower than the web's and a title was cut elsewhere: it is chosen as Chromium 152 does (`chromium_fallback.rs`), by
    the stack, the standard font, the letter's script, then those with the most letters, a cluster whole. A Mac's is asked
    again at the words' weight, set apart by the font's own `trak`, and an emoji is of the display's whole pixels: a line is
     laid out for its window's scale (`layout_line_at`).
227. **A cut word ends in a letter as wide as it is alone** (`gpui`). A word too long for its line is cut between its letters,
     and the last was measured as kerned to the one it is cut from, so it could be cut a letter later than Chromium cuts it,
     which shapes the end of such a line again. The kit's own paragraphs do the same (`kit/src/text/inline.rs`), and both are
     held to Chromium's fixtures.
228. **A part's letters are given as one shape** (`gpui`). `Window::paint_letters` paints a part as ever and says how much of
    each pixel its letters cover, which GPUI kept to itself, for what draws them another way than each by itself: a blur
    spreads a word's letters into one another, and the kit makes one of the shape (`foundations/blurred.rs`, Home's ideas as
    they change). It is made where it is asked for, and costs nothing elsewhere. `Window::paint_faded` paints as faint as is
    said, as an element's own opacity does.
229. **A Mac's letters are as heavy as their outlines** (`gpui_platform_apple`). CoreGraphics smooths letters unless it is told
    not to, and GPUI had it thicken them by their colour, so ours stood 14% heavier than Electron's in black and up to a
    quarter in grey. Chromium draws text set `antialiased`, as all of Althar's is, with neither, and so do we now, whatever
    `AppleFontSmoothing` says. A letter is rasterized once for all its colours.
230. **A pop-up stays where it was put on a Mac, over the menu bar too** (`gpui_platform_macos`). AppKit puts a window with a
    title back under the menu bar each time it is put in front, and a pop-up has one that isn't seen, so the island round a
    notch dropped under the bar once it had hidden and shown again. `constrainFrameRect:toScreen:` answers a pop-up's own place.
    One with no shadow, as the island, has no title at all, whose light line showed along its top.
231. **A page is read whole only by what reads the whole** (`gpui`, `accesskit_macos`, `gpui_platform_macos`,
    `gpui_platform_windows`). A Mac's accessibility tree is activated by the first of any program to ask what has the focus
    (dictation, a launcher, a window manager), Windows' by an input method, and from then on every list drew all its rows
    and nothing travelled as it scrolled (patch 181), for good. `PlatformWindow::a11y_reader` says who reads it: the page is
    drawn whole (`Window::is_read_whole`) only for VoiceOver, Switch Control, or what sets `AXEnhancedUserInterface` or
    `AXManualAccessibility` on the app, as Chromium and Electron hear them; on Windows for Narrator, or what says to the
    system that it is a screen reader. It is asked after once a second while a tree is given, so one started later is
    noticed. Any other program is given the tree of what is drawn, under which what scrolls travels, its places told as it
    rests; and one no one asks for in half a minute is let go of, until the next to ask. Linux, where AT-SPI says itself
    when something listens, reads the whole as before.
232. **Frames leave the main queue its turn on a Mac** (`gpui_platform_apple`, `gpui_platform_macos`). AppKit's run loop
    looks at the display link before the main queue each time it goes round. Where frames took as long as the display shows
    one, the link had always fired again, and nothing GPUI had been given ran while they followed each other: for a second
    after a scroll, through which GPUI shows the last frame again to keep the display's rate and each waits for a drawable,
    the window stood still. A frame that finds the main queue where the last one left it now goes to its end, but where the
    queue doesn't run at all, as under a panel one of its own runs. `tests/turns.rs` has a window whose every frame is slow
    and a task that must come to its turn.
233. **The last frame isn't shown again to a display that has all it can show** (`gpui`). For a second after input the last
    frame is shown again on each tick, to keep a display's rate from falling. Where showing it waits for the display to be
    done with an earlier one, its rate is kept already, and the wait held up the frame wanted next: with patch 232 a board
    under the wheel drew two frames in three on a Mac. Such a tick is let go by, and the one after it shows again.
234. **An element's path is the one it was the last time it was drawn** (`gpui`). Each element with an id copied the ids of
    all it is in as it was laid out, placed and painted, a tenth of a frame on a board. A `GlobalElementId` is its own id and
    the path it is beneath, found again by its hash; its ids as a list are made where something asks for them.
235. **Parts out of sight keep their old size while what they are in is sized** (`gpui`). A window sized over a board, or the
    edge beside it dragged, drew every row of every lane anew at each width, most out of sight (177 to 192 ms between frames
    on a full board with no graphics card). A part kept from frame to frame (patch 181) that is laid out otherwise than it was
    drawn, and shows neither where it was nor where it goes, stays as it was drawn, moved; it is drawn at its new size as it
    comes into sight, before a press is heard, or six a frame once sizing rests. A page read whole is drawn whole as before.
236. **A window says what each frame showed, and when** (`gpui`, and each system's `gpui_platform_…`). A count of frames can't
    say whether what moves is seen to move evenly: that goes by the moment each is seen at, and the moment what is in it was
    drawn for. `RequestFrameOptions::shows` is when the display shows what is asked for: by the display link's target on a
    Mac, the compositor's last blank on Windows, the refresh timer on X11. `Window::on_shown` hears of each frame when it was
    begun, handed over and to be seen, the time its motion was drawn at, and how far what was scrolled had gone;
    `Window::take_shown` is when a Mac says it was seen indeed. `conformance/budget/judder.ts` reads them.
237. **What moves is drawn for when the display shows it** (`gpui`). A motion read the clock as it was drawn: later or earlier in
    the frame by how late its tick came and how much was drawn before it, so each step was longer or shorter than the time it
    was seen for. While a frame is made, `BackgroundExecutor::now` is, on that thread, the moment the display shows it, as
    Chromium times all of a frame alike; where a platform only calls for frames, as Wayland's, by the beat its calls come at.
    Between two frames it is never before the last one's. `clock_now` stays the time itself, for what waits for a rest.
238. **A trackpad's scroll is moved with the display** (`gpui`, `gpui_platform_macos`, `gpui_platform_linux`). Its deltas were
    added as they were heard, two in one frame and none in the next. They are held for the frame (`gpui/src/resample.rs`),
    which goes to where the fingers were at one moment, 8 ms before the display's beat, between what the pad said around it
    or a little on from the last. It goes as far in all as the pad said, and a press is heard after all of it. Chromium
    does so for a touchscreen alone (`ScrollPredictor`), so this is more than Electron's. Only what says when it was felt
    (`ScrollEvent::felt`) is held: a Mac's trackpad and Wayland's, not a wheel's notches nor X11's.
239. **A display of 120 Hz is asked for all of its frames, and a wait is told by how long it shows one** (`gpui`,
    `gpui_platform_apple`, `gpui_platform_macos`). The display link says it wants all that a display of more than 60 Hz can
    show (`preferredFrameRateRange`), which one whose rate varies may otherwise not give to what moves with no hand on it;
    it still stops where nothing moves. Patch 233's wait of four ms, half a frame at 120 Hz, is a quarter of one at any rate.
240. **A frame's phases say which parts were drawn anew, and why** (`gpui`). With `GPUI_MEASUREMENTS=1` a frame said how many of its
    parts were. Each is named by its id and the one it is in, with why it wasn't taken from the last frame: another key, what is
    around it, what it reads or asks of the window, that it was notified, or that it moved. Beside them, how
    long each step took that isn't the elements' own: the scene put in order, what is kept carried over, the frame handed over.
    Written nowhere else.
241. **What moves once is moved by the scene** (`gpui`). A menu, a popover or a dialog that opens or shuts, and a CSS animation that
    runs once, asked for a frame each time, and each laid out and painted the part of the window it is on: 6 to 12 ms a frame. Now
    `LoopMotion::once` and `Window::paint_moving` paint it once as it ends up, and the scene scales, moves and fades it before each
    frame shows, as patch 43's loops are: as one, whatever in it is over another, for what is under it is kept and laid back by as
    much as it is to be faded. `Window::prepaint_moving` has what is hit in it hit where it shows; a press in it has it drawn anew
    from there on (`is_settled`), as what hears a press may ask where things were drawn. Its view is told as it is over, and
    draws it as it rests. What can't be moved so (a path, a native view) is said, and fades alone until its view draws it anew.
    `leaving` parts (patch 219) are faded so too with `by_scene`, and go from where the scene showed them (`moved_by`), under what
    is over them from their first frame on.
242. **What a box holds goes with it as it scrolls** (`gpui`). A box that scrolls has the part it is in drawn anew for each frame of
    that: the board's four lanes were asked for, compared and laid out as one lane went by, 3 to 8 ms a frame. With `slides`, what
    it holds is a stretch of the last frame, as a part that travels is (patch 107's kept parts), put where it is scrolled to by
    whole device pixels, and only its scrollbars are drawn. It is drawn 2,000 px past what shows of it, a quarter of a second
    after it first is, and again where it is once it rests or anything but the wheel is heard; a move of the pointer waits until
    then, what it is over lit meanwhile. What remembers where it stood, as a list whose items slide to a new order, asks how far
    it has gone since (`stands_in`). What keeps to a place in the
    window as it scrolls, as a sticky head, says where that is (`prepaint_stuck`) and is put there; or says only that it does
    (`sticks_here`), and all of it is then drawn anew for each frame. What loops, a path, a spinner and a group that fades can be
    put elsewhere too. And the wheel over a box at its end, or with nothing to scroll, draws nothing: a board as wide as its
    lanes was drawn for every turn of it. And a part drawn alone in one that has to be drawn anew after all, for what holds
    that moved, keeps the layout nodes it is taken with: they were freed with the rest and given to something else in the next frame,
    which then painted a text never measured and ended the app.
243. **What a wheel takes by fast isn't lit as it passes** (`gpui`). Each row a list took by under a pointer was lit and put out
    again, a frame at a time as that eased: most of what a frame of a board's scroll cost. Faster than 250 px a second, nothing in
    what travels or slides is under the pointer as it is drawn: what was lit goes out, and once it is slower than 150, or rests,
    what the pointer is over is lit. Chromium lights each in its next frame, which costs its scroll nothing. The wheel and a press
    are heard where they were.
244. **What comes under the pointer is lit in the next frame** (`gpui`). A frame whose copied parts turned out to be pointed at, or
    no longer to be, was thrown away and drawn a second time in its place: the finder's first, a page's first, and each in which a
    row came under the pointer. It is shown now, and the next draws those parts alone, as Chromium has `:hover` after what is
    under a still pointer changed. A part painted through something else is still drawn anew at once.
245. **What doesn't fade is moved by the scene in a layer too** (`gpui`). In a layer nothing fades as one, so the scene moved
    nothing once there (`paint_moving`): a board's card that slides over the others is painted in one. It is moved now where its
    motion only moves it.
246. **What a round corner cuts is moved under it** (`gpui`). A box that scrolls wasn't drawn ahead, nor moved, where a round
    corner around it cut some of it: the file tree, in a dialog, was drawn again for each frame of its scroll. What is cut as it
    is drawn is cut by those corners too now, which stay where they are as it goes. A test holds each step of a scroll to what is
    drawn anew there.
247. **A hitbox for a test that needs one** (`gpui`, `gpui-base`). `Hitbox::placeholder`, for tests alone: a hitbox knows what the
    scene moves it with since patch 241, which nothing outside `gpui` can say, so `gpui-base`'s tests can't write one out.
248. **What is over the window is painted in the words it is laid out in** (`gpui`). A dialog, a menu and what else is put over the
    window were painted with no text style set, though laid out with the one around them. A list in one, drawn alone in that style,
    seemed to be painted otherwise each time it scrolled, and was drawn a second and a third time for the frame.
249. **What is out of sight isn't drawn as its layout moves it** (`gpui`). As a lane of a board folds, or a card goes to one that
    wasn't there, the lanes beside it move, and each row in them was drawn again for each frame, the most of them out of sight.
    Moved by their layout or by a motion of their list, those are now as they were drawn until they come into sight or all of it
    rests, as when a window is sized (`hides_at`): in a box that is drawn ahead of its scroll too, which
    is drawn anew as a scroll would bring one into sight that is as large as it no longer is. What travels is drawn ahead yet: it scrolls by its layout.
250. **What a box holds is drawn ahead once nothing moves** (`gpui`). It was a quarter of a second after it was first drawn, in
    the midst of a dialog that opens: 40 rows of it in one frame. That, and what was left as it was out of sight, wait for what
    the scene moves once to end.
251. **What moves once can ease its letters' ink** (`gpui`). `LoopMotion::inked`: the scene colours the letters painted in it, and
    the lines under them, at each share of its way, each from another ink to its own, as CSS eases a `color` from one all of them
    have. A diff's code fades its colours in so: every line of it that showed was built again for each frame of that.
252. **What only fades can hold a shape** (`gpui`). The scene moved nothing with a path in it, so a dialog with a scrollbar whose
    ends have arrows, as on Linux, was drawn again for each frame it opened in. A path is as opaque as the rest of what fades and
    doesn't move; what moves or grows with one in it is still drawn anew.
253. **A small round box is painted whole** (`gpui`). One with round corners is painted as its middle and four parts round it. Each
    part of one that a loop moves counts as over the others, so one that fades as it grows had what is under it kept and laid back,
    two passes of the graphics card each: a grid of 179 squares coming in, as a project's settings start with, was 358 passes a
    frame. One whose middle is less than 16 pixels by 16 is painted whole.
254. **What waits for nothing to move waits for a view's motions too** (`gpui`). What patch 250 has wait saw only what the scene moves:
    a view that moves something itself, asking for each next frame, had a board's rows all drawn ahead in one frame of a tab's
    slide. It waits for those too, a second at the most, as some have no end. `Window::once_still` has an app's own work wait
    the same way.
255. **What a press starts begins as its first frame shows** (`gpui`). A page's first frame takes as long as several, and what moved
    in it was that much further on in the next: a page came in with its first steps never seen. After a press or a key, the time
    that what moves reads (`BackgroundExecutor::now`) starts as the next frame shows, late as that may be, and goes on as time
    does from there, as a browser starts an animation once it can show it. It is the display's again once nothing moves, or is
    made up for by a twentieth where something always does. What stalls on its way isn't waited for, and neither a scroll nor a
    timer goes by it.
256. **What comes as something moves once can wait for its end** (`gpui`). `Window::once_moved` runs something as what the scene
    moves once ends, and says whether anything does: a diff that arrives as its dialog opens takes three or four of that
    opening's frames to draw.
257. **A view is told once of what ends one after another** (`gpui`). What moves once tells its view as it ends, to be drawn as it
    rests. Of several as long as each other that start one after another, it hears once the last is over, a quarter of a second
    after the first at most: squares that come in by their columns had their page drawn again for each frame of 200 ms.
258. **What waits for a motion's end begins as it first shows** (`gpui`). What patch 256 runs as a motion ends starts by the clock of
    patch 255, as what a press starts does: a diff's lines lost as much of their fade as their first frame took to draw.
259. **What goes along as the window is sized is moved as it is** (`gpui`). In a window that is sized, a row as large as it was, in a
    list drawn ahead of a scroll, is moved as it was drawn, as a scroll moves it, and drawn where it is once that rests or before
    a pointer or a key is heard: a dialog's list of files was built again in every frame. Not one a round corner comes near.
260. **A part that is sized is drawn again of what it was built of** (`gpui`, `gpui-base`). As the window's edge or what divides it is
    dragged, a part is laid out otherwise in each frame, and was built anew for that, which took more than half of the frame.
    Its elements are now held from the first of those frames, in an arena of their own, and only laid out, prepainted and
    painted in the next: `Element::again` readies one for that, and says whether it can be, which an element that gives away
    what it was made with as it is drawn can't (`canvas`; `canvas_again` can). One of them that can't has its part built
    anew, as has whatever it reads that says it changed: a container's query where its width crosses it. Nothing is held once
    what is sized rests: each part is built once more, a few a frame. What an element hears is shared with the frame, not
    given to it.
261. **What is scrolled past what was drawn of it has the rest moved as it is** (`gpui`). What a box holds is drawn 2,000 px past
    what shows of it, and is drawn again there as a wheel goes past that: of its rows, those that showed before are now moved as
    patch 259 moves them, where they were built again. None is that was laid out otherwise since it was drawn, out of sight: the
    window being sized showed one as wide as it had been. Nor one the end of what is drawn ahead cuts, which was drawn a
    second time in the same frame.
262. **A part that is sized is drawn again around one in it that changes** (`gpui`). Of patch 260's, one that held a part drawn alone
    was built anew with it: a conversation in each step of a sizing, for its composer, whose field says each time that it is laid out
    otherwise. The one drawn alone takes its place in the other as that is prepainted.

263. **What waits for the window to be still waits for what comes as a motion ends** (`gpui`). `Window::once_still` could run in the
    moment between the end of a motion and the first frame of what `once_moved` held for it, which moves as it comes in: the
    rows still to come of the files of a change were drawn in the midst of its lines' colours coming in. And a screen can tell whether the
    person pressed since it last asked (`presses`), and whether what they pressed is yet to show (`press_is_to_show`), for
    what it holds while something moves never to hold up a press.

264. **Whether a window is being drawn can be asked** (`gpui`, `is_drawing`), by what has no window at hand. What a view asks as it is drawn and
    that says something changed has it drawn again, and asked again, without end: the tests and the specs' build find it by this.

265. **What is far from sight in a row drawn again as it scrolls goes along** (`gpui`). A tall row that is drawn again while it scrolls,
    as the turn an agent is at work in, has the parts in it that travel put where they come to be. One was drawn anew all the same
    where what it is cut by had moved, and far from that it was cut by nothing in two ways that were told apart: all of a turn's
    messages out of sight were drawn again with it.
266. **What is in a row goes along as that comes to be drawn ahead** (`gpui`). A part that travels is drawn past what shows of it as it starts to
    move, itself or with the row it is in, whichever is drawn again then; as the other was in the next frame, each part in
    it was drawn again. It goes along between the two, but as what travelled is drawn where it is.
267. **What comes to the end of what is drawn ahead is drawn whole, once** (`gpui`). In a row drawn again as it scrolls, the parts at either end of
    what is drawn ahead were cut otherwise in each frame, and drawn again in each. One that comes in is drawn whole, unless it is
    taller than that reach, and one that goes out stays as it was drawn.

268. **What travelled is drawn where it is a few parts at a time** (`gpui`). Once what scrolled rests, each part put where it wasn't drawn is drawn
    there: all of them in one frame, which was long, and held up what moved by then. Two are in each frame now, and all of them at once
    still before anything but the wheel is heard.
269. **Boxes can be put on pixels from a corner of their own** (`gpui`, `Window::with_paint_from`). A box's edges are rounded to
   the window's pixels, wherever its words stand. What is drawn larger or smaller and moved, as the cards of a graph, had its
   boxes rounded apart from its words, half a pixel either way and another way from one place to the next, and a card drawn alone
   another way again than with the rest. Chromium draws such a thing on a layer of its own and rounds on that. What is said to be
   painted from a corner has its boxes, and its lines' tops, rounded from there; a part kept in it remembers the corner it was
   drawn from, and is drawn alone from the same.

270. **A row's free space is given out to the last 64th** (`taffy`). Each item's share was rounded by itself (patch 204), so a row's
    came to a 64th or two more or less than there was. Chromium goes from the last item to the first and gives each its share of
    what the ones after it left, rounded, so they come to just what there is: of 400 rows, growing and shrinking, each
    item is as wide as in Chromium.

271. **A transition kept by its owner can be stood by** (`gpui-base`, `TransitionState::fork`): a copy with a clock of its own, to go
    back to where what it was sent toward turns out to be elsewhere, once the frame is laid out.
272. **What went before it was seen can be asked of** (`gpui`, `test-support` only, `Window::leaves_unseen`). A modal opened and closed in
    one frame leaves nothing here; a page fades a copy nobody sees, which Storybook waits for before it puts the focus down.
273. **Who has a frame drawn again and again is said** (`gpui`, `test-support` only). A frame asked for again as it is laid out is
    drawn up to five times before it is shown. Where the fifth still asks, every frame of the window costs five: who asked is
    written to its errors, once each, and the specs' driver fails the spec by it.

274. **What is compared of two frames is what shows and what a key can come to** (`gpui`, tests alone). `stale_in_frame` took two things
    that looked the same for different where their numbers in the order weren't, which only what overlaps is told by; told the tree keys go by
    by nodes that say nothing, as those of rows drawn past what shows; and named, for one thing missing, what stood in its place in
    the list. It pairs each thing with the same one of the other frame, and compares what is over what.

275. **A part drawn alone that asks for a frame has what it is in drawn too** (`gpui`). `refresh` asked for as a part is drawn has that
    part and all it is in drawn anew in the next frame. Of one drawn alone, in parts kept around it, only the part itself was
    known: what it had told them as it was drawn, as a step's card that has the focus moves its graph, stayed as it was until
    something else drew them. And `refresh_before_shown` had the whole window drawn again for it. Each part knows what it was last
    drawn in, and just those are. Nor is a scaled box painted that has no colour, which was there in one frame and not in
    another. In the specs' build, a frame drawn again in its place says so beside the frame's phases, and who asked.
276. **A corner far from a part has it drawn no more than it was** (`gpui`). A part in a box that scrolls, in round corners, was drawn anew
    as any of those corners moved, however far from it; and once drawn for that, in every frame after until all it is painted by was as it
    was, which it isn't for as long as a window is sized. Each row beside a diff was drawn twice at each size. It is told by the corners that
    come near it, as by the box that cuts it, and so is whether it stays.

277. **Views whose letters come to their ink in one frame are told one in a frame** (`gpui`). What the scene eases once has its view
    drawn again as it ends, to be at rest. Lines of a diff come to their colours together, and every strip of it was drawn again
    in the one frame after. They are as they were painted to end, so each view's turn comes a frame after another's.

278. **What opens, and what a box then draws ahead, keeps what of it was drawn** (`gpui`). A dialog that opened by the scene had every
    part in it drawn again as that ended, for being moved by nothing any more; and a box that scrolls had all its rows drawn
    again once nothing moved, for being drawn past what shows of it from then on. All of it stood where it was. What a motion
    that has come to rest holds is copied out of it, and a row that was in sight whole goes on from there as it was drawn.

279. **How far a motion reaches is known by the ends of its way** (`gpui`). Where something the scene moves is among the rest goes by all it
    passes over, worked out for each thing in it from every one of the 65 steps its way is kept in, in each frame: a quarter of
    the time a frame was drawn in, where a page or a dialog came in. What one curve eases, moved, scaled or both, is furthest at
    the two ends of that, and those alone are gone by; what turns, or goes round, still goes by every step.

### What the patches don't do yet

- **DirectWrite varies a font on `wght` alone**: patch 27 draws the weight asked for; a font's other axes (`opsz`,
  `wdth`, `slnt`) stay at the matched instance's.
- **CoreText is checked by CI alone**: patch 17 is built and tested on macOS runners, not by eye on a Mac.
- **A Windows window's shadow goes with its frame**: patch 29 turns off the window manager's drawing of the whole
  non-client area, so the frame's border and Windows 11's rounded corners go with the shadow. A window drawn without
  DirectComposition (`GPUI_DISABLE_DIRECT_COMPOSITION`) that lets the pointer through is unconfirmed.
- `line-height: normal` is the first font's: Chromium makes a line as tall as the tallest of the fonts it used, a
  fallback's too.
- Layout and snapping follow a Chromium that zooms by the device scale, as on a real display: in device pixels.
  Under an emulated device scale (Playwright's `deviceScaleFactor`) Chromium lays out and snaps in CSS pixels, so
  a capture at 2x made that way differs from GPUI's by fractions of a pixel; Chromium run with
  `--force-device-scale-factor` doesn't.
- Centred and right-aligned lines still count the spaces that hang at their end.
- A line clamp still cuts with GPUI's per-character truncation of a wrapped line, not with the shaped line's.
- Each letter-spacing is a font of its own to the text system, so a glyph drawn at several spacings is rasterised
  once for each.
- Under a paint scale, canvas paths and underline exclusions aren't scaled.
- A corner that is a share of its box is a circle's: a share of the box's shorter side. Of a square box that is
  CSS's percentage; of another, CSS draws an ellipse's corner, which a quad can't.
- Under a paint turn, hitboxes aren't turned, so what is turned should hear no pointer (the kit prepaints it under
  an empty content mask); canvas paths and surfaces aren't turned, and an emoji or an image keeps its own way up
  in its turned box. Lines that go left to right (`vertical-lr`) have no turn of their own.
- The test platform rasterises no glyphs, so `painted_glyph_bounds` is empty there and no test reads it yet: the
  turn of a glyph's sprite is checked by eye, on a real renderer.

## What is pruned

Every crate loses what crates.io adds (`.cargo-ok`, `.cargo_vcs_info.json`, `Cargo.toml.orig`, `Cargo.lock`) and
upstream's own tooling (`.github`, `.gitignore`, `.gitattributes`), which nothing here reads. Beyond that:

- `gpui`: its `examples/`, which include Zed's fonts from outside the crate and so never built from it, but for the
  one picture a unit test reads (`examples/image/exif-orientation-rotate-180.jpg`).
- `cosmic-text`: its fonts, screenshots, sample texts, tests, benches and scripts (4.5 MB, kept with Git LFS
  upstream). Its tests read them; the patch to it is run by GPUI's tests and the type sheet.

A target whose file is pruned leaves the manifest too. Nothing else is: gpui-base and gpui-component are their
sources, a few small test fixtures among them.

## Changing a patch

`vendor.py` makes this folder from the published crates (Cargo's cache, else crates.io, checked against each
`.crate`'s checksum) and `patches/`:

```sh
python3 apps/native/vendor/vendor.py --git /tmp/vendored   # the published trees as one commit, then a commit per patch
# change a crate in /tmp/vendored and commit, or amend the patch's commit; empty patches/, then
git -C /tmp/vendored format-patch -N --zero-commit --no-signature -o "$PWD/apps/native/vendor/patches" ':/As published'
python3 apps/native/vendor/vendor.py                       # writes the trees here again
python3 apps/native/vendor/vendor.py --check               # fails where the trees here differ from it
```

Moving the pin is the same, with the new versions and checksums in `vendor.py`. The first build after a change to
GPUI rebuilds everything that uses it, several minutes.

GPUI's own tests, Taffy's, and on Linux its text system's run on the vendored crates by `python3 apps/native/vendor/tests/run.py`, which puts them
in a workspace of their own with the two fonts of Zed's that they read (`tests/fonts`, under the SIL Open Font License,
in nothing that ships); `run.py gpui kept::` runs some of one's. CI runs both on Linux. A patch that changes what one of
them asserts changes the test with it.
