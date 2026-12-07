/*
 * The competitors database: what each product is, who makes it, where it runs,
 * what it costs and what it does, checked against its own site and dated. The
 * comparison pages are written from it, and so is the matrix they share. Plain
 * data: what a page says about a product it says from here, never from memory.
 *
 * Seeded on 7 December 2026 from Paradev's 184 comparison pages (MIT,
 * github.com/paradevai/paradev, apps/marketing/content/compare), then each
 * product checked against its own site, docs, pricing and repository. A fact
 * without a source of the product's own is marked so in its note.
 */

/**
 * What a product is, as the README's "How it compares" sorts them. A product
 * has one; what else it does is in its features.
 */
export enum Kind {
  /** A grid of agent terminals to watch: cmux, Claude Squad, tmux. */
  TerminalManager = 'terminal-manager',
  /** A desktop or web app for chatting with agents in parallel workspaces: Conductor, T3 Code, Paradev. */
  Workspace = 'workspace',
  /** Workflows, swarms or a harness you set up and run: Archon, Ruflo, Gas Town. */
  WorkflowEngine = 'workflow-engine',
  /** An agent platform that runs in its maker's cloud: Devin, Jules, Factory. */
  CloudPlatform = 'cloud-platform',
  /** An editor with agents beside the code: Cursor, Zed, Windsurf. */
  Editor = 'editor',
  /** A coding agent itself, in a terminal or an editor's extension: Claude Code, OpenCode, Aider. */
  Agent = 'agent',
  /** Reaching agents from a phone or another computer: Happy, Omnara. */
  Remote = 'remote',
  /** Reviewing pull requests with AI: CodeRabbit, Graphite. */
  Review = 'review',
}

export const KIND_WORD: Record<Kind, string> = {
  [Kind.TerminalManager]: 'Terminal manager',
  [Kind.Workspace]: 'Agent workspace',
  [Kind.WorkflowEngine]: 'Workflow engine',
  [Kind.CloudPlatform]: 'Cloud agent platform',
  [Kind.Editor]: 'AI editor',
  [Kind.Agent]: 'Coding agent',
  [Kind.Remote]: 'Remote control',
  [Kind.Review]: 'AI code review',
}

/** Where it is today. */
export enum Status {
  Available = 'available',
  /** Anyone can use it, but its maker calls it beta, preview or early access. */
  Beta = 'beta',
  /** Only by invitation or from a waitlist. */
  Waitlist = 'waitlist',
  /** Still runs, but closed to new users, sold or being shut down. */
  WindingDown = 'winding-down',
  Discontinued = 'discontinued',
}

export enum Platform {
  MacOS = 'macos',
  Windows = 'windows',
  Linux = 'linux',
  /** In a browser, nothing to install. */
  Web = 'web',
  IOS = 'ios',
  Android = 'android',
}

/** How a person uses it. */
export enum Surface {
  Desktop = 'desktop',
  /** A command in a terminal, run and done or headless. */
  Cli = 'cli',
  /** A full-screen app in a terminal. */
  Tui = 'tui',
  /** An extension or plugin of an editor: VS Code, JetBrains, Zed. */
  Extension = 'extension',
  Web = 'web',
  Mobile = 'mobile',
  /** Started from Slack, Teams or another chat. */
  Chat = 'chat',
  /** Started from an issue or a pull request on the code host. */
  CodeHost = 'code-host',
}

/** Who pays for the model, and how. */
export enum Billing {
  /** Your own Claude, ChatGPT or other plan, signed in. */
  OwnPlan = 'own-plan',
  /** Your own API keys, billed by the lab. */
  OwnKeys = 'own-keys',
  /** The product's credits, requests or seats, which include the model. */
  Theirs = 'theirs',
  /** A model on your own machine (Ollama, LM Studio). */
  Local = 'local',
}

/**
 * How far a product does what a feature says, by one rule for every feature:
 *
 * - yes: shipped to everyone who pays for that plan, and documented.
 * - partial: less than the feature's `yes` (its `partial` says what counts), or
 *   only in a beta, preview, experimental setting, early access, TestFlight or
 *   waitlist, which the note names.
 * - no: its docs cover the area and don't offer it, or a product of its kind
 *   can't (a command line has no browser of its own). Where a feature doesn't
 *   apply to its kind, the note says so ("Runs in your terminal"), and a page
 *   leaves the row out.
 * - unknown: not found. Never a guess.
 */
