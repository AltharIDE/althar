/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds. src/ has no entry: the scripts in scripts/ run it, and no package
 * imports it (ARCHITECTURE.md, "What it holds").
 */
export const structure = {
  root: 'brand/src',
  file: 'brand/structure.js',
  entries: [],
  folders: [
    {
      path: 'drawing',
      purpose: "What every asset is drawn with: the mark's geometry, the colours, SVG's document and numbers, Inter's outlines",
    },
    { path: 'assets', purpose: 'Each kind of asset as a function from a style to SVG: the mark, the lockups, the avatars, the emoji' },
    { path: 'pack', purpose: 'Every file the pack writes, writing them and rasterising SVG, and a .ico round a PNG' },
    {
      path: 'pages',
      purpose: 'What a browser draws and at what size: banners, wallpapers and the light they are drawn from, screenshots, reels, drawings',
    },
  ],
}
