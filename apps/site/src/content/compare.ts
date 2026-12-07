import { Brand } from '@althar/ui/foundations'

/*
 * Althar beside another tool, one page a tool. A page is a `Comparison`: what
 * the other tool is in its own words, the difference in a line, what is the
 * same, the few things that differ, every fact row by row, the same jobs done
 * in each, and who should pick which. The page says where the other tool is
 * the better pick, and the day its facts were checked against its own docs.
 *
 * A prototype (compare/): four ways to lay one out, of which one will stay.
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

/** A step of a job: yours to do, or the tool's. */
export interface Step {
  who: 'you' | 'it'
  does: string
}

/** The same job, done in each. */
export interface Job {
  name: string
  rival: readonly Step[]
  althar: readonly Step[]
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
  same: readonly string[]
  /** Two of those, as a label and a reading: what a window's instruments show beside the day checked. */
  both: readonly [{ label: string; value: string }, { label: string; value: string }]
  differences: readonly Difference[]
  topics: readonly Topic[]
  jobs: readonly Job[]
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
  same: [
    'Open source',
    'Free, on your own plans',
    'macOS, Windows and Linux',
    'A worktree for each piece of work',
    'A browser beside the work, for you and its agent',
    'Projects with several repositories',
    'Merging through your host’s merge queue',
    'Issues in, pull requests out',
  ],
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
  jobs: [
    {
      name: 'Ship a feature',
      rival: [
        { who: 'you', does: 'Open a thread, and pick its agent and model' },
        { who: 'you', does: 'Split the work across threads, and keep up with each' },
        { who: 'it', does: 'Each thread works in a worktree of its own' },
      ],
      althar: [
        { who: 'you', does: 'Say what you want' },
        { who: 'it', does: 'Plans it into tasks on the board, each with its agent' },
        { who: 'it', does: 'Each task works in a worktree of its own' },
      ],
    },
    {
      name: 'Get it reviewed',
      rival: [
        { who: 'you', does: 'Read the diff, and comment on its lines' },
        { who: 'you', does: 'For another model’s view, ask in another thread' },
        { who: 'it', does: 'Writes a guide to the pull request, when asked (beta)' },
      ],
      althar: [
        { who: 'it', does: 'A model from another lab reviews the work' },
        { who: 'it', does: 'The lead fixes each finding, round after round' },
        { who: 'you', does: 'See it working in its screenshots, and decide' },
      ],
    },
    {
      name: 'Try a design',
      rival: [
        { who: 'you', does: 'Ask in a thread for a mockup' },
        { who: 'it', does: 'Renders it in its reply' },
        { who: 'you', does: 'Ask again for the next one' },
      ],
      althar: [
        { who: 'you', does: 'Ask for a design' },
        { who: 'it', does: 'Draws boards side by side, each version kept' },
        { who: 'you', does: 'Point at a part to change it' },
      ],
    },
    {
      name: 'A plan runs out mid-task',
      rival: [
        { who: 'it', does: 'The thread stops at the limit' },
        { who: 'you', does: 'Move it to another provider, or wait' },
        { who: 'it', does: 'Resumes when the limit resets' },
      ],
      althar: [
        { who: 'it', does: 'Another account or agent carries on' },
        { who: 'it', does: 'On the same thread and the same branch' },
        { who: 'it', does: 'Keeps your model where another account has it' },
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

/**
 * The longest case, to see what wraps and what it pushes: a tool with a long
 * name and no mark, and twice the words in every place. Its words are
 * placeholders, about no real tool.
 */
const longer = (text: string) => `${text}, and a good deal more to say about it than usual`
const longSide = (side: Side): Side => ({ ...side, note: longer(side.note) })
export const LONGEST: Comparison = {
  ...T3_CODE,
  slug: 'longest',
  rival: { name: 'Northwind Agent Studio for Teams', site: 'https://example.com', says: longer('A placeholder tool with a long name') },
  claim: ['Northwind Agent Studio for Teams gives you threads to run, and dials.', 'Althar gives you work back, reviewed.'],
  short: `${T3_CODE.short} ${T3_CODE.short}`,
  same: [...T3_CODE.same, 'Voice, transcribed on your computer', 'Diffs you comment on, line by line'],
  differences: T3_CODE.differences.map((d) => ({
    ...d,
    title: `${d.title}, and when`,
    althar: `${d.althar} ${d.althar}`,
    rival: longer(d.rival),
  })),
  topics: T3_CODE.topics.map((topic) => ({
    name: `${topic.name}, at length`,
    rows: [...topic.rows, ...topic.rows].map((row, i) => ({
      what: i % 2 ? longer(row.what) : row.what,
      althar: i % 2 ? longSide(row.althar) : row.althar,
      rival: i % 2 ? longSide(row.rival) : row.rival,
    })),
  })),
  jobs: T3_CODE.jobs.map((job) => ({
    name: `${job.name}, the long way round`,
    rival: [...job.rival, ...job.rival].map((step, i) => (i % 2 ? { ...step, does: longer(step.does) } : step)),
    althar: job.althar.map((step) => ({ ...step, does: longer(step.does) })),
  })),
  pick: { rival: [...T3_CODE.pick.rival, ...T3_CODE.pick.rival.map(longer)], althar: T3_CODE.pick.althar.map(longer) },
  move: {
    title: 'Bring your Northwind Agent Studio for Teams work with you.',
    body: `${T3_CODE.move?.body ?? ''} ${T3_CODE.move?.body ?? ''}`,
  },
}

/** Which tool has more of a row: neither where both do as much. */
const RANK = { no: 0, part: 1, yes: 2 } as const
export const ahead = (row: Row): 'althar' | 'rival' | null =>
  RANK[row.althar.has] === RANK[row.rival.has] ? null : RANK[row.althar.has] > RANK[row.rival.has] ? 'althar' : 'rival'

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