export type Has = 'yes' | 'partial' | 'no' | 'unknown'

export interface Mark {
  has: Has
  /** A few words, as a matrix cell says them: "A Git worktree per task", "Beta", "Linear and GitHub". */
  note?: string
}

const mark =
  (has: Has) =>
  (note?: string): Mark =>
    note === undefined ? { has } : { has, note }

export const yes = mark('yes')
export const partial = mark('partial')
export const no = mark('no')
export const unknown = mark('unknown')

/** What the comparisons compare, in the order the matrix lists them. */
export enum Feature {
  // The work
  Parallel = 'parallel',
  Isolation = 'isolation',
  Sandbox = 'sandbox',
  Setup = 'setup',
  Coordinator = 'coordinator',
  Board = 'board',
  ProjectMemory = 'projectMemory',
  // Review and landing
  AutoReview = 'autoReview',
  CrossLabReview = 'crossLabReview',
  ReviewInApp = 'reviewInApp',
  PullRequests = 'pullRequests',
  MergeQueue = 'mergeQueue',
  // In the window
  Browser = 'browser',
  Terminal = 'terminal',
  Editor = 'editor',
  Canvases = 'canvases',
  Voice = 'voice',
  // Agents and plans
  MultiLab = 'multiLab',
  AnyAgent = 'anyAgent',
  OwnPlans = 'ownPlans',
  AccountSwitch = 'accountSwitch',
  Usage = 'usage',
  Skills = 'skills',
  // Where it runs, and what it sees
  Local = 'local',
  RemoteHosts = 'remoteHosts',
  Cloud = 'cloud',
  Mobile = 'mobile',
  Privacy = 'privacy',
  // How work starts
  Trackers = 'trackers',
  Automations = 'automations',
  ChatIntake = 'chatIntake',
  Api = 'api',
  Imports = 'imports',
  // Together
  Teams = 'teams',
  Enterprise = 'enterprise',
}

export interface FeatureWords {
  /** The matrix's row: short, a fact, no verb where none is needed. */
  label: string
  /** What counts as yes, for whoever fills the database in. */
  yes: string
  /** What counts as partial, where it isn't plain from `yes`. Beta and the like are partial everywhere (Has). */
  partial?: string
  group: 'Work' | 'Review' | 'Window' | 'Agents' | 'Where' | 'Start' | 'Team'
}

