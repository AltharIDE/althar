import { Brand } from '@althar/ui/foundations'

/*
 * Althar beside another tool, one page a tool, at /compare/<slug>. A page is
 * a `Comparison`: what the other tool is in its own words, the difference in
 * a line, the few things that differ, every fact row by row, and who should
 * pick which. The page says where the other tool is the better pick, and the
 * day its facts were checked against its own docs.
 */

/** Whether a tool does a thing: it does, in part or not yet for everyone, or it doesn't. */
export type Has = 'yes' | 'part' | 'no'

export interface Side {
  has: Has
  /** What it does, in a few words; for a `no`, the nearest thing it has. */
  note: string
}

export interface Row {
  what: string
  althar: Side
  rival: Side
}

export interface Topic {
  name: string
  rows: readonly Row[]
}

/** One of the few things that differ, said for each, with a screen of Althar's that shows it. */
export interface Difference {
  title: string
  althar: string
  rival: string
  /** A screen of the home page's gallery (home/bodies/desktop/screens), by its file. */
  screen: string
  alt: string
}

export interface Comparison {
  slug: string
  rival: {
    name: string
    /** Its mark, where the kit draws one. */
    brand?: Brand
    site: string
    /** What it says it is, in its own words. */
    says: string
  }
  /** The day its facts were checked, YYYY-MM-DD. */
  checked: string
  /** The difference in a line: the other tool's half, then Althar's. */
  claim: readonly [string, string]
  /** The short answer, under the claim. */
  short: string
  /** Two things both are, as a label and a reading: what a window's instruments show beside the day checked. */
  both: readonly [{ label: string; value: string }, { label: string; value: string }]
  differences: readonly Difference[]
  topics: readonly Topic[]
  pick: { rival: readonly string[]; althar: readonly string[] }
  /** Bringing work over from it, where Althar can. */
  move: { title: string; body: string } | null
  sources: readonly { name: string; href: string }[]
}

const yes = (note: string): Side => ({ has: 'yes', note })
const part = (note: string): Side => ({ has: 'part', note })
const no = (note: string): Side => ({ has: 'no', note })

