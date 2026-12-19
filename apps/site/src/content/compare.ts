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
  checked: '2026-12-13',
  claim: ['T3 Code gives you threads to steer.', 'Althar coordinates the work and reviews it first.'],
  short:
    'Both are free, open source, and run the coding agents you already pay for. In T3 Code, you open a thread per worktree, pick an agent for each, and follow or relay results between them yourself. In Althar, you describe the goal once: a coordinator splits it into tasks on one calm board, a model from another lab reviews each diff and sends findings straight back to the lead, and Althar interrupts only when a decision belongs to you.',
  both: [
    { label: 'Licence', value: 'Both open source' },
    { label: 'Price', value: 'Both free' },
  ],
  differences: [
    {
      title: 'A coordinator and one board, not a sidebar of threads',
      althar:
        'Describe what needs to happen across your repositories. The coordinator splits it into isolated tasks on one board, up next, running, needs you and settled, and you jump between active tasks, side chats, previews and canvases in a keystroke without losing your place or your draft.',
      rival:
        'Each thread is a chat you start and pick an agent for, listed by project in a sidebar. One agent can delegate a child thread to another, while you keep track of what is running and what is ready.',
      screen: 'project-home',
      alt: 'A project in Althar: asked for a fix, the coordinator answers with a plan, one agent implementing and another reviewing, beside the board',
    },
    {
      title: 'Reviewed across labs before it reaches you',
      althar:
        'A model from another lab checks every task against your repository’s REVIEW.md, and the lead fixes each finding or sets it aside with a reason before you read a line. Finished work arrives with its step graph, diff, browser screenshots, and an explicit note on anything it couldn’t verify.',
      rival:
        'Agents can check their work in its built-in browser, and you read the diff yourself. On request, Claude or Codex can generate a walkthrough guide to a pull request (beta).',
      screen: 'graph',
      alt: 'A task as a graph in Althar: Opus 5 implements, Codex reviews with two findings, Opus 5 settles them, Codex passes it, and Althar opens a draft pull request',
    },
    {
      title: 'Quiet until a decision is yours',
      althar:
        'Routine commands, test runs, merge conflicts and review rounds settle on their own, and when one plan runs out of usage another account or model carries on on the same branch. Everything waiting on you across every project gathers in Needs you, and only irreversible actions ask.',
      rival:
        'Threads run at the permission mode you set, from supervised prompts to full access. When a subscription hits its usage window, the thread waits until the limit resets unless you switch providers yourself.',
      screen: 'home',
      alt: 'Althar’s home: what needs you across every project, each answered in place',
    },
    {
      title: 'Design boards side by side, kept as versions',
      althar:
        'Ask for a page, a flow or three directions to weigh, and leads draw them side by side on a canvas beside the conversation. Point at any element to leave a pinned note, step through versions, and save finished designs straight to your repository.',
      rival:
        'Agents render self-contained HTML visuals, diagrams and mockups inline above a reply, alongside interactive MCP apps in the thread.',
      screen: 'canvas',
      alt: 'A sign-in page the lead drew on a canvas, beside the conversation that asked for it',
    },
  ],
  topics: [
    {
      name: 'Coordinating work',
      rows: [
        {
          what: 'A project coordinator that plans tasks',
          althar: yes('Splits a goal into tasks, picks leads and starts them'),
          rival: part('An agent can delegate a child thread'),
        },
        {
          what: 'Every task on one board',
          althar: yes('Up next, running, needs you, settled'),
          rival: no('A sidebar of threads per project'),
        },
        {
          what: 'Merge line when there’s no host queue',
          althar: yes('One at a time in your order, or the host’s queue'),
          rival: part('Stacks and host merge queues'),
        },
        {
          what: 'Incoming issue triage',
          althar: no('Manual import and scheduled runs today; triage is on the roadmap'),
          rival: yes('Webhook and issue triggers start threads'),
        },
        {
          what: 'Scheduled and event-driven runs',
          althar: part('Scheduled automations today; event triggers next'),
          rival: yes('Schedules, webhooks, issue triggers and TypeScript workflows (Labs)'),
        },
      ],
    },
    {
      name: 'Review and verification',
      rows: [
        {
          what: 'Automatic cross-lab review and fix loop',
          althar: yes('Another lab’s model reviews; the lead fixes findings'),
          rival: no('On-request pull request guide (beta)'),
        },
        {
          what: 'Built-in browser verification',
          althar: yes('Tries the page and brings back screenshots and gaps'),
          rival: yes('Built-in browser and window snapshots'),
        },
        {
          what: 'Mobile device simulators',
          althar: no('Planned; web previews and computer use today'),
          rival: yes('iOS Simulators and Android Emulators'),
        },
        {
          what: 'Reviewing a teammate’s pull request',
          althar: yes('Reads a clean copy and drafts a review you post'),
          rival: yes('Reviewed, checked out and merged in the app'),
        },
      ],
    },
    {
      name: 'Design and interface',
      rows: [
        {
          what: 'Side-by-side design canvases with version history',
          althar: yes('Compare directions, pin comments, save to repo'),
          rival: no('Inline HTML visuals rendered per reply'),
        },
        {
          what: 'Point-and-comment on live pages',
          althar: yes('Click any element on a canvas or preview'),
          rival: yes('Pick an element or mark a region'),
        },
      ],
    },
    {
      name: 'Agents and plans',
      rows: [
        {
          what: 'Built-in coding agents',
          althar: yes('Eleven built in, plus ACP agents'),
          rival: yes('Nine built in, plus any ACP agent'),
        },
        {
          what: 'Local and open-weight models',
          althar: yes('Through OpenCode, Ollama and API keys'),
          rival: yes('Through OpenCode and local providers'),
        },
        {
          what: 'Automatic failover when a plan runs out',
          althar: yes('Moves to the next account or model on the same branch'),
          rival: no('Waits for the quota window to reset'),
        },
        {
          what: 'Shared skills and MCP servers across agents',
          althar: yes('Set once, projected to every role and agent'),
          rival: yes('Shared MCP servers, MCP apps and skills'),
        },
      ],
    },
    {
      name: 'Where it runs',
      rows: [
        {
          what: 'Native desktop app',
          althar: yes('macOS, Windows and Linux'),
          rival: yes('macOS, Windows and Linux'),
        },
        {
          what: 'In a web browser',
          althar: no('Desktop app'),
          rival: yes('npx t3 locally, or app.t3.codes'),
        },
        {
          what: 'Mobile companion app',
          althar: part('iOS and Android in beta, not in the stores yet'),
          rival: yes('iOS and Android on the App Store and Google Play'),
        },
        {
          what: 'Scaling beyond one laptop',
          althar: part(' ~10 local tasks; Linux workers and remote homes in early access'),
          rival: yes('Remote environments over T3 Connect, Tailscale, LAN or SSH'),
        },
      ],
    },
    {
      name: 'Trackers and Git hosts',
      rows: [
        {
          what: 'Issue trackers',
          althar: yes('Linear, Jira, Trello, ClickUp, GitHub'),
          rival: yes('Linear, Jira, GitHub, GitLab, Azure DevOps, Forgejo'),
        },
        {
          what: 'Code hosts',
          althar: yes('GitHub, GitLab, Bitbucket'),
          rival: yes('GitHub, GitLab, Forgejo'),
        },
      ],
    },
  ],
  pick: {
    rival: [
      'You want to run and steer individual agent threads from a browser or a shipped iOS and Android app today.',
      'You already run agents across remote SSH or Tailscale hosts, or rely on iOS Simulator and Android Emulator panels.',
      'You want webhook-triggered issue intake or scripted TypeScript pipelines right now.',
    ],
    althar: [
      'You want to describe an outcome once and get reviewed changes back, without relaying context between separate agent chats.',
      'You want every change checked by a model from another lab and settled before it asks for your attention.',
      'You care how your workspace looks and feels all day: one calm board, side-by-side design canvases, and automatic failover when a plan runs out.',
    ],
  },
  move: {
    title: 'Bring your T3 Code work straight in.',
    body: 'Althar reads T3 Code’s worktrees, t3.json setup scripts and Claude Code or Codex threads in place, read-only, without touching ~/.t3. Each worktree lands on the board as a task with its conversation history intact.',
  },
  sources: [
    { name: 'T3 Code’s README', href: 'https://github.com/pingdotgg/t3code' },
    { name: 'its user docs', href: 'https://github.com/pingdotgg/t3code/tree/main/docs/user' },
  ],
}

