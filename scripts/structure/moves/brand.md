# @althar/brand after the move

The brand pack's code in four folders, by what it does: what every asset is drawn with, the assets drawn as SVG, the pack written to `export/`, and the pages a browser draws. `src/` has no entry: the scripts in `scripts/` run it, and no package imports it. Both tests stay at the root of `tests/`: each reads several folders at once.

19 files move: the 18 under `src/` and one script.

## Folders

| Folder | What it holds |
| --- | --- |
| `src/drawing/` | What every asset is drawn with: the mark's geometry on its 24 grid (`geometry.ts`), the colours (`palette.ts`), SVG's document and numbers (`svg.ts`), and Inter's outlines (`fonts.ts`, with `wawoff2.d.ts`) |
| `src/assets/` | Each kind of asset as a function from a style to SVG: the mark (`mark.ts`), the lockups (`lockup.ts`), the avatars (`avatar.ts`), the emoji (`emoji.ts`) |
| `src/pack/` | Every file the pack writes and the PNGs made from them (`catalog.ts`), writing them and rasterising SVG (`files.ts`, the only module that touches the disk), and a `.ico` round a PNG (`ico.ts`) |
| `src/pages/` | What a browser draws, and at what size: the banners (`banners.ts`), the wallpapers (`wallpapers.ts`) and the launch's light they are drawn from (`aurora.ts`), screenshots (`screenshots.ts`), reels (`reels.ts`) and the landing page's drawings (`drawings.ts`) |

`assets` reads `drawing`; `pack` reads `assets` and `drawing`; `pages` reads `drawing` (`aurora.ts` the palette). No folder reads one above it.

## Renames

| Before | After |
| --- | --- |
| `scripts/seal-glyphs.ts` | `scripts/sealGlyphs.ts` (kebab-case `.ts`) |

## Judgment calls

- **`ico.ts` is in `pack/`**: it draws nothing, it wraps a PNG the pack made in the header a favicon needs.
- **`palette.ts` and `fonts.ts` are in `drawing/`**, under the assets, since every asset and the wallpaper's page read the colours, and the lockups the font.
- **Tests stay where they are.** `drawing.test.ts` reads the geometry, the assets and the `.ico`; `drift.test.ts` the palette, the catalog and the wallpaper's light, against the other packages' copies.

## Checks

Every file placed once, no two at one place, no folder over 20, names as the rule says, no cycle between folders.

## Paths named elsewhere

- `package.json`'s `seal-glyphs` script runs `scripts/seal-glyphs.ts`.
- `aurora.ts` finds `../wallpapers/` and `files.ts` `../export` from their own place (`import.meta.dirname`); from a folder they are `../../`.
- ARCHITECTURE.md's table names each module by its path; the README names the scripts.
