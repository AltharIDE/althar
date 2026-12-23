/*
 * Each page's title, description and preview image. The build writes them
 * into the page's own HTML (scripts/prerender.ts), and the page sets its title
 * as it opens, so the tab is right in development too.
 */

export interface PageMeta {
  path: string
  /** Its short name, as breadcrumbs and llms.txt list it. */
  name: string
  title: string
  /** At most 160 characters: what search results and link previews show. */
  description: string
  /** The link-preview image, 1200×630, from public/og/: drawn from src/og/ by `bun run og`, or the wallpaper's own. */
  image: string
  /** False keeps the page out of search, the sitemap and llms.txt. */
  index: boolean
  /** What link previews call it: an article reads as one. A website by default. */
  type?: 'website' | 'article'
}

export const PAGE_META = {
  '/': {
    path: '/',
    name: 'Althar',
    title: 'Althar · an open-source IDE for building with AI agents',
    description:
      'An open-source IDE for building with AI agents. It runs the ones you already pay for, and keeps going whatever the labs change.',
    image: '/og/home.jpg',
    index: true,
  },
  '/shifts': {
    path: '/shifts',
    name: 'Shifts',
    title: 'Shifts · Althar',
    description:
      'New models, limits, owners, terms and security incidents for people who code with agents, since August 2026. Each one dated, with its source.',
    image: '/og/shifts.jpg',
    index: true,
  },
  '/changelog': {
    path: '/changelog',
    name: 'Changelog',
    title: 'Changelog · Althar',
    description: 'What changed in Althar, release by release since the first, and what’s next.',
    image: '/og/changelog.jpg',
    index: true,
  },
  '/thesis': {
    path: '/thesis',
    name: 'The Fourth Age of Software Engineering',
    title: 'The Fourth Age of Software Engineering · Althar',
    description: 'The hypothesis Althar comes out of: how software engineering changes once coding agents are abundant.',
    image: '/og/thesis.jpg',
    index: true,
    type: 'article',
  },
  '/wallpaper': {
    path: '/wallpaper',
    name: 'Wallpaper',
    title: 'Wallpaper · Althar',
    description: 'Aurora, the light Althar opens in, as a wallpaper: light and dark, for a Mac, a larger display and a phone.',
    image: '/og/wallpaper.png',
    index: true,
  },
  '/docs': {
    path: '/docs',
    name: 'Docs',
    title: 'Install Althar · Althar docs',
    description: 'Install Althar on macOS, Windows or Linux, from a download or with Homebrew, and what its first screen does.',
    image: '/og/home.jpg',
    index: true,
  },
  '/docs/agents': {
    path: '/docs/agents',
    name: 'Agents',
    title: 'Agents · Althar docs',
    description:
      'The ten coding agents Althar runs, what pays for each, where it comes from, and how it signs in, with more than one account.',
    image: '/og/home.jpg',
    index: true,
  },
  '/docs/projects': {
    path: '/docs/projects',
    name: 'Projects',
    title: 'Projects · Althar docs',
    description:
      'Making a project in Althar, what it reads first, its repositories, views and settings, what agents may do in it, and removing it.',
    image: '/og/home.jpg',
    index: true,
  },
  '/docs/coordinator': {
    path: '/docs/coordinator',
    name: 'The coordinator',
    title: 'The coordinator · Althar docs',
    description:
      'The agent you tell what you want: what it knows, the plans it proposes, starting or holding them, and how it directs the tasks.',
    image: '/og/home.jpg',
    index: true,
  },
  '/docs/asides': {
    path: '/docs/asides',
    name: 'Asides',
    title: 'Asides · Althar docs',
    description:
      'Quick side conversations beside a project’s coordinator: starting one, searching across them, how they run off the board, and making one a task.',
    image: '/og/home.jpg',
    index: true,
  },
  '/docs/tasks': {
    path: '/docs/tasks',
    name: 'Tasks and their lead',
    title: 'Tasks and their lead · Althar docs',
    description:
      'What a task is, the lead that owns it, its steps and review, talking to it while it works, the calls it raises, and accepting its work.',
    image: '/og/home.jpg',
    index: true,
  },
  '/docs/ship': {
    path: '/docs/ship',
    name: 'Ship',
    title: 'Ship · Althar docs',
    description:
      'Sending waiting commits up from a task: reviewing only what’s new, choosing how far Ship goes, from push to ready to merged, and shipping stacked changes.',
    image: '/og/home.jpg',
    index: true,
  },
  '/docs/homes': {
    path: '/docs/homes',
    name: 'Homes',
    title: 'Homes · Althar docs',
    description:
      'Where Althar runs your projects: this computer, or a Linux server that keeps working while yours sleeps. What a home holds, and what a window on one can’t do.',
    image: '/og/home.jpg',
    index: true,
  },
  '/docs/workers': {
    path: '/docs/workers',
    name: 'Workers',
    title: 'Workers · Althar docs',
    description:
      'Linux machines of yours that run a home’s tasks: what runs where, adding one, how it reaches its home, and its agents. In early access.',
    image: '/og/home.jpg',
    index: true,
  },
  '/office-hours': {
    path: '/office-hours',
    name: 'Office hours',
    title: 'Office hours · Althar',
    description:
      'Twenty minutes on video with Balazs and Niko, who build Althar: get it set up together, or talk through working with coding agents. Free.',
    image: '/og/home.jpg',
    index: true,
  },
  '/privacy': {
    path: '/privacy',
    name: 'Privacy',
    title: 'Privacy policy · Althar',
    description:
      'What the Althar apps and this site collect, who gets it, how long it’s kept and how to delete it. No accounts, no cookies, no advertising.',
    image: '/og/home.jpg',
    index: true,
  },
  '/compare/t3-code': {
    path: '/compare/t3-code',
    name: 'Althar vs T3 Code',
    title: 'Althar vs T3 Code · Althar',
    description:
      'T3 Code gives you threads to steer; Althar coordinates tasks on one board and reviews each diff across labs. Side-by-side facts from both docs.',
    image: '/og/home.jpg',
    index: true,
  },
  '/compare/conductor': {
    path: '/compare/conductor',
    name: 'Althar vs Conductor',
    title: 'Althar vs Conductor · Althar',
    description:
      'Conductor gives each agent a workspace on macOS; Althar coordinates tasks, reviews diffs across labs, and runs open source on macOS, Windows and Linux.',
    image: '/og/home.jpg',
    index: true,
  },
  /** A guide: its title and description are its post's own (content/posts/conductorAlternatives.md). */
  '/compare/conductor-alternatives': {
    path: '/compare/conductor-alternatives',
    name: 'The best Conductor alternatives in 2026',
    title: 'The best Conductor alternatives in 2026 · Althar',
    description:
      'Eight apps that run Claude Code, Codex and other coding agents in parallel: how each handles coordination, review and worktrees, and how to move.',
    image: '/og/home.jpg',
    index: true,
    type: 'article',
  },
  /** What a phone's camera opens from the pairing QR in Althar on a computer, where the phone has no Althar yet: linked from nowhere, kept out of search. */
  '/pair': {
    path: '/pair',
    name: 'Pair your phone',
    title: 'Pair your phone · Althar',
    description: 'Get Althar on your phone, then open the pairing code your computer showed.',
    image: '/og/home.jpg',
    index: false,
  },
  /** The earlier page, kept for the company version: linked from nowhere, and kept out of search until then. */
  '/enterprise': {
    path: '/enterprise',
    name: 'Althar for companies',
    title: 'Althar · agents come and go, the project stays',
    description: 'The earlier Althar page: a project that keeps its rules, notes, decisions and history while agents come and go.',
    image: '/og/home.jpg',
    index: false,
  },
} as const satisfies Record<string, PageMeta>

export type PagePath = keyof typeof PAGE_META

/** Any address that isn't a page: 404.html, which Cloudflare serves for it with a 404. */
export const NOT_FOUND: PageMeta = {
  path: '/404',
  name: 'No such page',
  title: 'No such page · Althar',
  description: 'There is no page at this address on Althar’s site.',
  image: '/og/home.jpg',
  index: false,
}

/** A path without its trailing slash, and the root as '/'. */
export const pathOf = (pathname: string) => pathname.replace(/\/+$/, '') || '/'

export const isPagePath = (path: string): path is PagePath => Object.hasOwn(PAGE_META, path)

/** The page at a path, ignoring a trailing slash; any other path is the page that isn't there. */
export const pageMeta = (pathname: string): PageMeta => {
  const path = pathOf(pathname)
  return isPagePath(path) ? PAGE_META[path] : NOT_FOUND
}
