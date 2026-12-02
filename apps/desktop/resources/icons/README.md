# App icons

The icons a person can give Althar in Settings, as the main process puts them on the Dock and Settings shows them. Each is an SVG drawn from the mark's geometry (the Logo in `@althar/ui`) on Apple's 1024 icon grid, and a 512 PNG made from it, since the Dock takes no SVG.

The drawings come from the icon exploration in the designs repository (`althar-icons/icons.js`). Change them there, export both files again, and keep the names: `src/main/system/appIcon.ts` and `src/renderer/shared/window/appIcons.ts` list them.

Christmas's six (First snow and Silent night, Jumper and Fireside, Gingerbread and Cocoa, each light then dark) come from the project's `christmas-icon` canvas, exported as SVG with its drawing code and rasterised in Chromium. Settings offers them until 15 January 2027, and from then the Dock shows Cobalt for any of them (`src/main/system/appIcons.ts`).

The packaged app's own icon, the one Finder and the Dock show while it isn't running, is `../icon.icns`: Cobalt, at every size macOS asks for.