/** T3 Code, as its README and docs (docs/user) describe it on the day checked. */
export const T3_CODE: Comparison = {
  slug: 't3-code',
  rival: {
    name: 'T3 Code',
    brand: Brand.T3Code,
    site: 'https://t3.codes',
    says: 'The open-source control plane for coding agents.',
  },
  checked: '2026-12-06',
  claim: ['T3 Code gives you threads to run.', 'Althar gives you work back, reviewed.'],
  short:
    'Both are free, open source, and run the agents you already pay for. In T3 Code, each thread is a chat you start, steer and check. Althar is built for design engineers, and made to be beautiful and uncluttered. Say what you want, and you get back a body of work: tasks on one board, each reviewed by another lab’s model, with screenshots of it working.',
  both: [
    { label: 'Licence', value: 'Both open source' },
    { label: 'Price', value: 'Both free' },
  ],
  differences: [
    {
      title: 'A board, not a sidebar of chats',
      althar:
        'Ask for a feature, and you get a body of work: tasks, each with its own agent and worktree, on one board. Up next, running, needs you, settled.',
      rival:
        'Each thread is a chat you start and pick an agent for, in a sidebar by project. An agent can hand part of its work to another.',
      screen: 'project-home',
      alt: 'A project in Althar: asked for a fix, the coordinator answers with a plan, one agent implementing and another reviewing, beside the board',
    },
    {
      title: 'Reviewed before it reaches you',
      althar:
        'A model from another lab reviews each task, and its lead fixes what it finds, round after round. It comes back with screenshots of it working, and what it couldn’t check.',
      rival:
        'Agents can try their work in its browser. You read the diff; ask, and Claude or Codex writes a guide to a pull request (beta).',
      screen: 'review-code',
      alt: 'A review’s findings open over a task in Althar, each under the lines of code it is about',
    },
    {
      title: 'Designs you can compare',
      althar:
        'Ask for a design, and its agent draws boards side by side. Point at a part to change it; every version is kept, and you can save it to your repository.',
      rival: 'An agent renders a mockup or a diagram in its reply.',
      screen: 'canvas',
      alt: 'A sign-in page the lead drew on a canvas, beside the conversation that asked for it',
    },
    {
      title: 'Beautiful, not cluttered',
      althar:
        'You’ll look at it all day, so it stays calm: one board, one composer, and only what you act on. A card’s actions show when you hover it.',
      rival: 'A sidebar of threads, and a panel beside each for its diff, browser, terminal and files.',
      screen: 'home',
      alt: 'Althar’s home: what needs you across every project, each answered in place',
    },
  ],
  topics: [
    {
      name: 'The work',
      rows: [
        {
          what: 'A board of every task',
          althar: yes('Up next, running, needs you, settled'),
          rival: no('A sidebar of threads'),
        },
        {
          what: 'Turns a request into a body of work',
          althar: yes('Each with its own agent and worktree'),
          rival: part('An agent can hand work to another'),
        },
        {
          what: 'Work that starts itself',
          althar: yes('Automations, on a schedule'),
          rival: yes('Schedules, webhooks and issue triggers'),
        },
        {
          what: 'Pipelines you script',
          althar: no('Presets you change by saying so'),
          rival: part('Workflows in TypeScript (Labs)'),
        },
      ],
    },
    {
      name: 'Review',
      rows: [
        {
          what: 'Review by a model from another lab',
          althar: yes('On each task, round after round'),
          rival: no('A guide to a pull request, on request (beta)'),
        },
        {
          what: 'The agent tries its work in the page',
          althar: yes('And hands back screenshots of it'),
          rival: yes('In its browser'),
        },
        {
          what: 'Comments on the page',
          althar: yes('Point at anything, and write'),
          rival: yes('Pick an element or mark a region'),
        },
        {
          what: 'Someone else’s pull request',
          althar: yes('A lead drafts the review; you post it'),
          rival: yes('Reviewed and merged in the app'),
        },
      ],
    },
    {
      name: 'Design',
      rows: [
        {
          what: 'Mockups and diagrams',
          althar: yes('Drawn on a canvas, beside the conversation'),
          rival: yes('Rendered in an agent’s reply'),
        },
        {
          what: 'Designs side by side, every version kept',
          althar: yes('Boards you compare, and save to a repository'),
          rival: no('Not in its docs'),
        },
      ],
    },
    {
      name: 'Agents and plans',
      rows: [
        {
          what: 'Agents built in',
          althar: yes('Ten'),
          rival: yes('Nine, and any ACP agent'),
        },
        {
          what: 'Local models',
          althar: yes('Through OpenCode'),
          rival: no('Not supported'),
        },
        {
          what: 'Several accounts for one agent',
          althar: yes('Used in the order you set'),
          rival: yes('Each as a provider of its own'),
        },
        {
          what: 'Carries on when a plan runs out',
          althar: yes('On another account or agent, same thread and branch'),
          rival: no('Waits, and resumes when the limit resets'),
        },
      ],
    },
    {
      name: 'Where it runs',
      rows: [
        {
          what: 'In a browser',
          althar: no('A desktop app'),
          rival: yes('npx t3, or app.t3.codes'),
        },
        {
          what: 'On your phone',
          althar: part('In beta, not in the stores yet'),
          rival: yes('iOS and Android'),
        },
        {
          what: 'Agents on another machine of yours',
          althar: part('Linux workers, in early access'),
          rival: yes('Over T3 Connect, Tailscale, your network or SSH'),
        },
      ],
    },
    {
      name: 'Around the code',
      rows: [
        {
          what: 'Issues from your tracker',
          althar: yes('Linear, Jira, Trello, ClickUp, GitHub'),
          rival: yes('Linear, Jira, GitHub, GitLab, Azure DevOps, Forgejo'),
        },
        {
          what: 'Skills and MCP servers',
          althar: yes('Added once, for every agent'),
          rival: yes('MCP servers, and skills you can hide'),
        },
      ],
    },
  ],
  pick: {
    rival: [
      'You’d rather start and steer each agent yourself.',
      'You want it on your phone, or in a browser, today.',
      'You want to script your own pipelines in TypeScript.',
    ],
    althar: [
      'You’d rather get back a body of work than keep a chat going for each agent.',
      'You want each change reviewed by another lab’s model before you see it.',
      'You’re a design engineer, and want your tools beautiful and uncluttered.',
    ],
  },
  move: {
    title: 'Bring your T3 Code work with you.',
    body: 'Althar finds T3 Code’s worktrees on your computer. Bring them in, and each becomes a task, with its Claude Code or Codex conversation as its history.',
  },
  sources: [
    { name: 'T3 Code’s README', href: 'https://github.com/pingdotgg/t3code' },
    { name: 'its docs', href: 'https://github.com/pingdotgg/t3code/tree/main/docs/user' },
  ],
}

/** Every comparison, as its page's address names it. */
export const COMPARISONS: readonly Comparison[] = [T3_CODE]

/** The comparison at a path, /compare/<slug>, if there is one. */
export const comparisonAt = (path: string) => COMPARISONS.find((c) => path === `/compare/${c.slug}`)

/** The day checked, short, as an instrument reads it: 6 Dec 2026. */
export const checkedShort = (c: Comparison) =>
  new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' }).format(
    new Date(`${c.checked}T00:00:00Z`),
  )

/** The day checked, as the page says it: 6 December 2026. */
export const checkedOn = (c: Comparison) =>
  new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' }).format(
    new Date(`${c.checked}T00:00:00Z`),
  )
