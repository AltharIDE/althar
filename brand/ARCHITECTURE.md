# @althar/brand — Architecture

Althar's brand assets as files, and the code that draws them. The repository's [ARCHITECTURE.md](../ARCHITECTURE.md) sets the general engineering target.

- **Owner:** Repository maintainers
- **Consumers:** People: marketing, the site, and anyone who needs a mark or an image. No package imports it.
- **Dependency direction:** depends on nothing else in the repository. It reads other packages' files only in its tests, to check them against its own, and when it exports, to copy the app icons and to take the launch's light for the wallpapers.

## What it holds

`src/` has no entry at its root: the scripts run it, and its code is in four folders by what it does, as `structure.js` says them ([How the code is laid out](../docs/decisions/foundations.md#how-the-code-is-laid-out)). A folder reads only those above it in the table.

| Path | What it does |
| --- | --- |
| `src/drawing/` | What every asset is drawn with: the mark's drawing, once, on its 24 grid (`geometry.ts`); the colours, as the interface defines them (`palette.ts`); SVG's document and numbers (`svg.ts`); Inter's outlines (`fonts.ts`) |
| `src/assets/` | Each kind of asset, as a function from a style to SVG: `mark.ts`, `lockup.ts`, `avatar.ts`, `emoji.ts` |
| `src/pack/` | Every file the pack writes, and the PNGs to make from them, drawing nothing to disk (`catalog.ts`); writing files and rasterising SVG, the only module that touches the disk (`files.ts`); a `.ico` round a PNG (`ico.ts`) |
| `src/pages/` | What the browser-drawn assets are, and at what size (`banners.ts`, `wallpapers.ts`, `screenshots.ts`, `reels.ts`, `drawings.ts`); what the wallpaper is drawn from: the launch's light and dots, taken from the UI package, and a fingerprint of them and the page (`aurora.ts`) |
| `banners/printed.html` | The printed look, drawn on canvases at any size it is asked for |
| `wallpapers/aurora.html` | The launch's light with the mark set above it, drawn at any size, light or dark; `drawn-from.json` beside it records what the export drew from |
| `scripts/` | `export`, `banners`, `wallpapers`, `screenshots`, `reels`, `drawings` and `sealGlyphs`: what runs the above |
| `export/` | What was drawn, committed |

## Principles

- **Drawn, not exported.** Every asset comes from code, so a change to the mark or a colour reaches all of them in one run, and a reviewer can read what changed.
- **One mark.** The geometry lives in `src/drawing/geometry.ts`. The copies the other packages have to keep (a component, a favicon, a card) are held to it by tests; the banner page takes it from the script that opens it instead of keeping a copy.
- **The app's own, not a redraw.** The app icons are copied from the desktop app's resources, and a test fails if the copy differs. The wallpapers are drawn from the launch's own light and dots, which the export script imports from the UI package and hands to the page.
- **Text is outlined.** A lockup's name is turned to paths from Inter itself, so the file looks the same wherever it opens and needs no font.
- **The export is checked in and checked.** `export/` is the product, so a test reads it back against the code.
- **Not the interface's glyphs, project marks or other companies' marks.** The UI icon set is a third party's (Iconoir, MIT), project marks belong to the app, and the agents' and trackers' marks are trademarks; none is part of the pack.

## Checks

- `bun run check`: format, type-aware lint and type checks.
- `bun run test`: a few tests, each guarding something that would otherwise go wrong silently: the mark's copies elsewhere in the repository, the colours, the app icons and `export/` against the code; the wallpapers against the launch's light and dots; what a browser draws, in `export/` at the size it is drawn and in the README's tables at that size; the catalog's names and the PNGs it makes, written into a folder of the test's own; the mark's bounds, which the lockups and avatars are placed by; the wordmark against the browser's metrics; the avatars' circle-safe margin; the `.ico` header.
- `bun run test:coverage`: the same with the repository's gate, 90% of lines and branches, on `src/`. The scripts drive a browser and the disk, and are exercised by running them.

## Gaps

- **Everything provisional.** The mark, the avatars' grounds and the banners' arrangements follow the identity as it stands, and change with it.
- **No animation.** The launch animation and the site's motion are not exported as video, and the wallpapers are still.
- **No dynamic wallpaper.** macOS can switch a wallpaper with its appearance from one HEIC file; the light and dark ones are separate files for now.
- **No installer art.** A DMG background, the Developer ID and notarised build wait for the packaged app.
- **Screenshots are by hand.** `export:screenshots` takes them; nothing checks they are current.