/** Conductor, as its site, docs and announcement describe it on the day checked. */
export const CONDUCTOR: Comparison = {
  slug: 'conductor',
  rival: {
    name: 'Conductor',
    brand: Brand.Conductor,
    site: 'https://conductor.build',
    says: 'Run parallel coding agents on your Mac and in the cloud.',
  },
  checked: '2026-12-13',
  claim: ['Conductor gives each agent a workspace.', 'Althar coordinates them into reviewed work.'],
  short:
    'Both run coding agents in isolated git worktrees on the subscriptions you already pay for. In Conductor, now part of Meta, you create a workspace per task on macOS or in Conductor Cloud, prompt the agents inside it, and walk each diff to merge yourself. Althar is open source under Apache 2.0 on macOS, Windows and Linux: tell the coordinator what you want built, let a second lab’s model review every change before it interrupts you, and keep every project local with no account.',
  both: [
    { label: 'Agents', value: 'Your own plans & keys' },
    { label: 'Isolation', value: 'Git worktrees' },
  ],
  differences: [
    {
      title: 'Planned and coordinated, not relayed by hand',
      althar:
        'Tell the coordinator what needs to change across your repositories. It breaks the work into tasks, assigns a lead and reviewer to each, and tracks everything on one board: up next, running, needs you and settled.',
      rival:
        'You decide how to split the work, open a workspace per branch or run several agent tabs on the same checkout, and pass context or follow-ups between them yourself.',
      screen: 'project-home',
      alt: 'A project in Althar: asked for a fix, the coordinator answers with a plan, one agent implementing and another reviewing, beside the board',
    },
    {
      title: 'Cross-lab review by default, before you read the diff',
      althar:
        'Every change is reviewed by a model from another lab, Claude’s by GPT or GPT’s by Claude, following your REVIEW.md. The lead fixes findings or records why one was set aside, and hands back screenshots of the running app alongside any unverified gaps.',
      rival:
        'You inspect changes in the Diff Viewer, leave inline comments to send back to the agent, or trigger a manual Review action when you want an agent pass before opening a pull request.',
      screen: 'review-code',
      alt: 'A review’s findings open over a task in Althar, each under the lines of code it is about',
    },
    {
      title: 'Respects your attention, and keeps going when quotas hit',
      althar:
        'Routine commands, conflict rebases and review rounds run without nagging you; only decisions that belong to you or actions that can’t be undone surface in Needs you. When an account hits its usage limit, another account or model continues on the same thread and branch.',
      rival:
        'Local agents run with your user permissions, and when a subscription reaches its usage window Conductor pauses the chat until the limit resets or you switch models.',
      screen: 'home',
      alt: 'Althar’s home: what needs you across every project, each answered in place',
    },
    {
      title: 'Open source on every desktop, with canvases built in',
      althar:
        'Apache 2.0 on macOS, Windows and Linux, with projects stored locally in SQLite and no Althar account. Agents also draw side-by-side design canvases beside the chat so you can compare directions before writing code.',
      rival:
        'Proprietary macOS and iOS apps from Meta, with cloud microVMs, shared workspace links and a REST/MCP API on paid plans, and no Windows or Linux app.',
      screen: 'canvas',
      alt: 'A sign-in page the lead drew on a canvas, beside the conversation that asked for it',
    },
  ],
  topics: [
    {
      name: 'Coordinating work',
      rows: [
        {
          what: 'A project coordinator that splits work into tasks',
          althar: yes('Plans tasks across repositories and assigns leads'),
          rival: no('You create workspaces and prompt each session'),
        },
        {
          what: 'Every task on one status board',
          althar: yes('Up next, running, needs you, settled'),
          rival: no('A sidebar of workspaces and archived history'),
        },
        {
          what: 'Ordered merge line without a host queue',
          althar: yes('Merges one at a time in your order, or via host queue'),
          rival: no('Merged workspace by workspace from Checks'),
        },
        {
          what: 'Scheduled and webhook automations',
          althar: part('Local scheduled automations today; event triggers next'),
          rival: yes('Cloud routines triggered by webhook, cron or GitHub'),
        },
        {
          what: 'Incoming issue triage',
          althar: no('Start from issues today; automated triage is in progress'),
          rival: part('Start workspaces from Linear or GitHub issues, or webhook routines'),
        },
      ],
    },
    {
      name: 'Review and verification',
      rows: [
        {
          what: 'Automatic cross-lab review and fix rounds',
          althar: yes('Default on changes; lead settles findings first'),
          rival: part('On-demand Review action and manual Diff Viewer comments'),
        },
        {
          what: 'Live app preview and screenshots',
          althar: yes('Built-in browser beside the chat, with screenshots'),
          rival: part('Run actions and Spotlight root sync in your browser'),
        },
        {
          what: 'Side-by-side design canvases',
          althar: yes('Compare boards, pin comments, save to repository'),
          rival: no('Code and diff focused'),
        },
      ],
    },
    {
      name: 'Agents and plans',
      rows: [
        {
          what: 'Built-in coding agents',
          althar: yes('Eleven built in (Claude, Codex, Copilot, OpenCode, Junie, Grok, Kimi, Mistral, Qwen, Antigravity), plus ACP'),
          rival: yes('Six built in (Claude Code, Codex, Cursor, OpenCode, Muse Code, Antigravity)'),
        },
        {
          what: 'Automatic failover when a plan runs out',
          althar: yes('Switches to the next account or model mid-task'),
          rival: no('Stops the chat and resumes when the limit resets'),
        },
        {
          what: 'Shared MCP servers and skills',
          althar: yes('Configured once for every agent and role'),
          rival: yes('Settings → MCP for every agent, plus per-harness skills'),
        },
      ],
    },
    {
      name: 'Openness and ownership',
      rows: [
        {
          what: 'Open-source licence',
          althar: yes('Apache 2.0'),
          rival: no('Proprietary (Conductor from Meta)'),
        },
        {
          what: 'Works with no vendor account',
          althar: yes('Local SQLite store; sign in only to your agents'),
          rival: no('Conductor account required'),
        },
      ],
    },
    {
      name: 'Where it runs',
      rows: [
        {
          what: 'macOS, Windows and Linux',
          althar: yes('All three desktop platforms'),
          rival: no('macOS only on desktop'),
        },
        {
          what: 'Mobile app',
          althar: part('iOS and Android in beta'),
          rival: yes('iOS app in the App Store'),
        },
        {
          what: 'Cloud sandboxes and shared team links',
          althar: part('Self-hosted Linux workers and homes in early access; cloud later'),
          rival: yes('Managed microVM sandboxes, multiplayer links and REST/MCP API'),
        },
      ],
    },
    {
      name: 'Trackers and Git hosts',
      rows: [
        {
          what: 'Issue trackers',
          althar: yes('Linear, Jira, Trello, ClickUp, GitHub'),
          rival: yes('Linear and GitHub Issues'),
        },
        {
          what: 'Code hosts',
          althar: yes('GitHub, GitLab, Bitbucket'),
          rival: part('GitHub (cloud requires GitHub; local works with git)'),
        },
      ],
    },
  ],
  pick: {
    rival: [
      'You want managed cloud microVMs that keep running with your Mac closed, or shared links where teammates prompt the same workspace live.',
      'You want an iPhone app from the App Store today, or a hosted HTTP/MCP API for cloud routines.',
      'You work only on macOS with GitHub and want Meta’s Muse Code or Cursor Composer built in.',
    ],
    althar: [
      'You want a coordinator and cross-lab reviewer to hand back verified work instead of managing every workspace and diff round yourself.',
      'You want an open-source, local-first IDE on macOS, Windows or Linux with no vendor account.',
      'You want a calm workspace with one board, side-by-side design canvases, multi-tracker support, and automatic failover when a plan runs out.',
    ],
  },
  move: {
    title: 'Bring your Conductor workspaces straight in.',
    body: 'Althar finds your local Conductor worktrees under ~/conductor/workspaces, reads conductor.json, .conductor/settings.toml and .worktreeinclude, and imports each workspace as a task with its Claude Code or Codex conversation intact, without changing Conductor’s files.',
  },
  sources: [
    { name: 'Conductor’s docs', href: 'https://conductor.build/docs' },
    { name: 'its changelog', href: 'https://conductor.build/changelog' },
    { name: 'its announcement', href: 'https://conductor.build/announcement' },
  ],
}

/** Every comparison, as its page's address names it. */
export const COMPARISONS: readonly Comparison[] = [T3_CODE, CONDUCTOR]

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
