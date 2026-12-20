# Native: the wave-0 gates

> **Temporary**, beside [the plan](../plans/native.md). Each gate is a spike that could change the plan; this file
> says what each found, how it was run, and what the plan does about it. Delete it with the plan.

| Gate | Verdict | Changes to the plan |
|---|---|---|
| The tray and the global shortcut on Linux | **Passes** | None |
| Text metrics, letter-spacing, variable weights | **Passes on Linux**, with a patch to GPUI; macOS and Windows designed, not run | Ship the fonts as the desktop's subsets, not whole TTFs; letter-spacing inherits in px |
| A uniform scale at paint time | **Passes on Linux**, with a patch to GPUI | None |
| Web content: CEF drawn into a GPUI window | Running | |
| Memory on a real Mac and Windows | Needs GitHub's macOS and Windows runners | |
| Input methods and screen readers through AccessKit | Needs a person at each platform | |
| The runtime's native addons on the shipped Node | Running, with the runtime's native host | |

## The tray and the global shortcut on Linux

Electron shows Althar's tray on Linux only where a StatusNotifierWatcher is registered (KDE, or GNOME with an
extension), and registers one global shortcut, Ctrl+Shift+Escape, which stops computer use. The worry was that
`tray-icon` needs GTK's loop on Linux, which GPUI doesn't run.

Neither needs GTK. `ksni` 0.3 (Unlicense) serves the tray as a StatusNotifierItem with its menu over D-Bus on a
thread of its own, through `zbus`, with no C library; `global-hotkey` 0.11 (Apache-2.0 or MIT) grabs the key on X11 on
a thread of its own. Both only send events, which the app's loop takes.

Run on a private session bus and an Xvfb display, with a minimal watcher standing in for the desktop's
(`/home/user/tray-spike` at the time: `run.sh`):

- the item registered with the watcher 4–7 ms after it was asked;
- its title read back as "Althar", and its menu as Open, "2 waiting" (after the count changed while it ran), Quit;
- `Activate`, a click on Open, Ctrl+Shift+Escape pressed with `xdotool`, and a click on Quit each reached the app's
  loop, in order, and Quit ended it.

What remains for wave 4, not for the gate: whether the watcher exists is asked as Electron asks it
(`IsStatusNotifierHostRegistered`); the mark's light or dark variant follows the panel; on Wayland the shortcut goes
through the GlobalShortcuts portal (`ashpd`), which Electron's doesn't do either today; macOS and Windows use
`tray-icon` and `global-hotkey`, which need no GTK there.

## Text metrics, letter-spacing and variable weights

The kit sets every line in Inter or JetBrains Mono at one of 212 (family, size, weight, letter-spacing, features)
combinations, read from its 1,874 rules. A sheet of 858 lines (four per combination: Latin with figures and
punctuation, figures alone, a line mixing accents and emoji, and one cut with "…") was laid out by Chromium 158
headless, by Electron 44 under Xvfb (the same to the hundredth), and by GPUI 0.3.0 headless, each line's width and
baseline compared.

As published, GPUI is far off:

- **No letter-spacing.** The kit's `−0.005em` on `.ch-root` is −0.065 px inherited by everything at every size
  (CSS resolves an em where it is declared), so a 62-character body line is 4 px too wide; display headings at
  −0.02 to −0.045em are up to 118 px too wide, mono labels at +0.06 to +0.1em up to 161 px too narrow.
- **No variable weights on Linux.** Every weight drew at the font's default, 400: heavier text too light and too
  narrow.
- **Baselines** up to 1.41 px off: GPUI rounds a line's height and centres with unrounded metrics; Chromium keeps
  the line box in 1/64 px and places the baseline at `round(ascent) + floor((LH − round(ascent) − round(descent)) / 2)`
  (checked on all 858 lines).
- **Kerning across spaces is lost**: cosmic-text shapes word by word.

A patch of 10 files (+345 −43; `gpui`, `gpui_renderer_wgpu`, and 28 lines of `cosmic-text`) adds a letter-spacing to
the text style (an em resolved where declared and inherited as px), shapes and rasterises each weight at its exact
axis value, lays out lines and baselines as Chromium does, cuts with "…" as Chromium does, and shapes a span whole.
After it:

| Readable lines (8 px and up), 822 | Published | Patched |
|---|---|---|
| Widest width difference | 187.21 px | **0.15 px** |
| Mean width difference | 10.92 px | 0.019 px |
| Lines more than 0.5 px off | 769 | **0** |
| Widest baseline difference | 1.41 px | **0.00 px** |
| "…" cut after the same character | 80 of 203 | 199 of 203 |

Every weight of both families is within 0.000 px per character. What's left: where the "…" sits once cut (GPUI
shapes it with the last letter, Chromium apart; up to 2.8 px on 78 lines, about 20 lines of code), and four cuts
within 0.05 px of the boundary.

Two findings change the plan:

- **The kit's `cv05`, `cv11` and `ss03` do nothing today.** The fontsource subsets the desktop ships don't carry
  them, and turning them off in Chromium changes no width. The native app ships the same subsets (decompressed to
  TTF, renamed to the @font-face names, with both OFL texts); whole Inter TTFs would change letterforms the person
  sees now.
- **macOS and Windows need their own text patches**, designed from GPUI's source and not yet run: CoreText needs
  spacing added per glyph after shaping and a `CTFont` per weight with `kCTFontVariationAttribute`; DirectWrite
  needs `SetCharacterSpacing` per run and `SetFontAxisValues` for weights between named instances (it snaps 450 to
  400 today). The sheet harness reruns on each.

## A uniform scale at paint time

Overlays grow from 0.96 and buttons press to 0.97, with CSS transforms; GPUI has none. A patch of 4 files (+283 −21)
adds `scaled(child, scale).origin(…)`: the child lays out unscaled, as under a CSS transform, and is painted through a
map that scales quads, radii, borders, shadows, underlines, images and masks about the origin; glyphs keep the
unscaled layout and are rasterised at the scaled size, quantised to a quarter pixel, so text stays crisp and never
reflows mid-motion. Hit-testing unmaps the pointer, and a cached view is keyed by its scale.

A rounded, bordered, shadowed card with a picture and text, against Chromium's `transform: scale(s)` about its
centre, at 0.96, 0.97, 0.98, 0.99 and 0.995: the card's edges found from the pixels equal Chromium's in every frame,
at 1x and 2x, and the mean difference (1.07–1.42 of 255) is the two engines' difference at rest (1.11–1.25), so
the scale adds none.

Left for the kit: canvas paths and underline exclusions aren't scaled; handlers that read raw bounds or turn the
pointer into a text index must unmap it; no rotation (the spinners draw paths); no group opacity.

The patches are kept as commits on a vendored GPUI (`[patch.crates-io]` for `gpui`, `gpui_renderer_wgpu` and
`cosmic-text`), each to be offered upstream. `Font` and `Hitbox` gain public fields, which breaks struct literals in
gpui-base (6) and gpui-component (2): they are patched with them.
