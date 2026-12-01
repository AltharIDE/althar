import type { IconName } from '@althar/ui/foundations'

import type { Os } from '../shared/OsMark'
import { Agent } from './agents'
import { INSTALL, LINKS } from './facts'

/*
 * What the docs say, page by page, and the contents down their side
 * (src/docs/). A page is its sections, each a run of blocks; running text
 * takes **bold** for words on screen (a settings path, Settings › Agents,
 * is set as one), [[a button]] for one to press, `code` for what's typed,
 * and [a link](https://…). Pages arrive one at a time.
 */

export type Block =
  | { p: string }
  /** A command, in a terminal, with a copy button. */
  | { terminal: string }
  /** A card for each system, with what it installs from. */
  | { systems: readonly { os: Os; files: string }[] }
  /** Steps in order, numbered. */
  | { steps: readonly string[] }
  /** A note set apart: cobalt for what's worth knowing, violet where the call is the reader's. */
  | { note: string; yours?: true }
  /** A screen from the brand pack, framed as the home page frames them (src/docs/pictures/). */
  | { shot: 'first-run'; alt: string; caption: string }
  /** A card for each agent Althar runs (AGENT_DOCS). */
  | { agents: true }

export interface Section {
  /** Its anchor on the page: /docs#homebrew. */
  id: string
  title: string
  blocks: readonly Block[]
}

