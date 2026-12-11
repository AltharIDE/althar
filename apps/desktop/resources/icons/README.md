# App icons

The icons a person can give Althar in Settings, as the main process puts them on the Dock and Settings shows them. Each is an SVG drawn from the mark's geometry (the Logo in `@althar/ui`) on Apple's 1024 icon grid, and a 512 PNG made from it, since the Dock takes no SVG.

The drawings come from the icon exploration in the designs repository (`althar-icons/icons.js`). Change them there, export both files again, and keep the names: `src/main/system/appIcon.ts` and `src/renderer/shared/window/appIcons.ts` list them.

Christmas's six are all knitted: First snow and Silent night, Jumper and Fireside, each light then dark, then Cranberry and Spruce, Jumper in red and in green. Jumper and Fireside come from the project's `christmas-icon` canvas, exported as SVG with its drawing code and rasterised in Chromium. The other four are drawn with the same knit, a stitch for each cell of a 41 by 49 grid with the mark's cells in cream, by the Christmas icons lab (`apps/desktop/lab/christmasIcons`, taken out once they were exported; its last state is commit 864796db6, where `exportIcons.mjs` writes them here). Settings offers the six until 15 January 2027, and from then the Dock shows Cobalt for any of them (`src/main/system/appIcons.ts`). Gingerbread and Cocoa, offered by 0.12.0, are gone: a profile that kept either shows Cobalt.

The packaged app's own icon, the one Finder and the Dock show while it isn't running, is `../icon.icns`: Cobalt, at every size macOS asks for.
