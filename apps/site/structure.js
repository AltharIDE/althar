/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'apps/site/src',
  file: 'apps/site/structure.js',
  entries: [
    { path: 'main.tsx', purpose: "The page's entry: hydrates a prerendered page, or renders one in development" },
    { path: 'entryServer.tsx', purpose: "The prerender's entry: what scripts/prerender.ts renders each page with" },
  ],
  folders: [
    {
      path: 'app',
      purpose: 'The site as one app: which page each path shows, loading the heavy ones only on theirs, and the values the build defines',
    },
    { path: 'home', purpose: 'The developer page: its first screen, the systems it runs on, the product shown, and the story' },
    { path: 'changelog', purpose: "The changelog page and its takes, with the highlights the desktop's news reads" },
    { path: 'docs', purpose: 'The docs, a page at each address under /docs, with their blocks, drawings and pictures' },
    { path: 'enterprise', purpose: 'The earlier enterprise page: its 3D site and its body' },
    { path: 'thesis', purpose: "The thesis, compiled from THESIS.md into the site's own elements" },
    { path: 'shifts', purpose: 'The shifts page, and the ordering and grouping both pages use' },
    { path: 'wallpaper', purpose: 'The wallpaper page: Aurora in light and dark, with its files to download' },
    { path: 'officeHours', purpose: 'The office hours page' },
    { path: 'pair', purpose: 'The page a pairing link opens' },
    { path: 'privacy', purpose: 'The privacy page' },
    { path: 'notfound', purpose: "The page for a path that isn't there" },
    {
      path: 'compare',
      purpose: 'A prototype: four ways to set Althar beside another tool, and the bar that swaps them; in development only',
    },
    {
      path: 'posts',
      purpose:
        'A prototype: a guide drawn from Markdown, as the many posts that set Althar among other tools would be; in development only',
    },
    { path: 'og', purpose: 'The link-preview cards, drawn as the first screen opens' },
    { path: 'shared', purpose: "What the pages share: the nav, the bar, the close, the agents' marks, the footer and the night" },
    { path: 'content', purpose: "What the site says: each page's copy, the agents, the shifts, the pages' titles, and the facts" },
    {
      path: 'lib',
      purpose:
        "Motion, what is on screen, the browser's hooks, each page's meta and structured data, the crawl files, and the download link",
    },
    { path: 'styles', purpose: 'The CSS every page starts from' },
  ],
}
