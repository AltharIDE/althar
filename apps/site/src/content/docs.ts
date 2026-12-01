import type { IconName } from '@althar/ui/foundations'

import type { Os } from '../shared/OsMark'
import { INSTALL, LINKS } from './facts'

/*
 * What the docs say, page by page, and the contents down their side
 * (src/docs/). A page is its sections, each a run of blocks; running text
 * takes **bold** for words on screen (a settings path, Settings › Agents,
 * is set as one), `code` for what's typed, and [a link](https://…).
 * Pages arrive one at a time: Installing Althar first.
 */

export type Block =
  | { p: string }
  /** A command, in a terminal, with a copy button. */
  | { terminal: string }
  /** A card for each system, with what it installs from. */
  | { systems: readonly { os: Os; files: string }[] }

export interface Section {
  /** Its anchor on the page: /docs#homebrew. */
  id: string
  title: string
  blocks: readonly Block[]
}

export interface DocPage {
  path: '/docs'
  title: string
  lede: string
  sections: readonly Section[]
}

export interface DocGroup {
  name: string
  icon: IconName
  pages: readonly DocPage[]
  /** Docs that live elsewhere: the repository's own, the thesis. */
  out: readonly { name: string; href: string }[]
}

export const INSTALLING: DocPage = {
  path: '/docs',
  title: 'Install Althar',
  lede: 'Althar runs on macOS, Windows and Linux. It’s tested most on macOS and Linux.',
  sections: [
    {
      id: 'download',
      title: 'Download',
      blocks: [
        {
          p: 'Download the latest release for your system from GitHub: a `.dmg` for macOS, the installer for Windows, or an AppImage, `.deb` or `.rpm` for Linux.',
        },
        {
          systems: [
            { os: 'mac', files: '.dmg, or Homebrew' },
            { os: 'windows', files: 'The installer' },
            { os: 'linux', files: 'AppImage, .deb or .rpm' },
          ],
        },
      ],
    },
    { id: 'homebrew', title: 'On a Mac, with Homebrew', blocks: [{ terminal: INSTALL.brew }] },
    {
      id: 'first-screen',
      title: 'The first screen',
      blocks: [
        {
          p: 'The first time Althar opens, it finds the agents on your computer and signs in the ones that aren’t yet, each with its own sign-in. Then you pick the repositories your first project works in.',
        },
        {
          p: 'Crash reports go to Althar’s team, never with your code or any name. Turn them off on the first screen, or in **Settings › About Althar**.',
        },
      ],
    },
    {
      id: 'source',
      title: 'Building from source',
      blocks: [{ p: `To build Althar yourself, follow [DEVELOPMENT.md](${LINKS.repo}/blob/main/DEVELOPMENT.md) in the repository.` }],
    },
  ],
}

export const DOC_GROUPS: readonly DocGroup[] = [
  { name: 'Get started', icon: 'goal', pages: [INSTALLING], out: [] },
  {
    name: 'Building Althar',
    icon: 'terminal',
    pages: [],
    out: [
      { name: 'Development', href: `${LINKS.repo}/blob/main/DEVELOPMENT.md` },
      { name: 'Architecture', href: LINKS.architecture },
      { name: 'Decisions', href: `${LINKS.repo}/tree/main/docs/decisions` },
      { name: 'The thesis', href: '/thesis' },
    ],
  },
]

/** The group a page is in, for the words over its title. */
export const groupOf = (page: DocPage): DocGroup => DOC_GROUPS.find((group) => group.pages.includes(page))!