export interface DocPage {
  path: '/docs' | '/docs/agents'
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

/** How each agent Althar runs is paid for, got and signed in, as its entry in the agents' registry has it (packages/provider-adapters/src/registry.ts). */
export interface AgentDoc {
  agent: Agent
  /** What pays for it, as the README says: a plan, a key, or either. */
  plan: string
  /** Where its program comes from: with Althar, a download Althar makes, inside Althar itself, or the person's own install. */
  install: { kind: 'with-althar' } | { kind: 'download'; from?: string } | { kind: 'inside' } | { kind: 'yours'; guide: string }
  /** Its sign-in: one Althar runs, by the ways it offers, or the agent's own command, in Terminal. */
  signIn: { kind: 'althar'; ways: string } | { kind: 'terminal'; line: string }
}

export const AGENT_DOCS: readonly AgentDoc[] = [
  {
    agent: Agent.Claude,
    plan: 'Claude Pro or Max, or an API key',
    install: { kind: 'with-althar' },
    signIn: { kind: 'althar', ways: 'In your browser' },
  },
  {
    agent: Agent.Codex,
    plan: 'ChatGPT Plus, Pro or Business, or an API key',
    install: { kind: 'with-althar' },
    signIn: { kind: 'althar', ways: 'In your browser, or with a one-time code' },
  },
  {
    agent: Agent.Copilot,
    plan: 'Copilot Pro, Pro+, Business or Enterprise',
    install: { kind: 'inside' },
    signIn: { kind: 'althar', ways: 'With GitHub, in your browser' },
  },
  {
    agent: Agent.OpenCode,
    plan: 'Any API key, or a local model',
    install: { kind: 'download' },
    signIn: { kind: 'terminal', line: 'opencode auth login --standalone' },
  },
  {
    agent: Agent.Antigravity,
    plan: 'A Google account',
    install: { kind: 'download', from: 'Google' },
    signIn: { kind: 'althar', ways: 'With Google, in your browser' },
  },
  {
    agent: Agent.Junie,
    plan: 'JetBrains AI Pro or Ultimate, or a Junie key',
    install: { kind: 'yours', guide: 'https://junie.jetbrains.com/' },
    signIn: { kind: 'terminal', line: 'junie' },
  },
  {
    agent: Agent.Grok,
    plan: 'SuperGrok or X Premium+, or an xAI key',
    install: { kind: 'yours', guide: 'https://www.npmjs.com/package/@xai-official/grok' },
    signIn: { kind: 'terminal', line: 'grok login' },
  },
  {
    agent: Agent.Kimi,
    plan: 'A Kimi Code membership',
    install: { kind: 'yours', guide: 'https://www.kimi.com/code/docs/en/' },
    signIn: { kind: 'terminal', line: 'kimi login' },
  },
  {
    agent: Agent.Mistral,
    plan: 'Le Chat Pro or Team, or a Mistral key',
    install: { kind: 'yours', guide: 'https://github.com/mistralai/mistral-vibe' },
    signIn: { kind: 'terminal', line: 'vibe --setup' },
  },
  {
    agent: Agent.Qwen,
    plan: 'Alibaba Cloud Coding Plan, or any API key',
    install: { kind: 'yours', guide: 'https://github.com/QwenLM/qwen-code' },
    signIn: { kind: 'terminal', line: 'qwen' },
  },
]

export const AGENTS_PAGE: DocPage = {
  path: '/docs/agents',
  title: 'Agents',
  lede: 'Althar runs the coding agents you already pay for, each under your own sign-in: your Claude plan, your ChatGPT plan, your keys. No new account, no new bill, and nothing of ours between you and the model.',
  sections: [
    {
      id: 'agents',
      title: 'The agents Althar runs',
      blocks: [
        {
          p: 'These ten are built in. Some come with Althar or are downloaded by it; the rest are yours to install, and where you have your own install of any of them, Althar uses yours.',
        },
        { agents: true },
      ],
    },
    {
      id: 'signing-in',
      title: 'Signing in',
      blocks: [
        { p: 'Althar finds the agents on your computer. One signed in is enough to start.' },
        {
          steps: [
            'On the first screen, or in **Settings › Agents**, find the agent.',
            'Press [[Sign in]]. Where Althar runs the agent’s sign-in, it opens in your browser, or gives you a one-time code to type on another device. For the others, Terminal opens with the agent’s own command.',
            'Back in Althar, the agent shows who it’s signed in as, its plan and its version.',
          ],
        },
        {
          shot: 'first-run',
          alt: 'Althar’s first screen, Your agents: Claude Code, Codex, GitHub Copilot and OpenCode signed in, each on its own plan, and Kimi Code and Junie not on this computer yet',
          caption: 'The first screen: four agents signed in, each on its own plan, and two not on this computer yet.',
        },
        { note: 'Althar never holds an agent’s credential. Each agent keeps its own sign-in, and Althar reads who it says you are.' },
      ],
    },
    {
      id: 'accounts',
      title: 'More than one account',
      blocks: [
        {
          p: 'An agent can have more than one account, each a sign-in kept in a folder of its own. Its usual sign-in is its first. Add more in **Settings › Agents**, and name each one: it shows after the agent’s name, as in **Codex (work)**.',
        },
      ],
    },
    {
      id: 'out-of-usage',
      title: 'When an account runs out',
      blocks: [
        {
          p: '**Out of usage** means an account has used its allowance until it resets. What happens next is the project’s rule: the task pauses, moves to another of the agent’s accounts, then to another agent, or waits for you.',
        },
        {
          p: 'A task that moves to another account carries on in the same thread and on the same branch, unless the project keeps to its first.',
        },
      ],
    },
    {
      id: 'more',
      title: 'More on the way',
      blocks: [
        {
          p: `Other agents that speak the [Agent Client Protocol](${LINKS.acp}), such as Cursor, Gemini CLI or Goose, or a command of your own, will join from Settings once each passes a check that it asks before it acts. [Which, and why](${LINKS.repo}/blob/main/docs/decisions/agents.md#which-agents-join).`,
        },
      ],
    },
  ],
}

export const DOC_GROUPS: readonly DocGroup[] = [
  { name: 'Get started', icon: 'goal', pages: [INSTALLING, AGENTS_PAGE], out: [] },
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

/** Every page, in the contents' order. */
export const DOC_PAGES: readonly DocPage[] = DOC_GROUPS.flatMap((group) => group.pages)

/** The page at a path; the first page for /docs or any other. */
export const docPage = (path: string): DocPage => DOC_PAGES.find((page) => page.path === path) ?? INSTALLING

/** The group a page is in, for the words over its title. */
export const groupOf = (page: DocPage): DocGroup => DOC_GROUPS.find((group) => group.pages.includes(page))!