export const FEATURES: Record<Feature, FeatureWords> = {
  [Feature.Parallel]: {
    group: 'Work',
    label: 'Several agents at once',
    yes: 'Runs several agents at the same time, each on its own task, and shows them together.',
  },
  [Feature.Isolation]: {
    group: 'Work',
    label: 'Each task in its own checkout',
    yes: 'Gives each task its own copy of the code: a Git worktree, a clone, a container or a VM. The note says which.',
    partial: 'Only when the person asks for one, or only for some tasks.',
  },
  [Feature.Sandbox]: {
    group: 'Work',
    label: 'Agents sandboxed',
    yes: "Agents run contained, so they can't reach the person's other files, or the network beyond what is allowed: a container, a VM or the system's sandbox. The note says which.",
    partial: 'Contained in some cases only, or for some commands. A Git worktree alone is no: it separates files, not processes.',
  },
  [Feature.Setup]: {
    group: 'Work',
    label: 'Sets up each checkout',
    yes: 'Readies each new checkout before the agent starts: installs dependencies, copies env files or runs a setup script. The note says how.',
  },
  [Feature.Coordinator]: {
    group: 'Work',
    label: 'Plans and hands out the work',
    yes: 'Takes one request, splits it into tasks and starts an agent on each, each task in a checkout of its own and followed as a task of its own, without the person starting each one.',
    partial:
      "Splits the work across several agents' sessions that aren't tasks of their own (agent teams in one checkout), or files the tasks for the person to start. Subagents inside one session are no.",
  },
  [Feature.Board]: {
    group: 'Work',
    label: 'A board of every task',
    yes: 'Every task in one view, grouped by state, with what waits to start and what waits for the person (an answer, a review) apart from what runs.',
    partial: 'A list of sessions with a status each.',
  },
  [Feature.ProjectMemory]: {
    group: 'Work',
    label: "Keeps the project's decisions",
    yes: "Keeps notes and decisions from past work, beyond the repository's own files, and gives them to every agent that works on the project, whichever lab made it.",
    partial: 'Such memory for its own agent only. Reading AGENTS.md, CLAUDE.md or rules files alone is no: every agent does.',
  },
  [Feature.AutoReview]: {
    group: 'Review',
    label: 'Reviewed before you see it',
    yes: "An agent reviews each task's work before the person sees it, without being asked, and the work is fixed for what it finds.",
    partial: 'Review on request only, or as comments on a pull request the person then acts on.',
  },
  [Feature.CrossLabReview]: {
    group: 'Review',
    label: 'Reviewed by another lab’s model',
    yes: "The reviewer is a model from another lab than the one that wrote the code (Claude's work by GPT, or the other way), on every task.",
    partial: "Another lab's model can review, but only when the person asks for it. Review by the same lab is no.",
  },
  [Feature.ReviewInApp]: {
    group: 'Review',
    label: 'Diff review in the app',
    yes: 'Read the diff, and comment on it or send it back to the agent, without leaving the product.',
    partial: 'Read the diff only.',
  },
  [Feature.PullRequests]: {
    group: 'Review',
    label: 'Pull requests, checks and merge',
    yes: 'The product itself opens pull requests, shows their checks and merges them. `codeHosts` names the hosts.',
    partial: "Shows a pull request's status, or leaves opening it to the agent.",
  },
  [Feature.MergeQueue]: {
    group: 'Review',
    label: 'Lands changes in order',
    yes: "Merges several pull requests one at a time in an order, or through the host's merge queue.",
    partial: "Turns on the host's auto-merge, with no order of its own.",
  },
  [Feature.Browser]: {
    group: 'Window',
    label: 'Browser preview of the app',
    yes: 'Opens the app being built in a browser inside the product, for the person or the agent to try.',
    partial: "The agent drives the person's own browser through an extension.",
  },
  [Feature.Terminal]: {
    group: 'Window',
    label: 'Terminal',
    yes: 'A terminal inside the product, for the person to run commands in.',
  },
  [Feature.Editor]: {
    group: 'Window',
    label: 'Code editor',
    yes: 'Edit files by hand inside the product, with syntax highlighting.',
    partial: 'Small edits in a diff only.',
  },
  [Feature.Canvases]: {
    group: 'Window',
    label: 'Mockups and diagrams',
    yes: 'Agents draw pages, mockups or diagrams the person can look at and comment on.',
  },
  [Feature.Voice]: {
    group: 'Window',
    label: 'Voice',
    yes: 'Dictate to an agent. The note says where it is transcribed.',
  },
  [Feature.MultiLab]: {
    group: 'Agents',
    label: 'Agents from several labs',
    yes: "Runs agents or models from more than one lab: Anthropic's and OpenAI's at least. The note names them.",
  },
  [Feature.AnyAgent]: {
    group: 'Agents',
    label: 'Any agent you add',
    yes: 'Runs an agent it does not list, from its command (any CLI) or a protocol (ACP).',
  },
  [Feature.OwnPlans]: {
    group: 'Agents',
    label: 'Your own Claude and ChatGPT plans',
    yes: "Runs on the person's own subscriptions (Claude Pro or Max, ChatGPT Plus or Pro), not only API keys or the product's credits.",
    partial: "One lab's plan only.",
  },
  [Feature.AccountSwitch]: {
    group: 'Agents',
    label: 'Carries on with another account',
    yes: 'When one plan or account runs out of usage, carries on with another the person is signed in to, on the same task.',
    partial: 'Several accounts to switch between by hand.',
  },
  [Feature.Usage]: {
    group: 'Agents',
    label: 'Plan usage shown',
    yes: 'Shows how much of each plan or credit balance is used, and when it resets, for the agents it runs.',
    partial: 'For its own credits only, or as a cost per session.',
  },
  [Feature.Skills]: {
    group: 'Agents',
    label: 'Skills and MCP servers, set once',
    yes: 'Set up a skill or an MCP server once and every agent it runs gets it.',
    partial: 'For its own agent only.',
  },
  [Feature.Local]: {
    group: 'Where',
    label: 'Runs on your computer',
    yes: "Agents run on the person's own computer, with the code staying there.",
  },
  [Feature.RemoteHosts]: {
    group: 'Where',
    label: 'Runs on your other machines',
    yes: "From one place, start and follow agents on another machine of the person's: an SSH host, a worker, their own cloud account. Installing the product again on that machine doesn't count.",
  },
  [Feature.Cloud]: {
    group: 'Where',
    label: 'Hosted cloud workspaces',
    yes: "Agents run in the maker's cloud, without the person's computer on.",
  },
  [Feature.Mobile]: {
    group: 'Where',
    label: 'Phone app',
    yes: 'A released phone app to follow and answer agents.',
    partial: 'Beta, or a web page that works on a phone.',
  },
  [Feature.Privacy]: {
    group: 'Where',
    label: 'No account, nothing through its servers',
    yes: "Works with no account with its maker, and the code, prompts and history don't pass through its maker's servers (the model's lab aside).",
    partial: "An account is needed, but the code doesn't pass through its servers.",
  },
  [Feature.Trackers]: {
    group: 'Start',
    label: 'Issues from your tracker',
    yes: 'Takes issues from Linear, Jira, GitHub Issues or another tracker as tasks. The note names them.',
  },
  [Feature.Automations]: {
    group: 'Start',
    label: 'Scheduled and triggered work',
    yes: 'Starts work on a schedule or on an event (a new pull request, an alert), without the person.',
  },
  [Feature.ChatIntake]: {
    group: 'Start',
    label: 'Start work from Slack',
    yes: 'Start a task by asking in Slack, Teams or another chat.',
  },
  [Feature.Api]: {
    group: 'Start',
    label: 'CLI, SDK or MCP to drive it',
    yes: 'A command line, SDK, API or MCP server with which scripts or other agents start and follow its work.',
  },
  [Feature.Imports]: {
    group: 'Start',
    label: 'Brings in work from other tools',
    yes: 'Brings in work started in other tools (their worktrees, branches or sessions) to carry on with. The note names the tools.',
  },
  [Feature.Teams]: {
    group: 'Team',
    label: 'Shared with a team',
    yes: "Teammates see and pick up each other's sessions or tasks.",
    partial: 'Seats and shared billing only.',
  },
  [Feature.Enterprise]: {
    group: 'Team',
    label: 'SSO and admin controls',
    yes: 'SSO, admin controls or audit logs for an organization. The note names which.',
  },
}

