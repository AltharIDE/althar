# Christmas icons lab

Directions for the Christmas app icons Settings offers until 15 January (main ships six: First snow, Silent night, Jumper, Fireside, Gingerbread, Cocoa). Jumper is the one to keep and the bar for the rest; First snow's idea is kept and drawn again; the set gains red and green takes. Nothing here is wired into the app: the icons are drawn in the browser, and Settings offers them only in this lab's frames.

```sh
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/christmasIcons/vite.config.ts
# http://localhost:6241 (kept as the project's run "Christmas icons lab")
```

Keys, and the bar along the foot: `0` today's six, `A` Knitted, `B` Handmade, `C` Glass and light, `D` a pick; `[` and `]` the direction before and after. Keys work inside the Settings frames too. The address keeps the direction: `?look=b`.

For each direction the page shows its icons large with what each is, in a Dock on a light desk and a dark one, at 128, 64, 48, 32 and 16, and in the app's own Settings › Appearance, light and dark: the desktop app's window, whole, on the tests' made-up data (`settings.tsx`), with the direction's set in the picker and its Dock preview. Two seams in `vite.config.ts` make that so: Settings offers the direction's set in place of main's six (`settingsIcons.ts`), and the main process's list of icons takes its ids, so a chosen one shows in the Dock rather than Cobalt.

## The directions

Every direction keeps Jumper and Fireside as main ships them, and adds a First snow and a Silent night, and a red and a green take.

- **A · Knitted**: one drawer of jumpers, all on Jumper's needles (`draw/knit.ts`, `draw/knits.ts`). First snow is snow falling on Jumper's cobalt and lying along its hem; Silent night the same on midnight blue, with a gold star over the tip; Cranberry is Jumper in red, with green rules and snowflakes; Spruce is Jumper in green, with red rules and trees.
- **B · Handmade**: a craft each. First snow in cut paper (`draw/paper.ts`): the mark standing whole in a snowy valley, snow on its peak, pines on the hills, paper flakes falling, each layer throwing its shadow; Silent night the same at night, a lamp lit in the bore. Sampler (`draw/stitch.ts`): the mark cross-stitched in red on aida, a green border and two small trees, a gold French knot for the point. Evergreen (`draw/felt.ts`): the mark cut from cream felt, sewn on green with red running stitch, a red button for the point, hung from a ribbon.
- **C · Glass and light** (`draw/glass.ts`): a snow globe on a red base, the mark standing in cobalt water, and the same at night; a red glass bauble with the mark painted on, on green velvet; Tannenbaum, the mark as a tree strung with lights, a star on its tip and a red bauble in its bore.
- **D · A pick**: the jumpers in all three colours, and First snow and Silent night in cut paper.

## How they're drawn

As the six were (the project's `christmas-icon` canvas): SVG on Apple's 1024 grid, on the tile, light, rim and shadow of the icons Settings offers (`draw/tile.ts`), the mark from its own geometry, then rasterised in Chromium (`draw/picture.ts`). Each icon is one function returning its SVG; `draw/catalog.ts` names them. Shipping one means exporting its SVG and a 512 PNG into `resources/icons` and `brand/export/app-icon`, as the README there says.

`sheet.html?icons=jumper,sampler&size=240` draws any of them on a plain sheet. `look.mjs` and `shoot.mjs` take pictures of the lab headless, into `shots/` (not kept).