export interface Source {
  /** As a link names it: "Conductor docs", "Orca pricing". */
  name: string
  url: string
}

export interface Price {
  /** What costs nothing, or null where nothing does: "Free for one user", "Free and open source". */
  free: string | null
  /** The paid plans, as the maker prices them: "Pro $20 a user a month; Team $60; Enterprise custom". */
  paid: string | null
  /** What else the bill holds: "Model usage billed separately by the lab". */
  note?: string
}

export interface Competitor {
  /** Stable, lower-case, for addresses: /compare/althar-vs-<id>. */
  id: string
  name: string
  /** Earlier names, the latest first. */
  formerly?: string[]
  /** The company, or the person, that makes it. */
  maker: string
  /** Whether a model lab makes or owns it: Anthropic, OpenAI, Google, xAI, ... */
  lab?: string
  /** The product it is part of, by id, where a product has several: the Codex app's is codex. */
  family?: string
  url: string
  repo?: string
  kind: Kind
  status: Status
  /** Why it is in that status, with the date: "Joining Meta; closed to new users since 4 November 2026". */
  statusNote?: string
  /** One plain sentence: what it is, as a person would say it. */
  what: string
  /** Who it suits best, in a line, fairly: what a roundup's "Best for" says. */
  bestFor: string
  /** Facts that set it apart from Althar, either way, each a sentence. The page's "how they differ" is drawn from them. */
  differences: string[]
  license: { open: boolean; name: string }
  platforms: Platform[]
  surfaces: Surface[]
  /** The agents or models it runs, as its own docs name them. */
  agents: string[]
  /** The code hosts it opens pull requests on or reads from: GitHub, GitLab, Bitbucket, Azure DevOps. Empty where none. */
  codeHosts: string[]
  billing: Billing[]
  price: Price
  features: Record<Feature, Mark>
  /** The slugs of Paradev's comparison pages that cover it, under paradev.com/compare/. */
  paradev: string[]
  sources: Source[]
  /** The day its facts were last checked against its sources, YYYY-MM-DD. */
  checked: string
}
