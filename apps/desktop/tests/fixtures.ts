import { isoAfter } from '@althar/testing'
import { ALL_OFF, type FeatureFlag, type FeatureFlags } from '../src/main/preferences/featureFlags'
import type {
  HostReach,
  HostRepository,
  RepositoryOwner,
  AccountSignInState,
  AgentModels,
  AgentStatus,
  AgentTools,
  AutomationDefinition,
  AutomationRun,
  AutomationsSnapshot,
  ChangeSummary,
  ConnectGuide,
  ConnectionCheck,
  ConnectionList,
  ConnectionSummary,
  CoordinatorSnapshot,
  HeardAutomationCard,
  HeardAutomationSummary,
  HeardAutomationView,
  HomeSnapshot,
  InstalledSkill,
  Instructions,
  Load,
  PlanUsage,
  Picture,
  ProjectNote,
  ProjectTracker,
  TrackerContainer,
  ProjectRulesView,
  ProjectRepository,
  TaskFindings,
  TaskLineComments,
  ProjectSummary,
  RepositoryScript,
  SkillReviewCard,
  Runnable,
  Status,
  TaskSummary,
  ThreadItem,
  ThreadSnapshot,
  Unfurl,
  WatchEvent,
  ConnectionInfo,
  WorkspaceFolders,
} from '@althar/contracts'
import { API_VERSION, Api, workspaceLacks, SOCKET_CALLS, socketCanCall } from '@althar/contracts'
import { vi } from 'vitest'

import { type AppPreferences, DEFAULT_PREFERENCES } from '../src/main/preferences/appPreferences'
import { type Client, type ProjectRulesChange, refusedHere } from '../src/renderer/data/client'
import { withChange } from '../src/renderer/features/rules/useRules'
import type { Host, PagesHost } from '../src/renderer/data/Services'
import type { WorkspaceState, WorkspacesHost } from '../src/workspaces/workspaces'
import { ofTheLogs, storeWorkspaceOf } from './storeWorkspace'

/* What the runtime would say, as plain values, and a client that says it. */

export const NOW = '2026-09-29T12:00:00.000Z'

/** An agent's usual sign-in, its first account. */
export const usual = (id: string, signIn: AgentStatus['signIn']): AgentStatus['accounts'][number] => ({
  id,
  name: 'main',
  home: null,
  signIn,
  paidBy: signIn === 'signed_in' ? 'plan' : 'unknown',
  outUntil: null,
  adoptedFrom: null,
})

/** A project's first rules, as the runtime keeps them. */
export const projectRules: ProjectRulesView = {
  projectId: 'p1',
  revision: 1,
  permissions: 'rules',
  allowEverything: false,
  alwaysAsk: ['default-branch', 'force-push', 'many-branches', 'delete-branch', 'deploy', 'outside'],
  never: [],
  alwaysAllow: [],
  commands: [],
  end: null,
  worksIn: 'worktree',
  resolveConflicts: false,
  pushCommits: true,
  postScreenshots: false,
  trustedBots: [],
  suggestedBots: [],
  leadsReachWeb: true,
  usageLimit: 'move',
  rotateAccounts: true,
  accountStrategy: 'most_room',
  onlyAccounts: null,
  branchPattern: null,
  titlePattern: null,
  moveIssues: true,
  linkIssues: true,
  afterMergeReview: 'major',
  repositoryFiles: { writeSkills: false, writeOpenSpec: false, pushProtected: false },
  conventions: [{ repository: 'api', branch: null, title: null, template: null }],
  sandbox: {
    commands: ['bunx playwright', 'node scripts/e2e.ts', 'ps', 'env -i'],
    hosts: ['github.com', 'registry.npmjs.org'],
    edits: { commands: { added: [], removed: [] }, hosts: { added: [], removed: [] } },
  },
  tally: [
    { kind: 'outside', asked: 13, allowed: 13, refused: 0, workedAround: 0 },
    { kind: 'unclear', asked: 0, allowed: 0, refused: 5, workedAround: 4 },
  ],
}

export const agents: ReadonlyArray<AgentStatus> = [
  {
    id: 'claude-code',
    name: 'Claude Code',
    signIn: 'signed_in',
    login: 'claude auth login',
    version: '2.1.263',
    ways: ['browser'],
    accounts: [usual('acc_claude', 'signed_in')],
    addsAccounts: true,
    guide: null,
    installed: true,
    kept: false,
    download: null,
    problem: null,
  },
  {
    id: 'codex',
    name: 'Codex',
    signIn: 'unknown',
    login: 'codex login',
    version: '0.159.3',
    ways: ['browser', 'device'],
    accounts: [usual('acc_codex', 'unknown')],
    addsAccounts: true,
    guide: null,
    installed: true,
    kept: false,
    download: null,
    problem: null,
  },
  {
    id: 'opencode',
    name: 'OpenCode',
    signIn: 'signed_out',
    login: 'opencode auth login',
    version: null,
    ways: [],
    accounts: [usual('acc_opencode', 'signed_out')],
    addsAccounts: true,
    guide: null,
    installed: true,
    kept: false,
    download: { size: '45 MB', installing: false, pinned: null },
    problem: null,
  },
]

/** OpenCode not on this Mac, which Althar can download. */
export const withoutOpenCode: ReadonlyArray<AgentStatus> = agents.map((agent) =>
  agent.id === 'opencode' ? { ...agent, installed: false, signIn: 'unknown', accounts: [usual('acc_opencode', 'unknown')] } : agent,
)

export const status: Status = { apiVersion: API_VERSION, appVersion: '0.0.0', agents }

export const efforts = (...names: ReadonlyArray<string>) => names.map((name) => ({ id: name.toLowerCase().replace(' ', '-'), name }))

/** A model with these effort levels, which starts at medium by itself. */
const offering =
  (levels: ReadonlyArray<{ readonly id: string; readonly name: string }>) =>
  (model: { readonly id: string; readonly name: string; readonly description: string | null }) => ({
    ...model,
    efforts: levels,
    effort: 'medium',
  })

/** What the agents offer: Claude Code's own default first, Codex's models by id, OpenCode still being asked. Claude Code takes images; Codex here doesn't; OpenCode hasn't said. */
export const models: ReadonlyArray<AgentModels> = [
  {
    agentId: 'claude-code',
    models: [
      { id: 'default', name: 'Default (recommended)', description: 'Opus for complex work' },
      { id: 'opus', name: 'Opus', description: null },
      { id: 'sonnet', name: 'Sonnet', description: 'For everyday tasks' },
    ].map(offering(efforts('Low', 'Medium', 'High'))),
    model: 'default',
    effort: 'medium',
    defaults: [],
    blocked: [],
    probing: false,
    images: true,
  },
  {
    agentId: 'codex',
    models: [
      { id: 'gpt-5.2-codex', name: 'gpt-5.2-codex', description: null },
      { id: 'gpt-5.2', name: 'gpt-5.2', description: null },
    ].map(offering(efforts('Low', 'Medium', 'High', 'Extra high'))),
    model: 'gpt-5.2-codex',
    effort: 'medium',
    defaults: [],
    blocked: [],
    probing: false,
    images: false,
  },
  { agentId: 'opencode', models: [], model: null, effort: null, defaults: [], blocked: [], probing: true, images: null },
]

/** A project's repositories as this Mac has them: one plain and one a fork, on GitHub as you, and one on GitLab, not connected. */
export const repositories: ReadonlyArray<ProjectRepository> = [
  {
    id: 'repo_api',
    name: 'kestrel-api',
    path: '/Users/me/code/kestrel-api',
    folder: null,
    branch: 'main',
    host: {
      product: 'github',
      name: 'GitHub',
      instance: null,
      path: 'kestrel/api',
      url: 'https://github.com/kestrel/api',
      account: { login: 'you', state: 'ready' },
    },
    role: 'service',
    fork: null,
    tasks: 1,
    setup: { copy: ['.env'], commands: ['bun install --frozen-lockfile'], by: 'agent' },
  },
  {
    id: 'repo_web',
    name: 'kestrel-web',
    path: '/Users/me/code/kestrel-web',
    folder: null,
    branch: 'main',
    host: {
      product: 'github',
      name: 'GitHub',
      instance: null,
      path: 'you/kestrel-web',
      url: 'https://github.com/you/kestrel-web',
      account: { login: 'you', state: 'ready' },
    },
    role: 'frontend',
    fork: {
      fork: 'you/kestrel-web',
      upstream: 'kestrel/web',
      remote: 'upstream',
      by: 'names',
      target: 'fork',
      canPush: null,
      offer: false,
    },
    tasks: 0,
    setup: null,
  },
  {
    id: 'repo_infra',
    name: 'kestrel-infra',
    path: '/Users/me/code/kestrel-infra',
    folder: null,
    branch: 'trunk',
    host: {
      product: 'gitlab',
      name: 'GitLab',
      instance: null,
      path: 'kestrel-ops/infra',
      url: 'https://gitlab.com/kestrel-ops/infra',
      account: null,
    },
    role: 'infrastructure',
    fork: null,
    tasks: 0,
    setup: null,
  },
]

/** What kestrel runs: its repository's own way, worked out from it, and Storybook, which the person added. */
export const runnables: ReadonlyArray<Runnable> = [
  { id: 'rnbl_dev', name: null, command: 'bun run dev', repository: 'kestrel-api', own: true, from: 'repository' },
  {
    id: 'rnbl_storybook',
    name: 'Storybook',
    command: 'bun --filter @kestrel/ui storybook',
    repository: 'kestrel-api',
    own: false,
    from: 'person',
  },
]

/** kestrel's package.json scripts, the root's and a workspace's. */
export const scripts: ReadonlyArray<RepositoryScript> = [
  { repository: 'kestrel-api', package: 'kestrel', name: 'dev', body: 'vite', command: 'bun run dev' },
  { repository: 'kestrel-api', package: 'kestrel', name: 'test:watch', body: 'vitest', command: 'bun run test:watch' },
  {
    repository: 'kestrel-api',
    package: '@kestrel/ui',
    name: 'storybook',
    body: 'storybook dev',
    command: 'bun --filter @kestrel/ui storybook',
  },
]

export const project: ProjectSummary = {
  id: 'p1',
  name: 'kestrel',
  slug: 'kestrel',
  ink: 'teal',
  lastWorkAt: '2026-10-05T09:00:00.000Z',
  repository: '/code/kestrel',
  repositories: ['kestrel'],
  worktrees: '/Users/me/Althar/kestrel',
  tasks: 1,
  running: 1,
  yours: 0,
  working: 1,
  usageLimit: 'move',
  rotateAccounts: true,
  onlyAccounts: null,
}

export const task: TaskSummary = {
  id: 't1',
  projectId: 'p1',
  title: 'Add a retry',
  slug: 'add-a-retry',
  threadId: 'th1',
  state: 'active',
  branch: 'althar/add-a-retry',
  agentId: 'claude-code',
  waiting: 0,
  createdAt: NOW,
}

const GiB = 1024 ** 3
const MiB = 1024 ** 2

/** This Mac a moment ago, 32 GB of it: the task's lead running its suite, kestrel's coordinator, its default branch running, and Althar itself. */
export const load: Load = {
  cpu: 0.42,
  memoryUsed: 12.5 * GiB,
  memoryTotal: 32 * GiB,
  pressure: 'normal',
  shares: [
    {
      kind: 'task',
      projectId: 'p1',
      project: 'kestrel',
      taskId: 't1',
      threadId: 'th1',
      title: 'Add a retry',
      agent: { id: 'claude-code', name: 'Claude Code' },
      cpu: 0.3,
      memory: 1.5 * GiB,
      processes: 12,
    },
    {
      kind: 'coordinator',
      projectId: 'p1',
      project: 'kestrel',
      taskId: null,
      threadId: null,
      title: null,
      agent: { id: 'codex', name: 'Codex' },
      cpu: 0.02,
      memory: 300 * MiB,
      processes: 1,
    },
    {
      kind: 'run',
      projectId: 'p1',
      project: 'kestrel',
      taskId: null,
      threadId: null,
      title: null,
      agent: null,
      cpu: 0.01,
      memory: 220 * MiB,
      processes: 3,
    },
  ],
  althar: { cpu: 0.015, memory: 700 * MiB, processes: 9 },
  history: [
    { cpu: 0.2, work: 0.1 },
    { cpu: 0.42, work: 0.33 },
  ],
}

let sequence = 0
const next = () => {
  sequence += 1
  return { id: `i${sequence}`, sequence, createdAt: NOW }
}

/** Thread items of each kind, as the runtime gives them. */
export const items = {
  you: (
    text: string,
    input: Extract<ThreadItem, { kind: 'user_message' }>['input'] = { state: 'delivered', interrupting: false },
    links: ReadonlyArray<Unfurl> = [],
    pictures: ReadonlyArray<Picture> = [],
  ): ThreadItem => ({
    ...next(),
    agentId: null,
    kind: 'user_message',
    content: { text, links, pictures, files: [] },
    input,
  }),
  says: (text: string, agentId = 'claude-code', id?: string): ThreadItem => ({
    ...next(),
    ...(id === undefined ? {} : { id }),
    agentId,
    kind: 'agent_message',
    content: { text, pictures: [], files: [] },
  }),
  thinks: (text: string, agentId = 'claude-code'): ThreadItem => ({
    ...next(),
    agentId,
    kind: 'agent_thought',
    content: { text, pictures: [], files: [] },
  }),
  /** A message that hands back pictures or files beside its words. */
  hands: (
    text: string,
    handed: Partial<Pick<Extract<ThreadItem, { kind: 'agent_message' | 'agent_thought' }>['content'], 'pictures' | 'files'>>,
    agentId = 'claude-code',
  ): ThreadItem => ({
    ...next(),
    agentId,
    kind: 'agent_message',
    content: { text, pictures: [], files: [], ...handed },
  }),
  tool: (content: Partial<Extract<ThreadItem, { kind: 'tool_call' }>['content']> = {}, agentId = 'claude-code'): ThreadItem => ({
    ...next(),
    agentId,
    kind: 'tool_call',
    content: {
      title: 'Read checkout.ts',
      toolKind: 'read',
      status: 'completed',
      command: null,
      locations: [],
      declined: false,
      pictures: [],
      files: [],
      output: null,
      exit: null,
      ...content,
    },
  }),
  /** Pictures the lead showed the person (show_pictures), each with its caption. */
  shows: (pictures: Extract<ThreadItem, { kind: 'pictures' }>['content']['pictures'], agentId = 'claude-code'): ThreadItem => ({
    ...next(),
    agentId,
    kind: 'pictures',
    content: { pictures },
  }),
  plan: (entries: ReadonlyArray<{ content: string; status: string }>, agentId = 'claude-code'): ThreadItem => ({
    ...next(),
    agentId,
    kind: 'plan',
    content: { entries },
  }),
  notice: (
    content: Partial<Extract<ThreadItem, { kind: 'notice' }>['content']> & { title: string },
    agentId: string | null = 'claude-code',
  ): ThreadItem => ({ ...next(), agentId, kind: 'notice', content: { source: 'agent', severity: 'info', description: null, ...content } }),
  step: (content: Partial<Extract<ThreadItem, { kind: 'step_result' }>['content']> = {}): ThreadItem => ({
    ...next(),
    agentId: null,
    kind: 'step_result',
    content: {
      step: 'implement',
      round: 0,
      summary: 'Added the retry.',
      verdict: null,
      findings: [],
      built: null,
      evidence: [],
      unverified: null,
      agentId: null,
      change: null,
      ...content,
    },
  }),
  mergeLine: (content: Partial<Extract<ThreadItem, { kind: 'merge_line' }>['content']> = {}): ThreadItem => ({
    ...next(),
    agentId: null,
    kind: 'merge_line',
    content: {
      key: 'github:kestrel/api main',
      branch: null,
      rows: [
        { number: 778, title: 'Follow-up PRs say what they do', url: 'https://github.com/kestrel/api/pull/778', state: 'merged' },
        { number: 783, title: 'The model picker shows a change at once', url: 'https://github.com/kestrel/api/pull/783', state: 'queued' },
        { number: 773, title: 'Board cards show handed-back pictures', url: 'https://github.com/kestrel/api/pull/773', state: 'checks' },
        { number: 779, title: 'A queued task can be held', url: 'https://github.com/kestrel/api/pull/779', state: 'waiting' },
      ],
      ...content,
    },
  }),
  arrival: (content: Partial<Extract<ThreadItem, { kind: 'arrival' }>['content']> = {}): ThreadItem => ({
    ...next(),
    agentId: null,
    kind: 'arrival',
    content: {
      source: 'github',
      kind: 'comment',
      from: 'dana',
      where: 'PR #12',
      text: 'Seconds or a date?',
      verdict: null,
      path: null,
      line: null,
      passed: null,
      failed: null,
      failing: [],
      logs: [],
      url: null,
      outsider: false,
      ...content,
    },
  }),
  question: (content: Partial<Extract<ThreadItem, { kind: 'question' }>['content']> = {}, agentId = 'claude-code'): ThreadItem => ({
    ...next(),
    agentId,
    kind: 'question',
    content: {
      attentionId: 'q1',
      message: 'Which database?',
      toolCallId: null,
      fields: [
        {
          id: 'database',
          question: 'Which database should the cache use?',
          type: 'choice',
          options: [
            { value: 'postgres', label: 'Postgres', note: 'what production runs' },
            { value: 'sqlite', label: 'SQLite' },
          ],
          multiple: false,
          wordsField: 'database_custom',
          required: false,
        },
      ],
      state: 'open',
      answers: null,
      withdrawn: null,
      ...content,
    },
  }),
  card: (content: TaskCardContent, id?: string): ThreadItem => ({
    ...next(),
    ...(id === undefined ? {} : { id }),
    agentId: null,
    kind: 'task',
    content,
  }),
  /** A run of the project Althar started, up at its address unless told otherwise. */
  draft: (content: Partial<Extract<ThreadItem, { kind: 'issue_draft' }>['content']> = {}): ThreadItem => ({
    ...next(),
    agentId: null,
    kind: 'issue_draft',
    content: {
      draftId: 'idr_1',
      product: 'linear',
      tracker: 'Linear',
      container: 'Kestrel',
      title: 'Refunds skip the rate limiter',
      body: 'Charges go through it; **refunds** don’t.',
      labels: ['payments'],
      priority: null,
      state: 'pending',
      error: null,
      issue: null,
      ...content,
    },
  }),
  /** Changes the coordinator proposed to two issues on Linear, waiting on the person. */
  changes: (content: Partial<Extract<ThreadItem, { kind: 'issue_changes' }>['content']> = {}): ThreadItem => ({
    ...next(),
    agentId: null,
    kind: 'issue_changes',
    content: {
      changesId: 'ich_1',
      note: null,
      state: 'pending',
      error: null,
      direct: false,
      issues: [
        {
          product: 'linear',
          tracker: 'Linear',
          key: 'DEV-67',
          url: 'https://linear.app/m/issue/DEV-67',
          title: 'Refunds skip the rate limiter',
          changes: [{ field: 'status', to: 'Done' }],
          applied: null,
          error: null,
        },
        {
          product: 'linear',
          tracker: 'Linear',
          key: 'DEV-142',
          url: 'https://linear.app/m/issue/DEV-142',
          title: 'Nightly export is slow',
          changes: [{ field: 'priority', to: 'Low' }],
          applied: null,
          error: null,
        },
      ],
      ...content,
    },
  }),
  /** A review the lead drafted of ninemate's pull request, from a fork, waiting on the person. */
  review: (content: Partial<Extract<ThreadItem, { kind: 'review_draft' }>['content']> = {}): ThreadItem => ({
    ...next(),
    agentId: null,
    kind: 'review_draft',
    content: {
      draftId: 'rdr_1',
      product: 'github',
      repository: 'kestrel/api',
      number: 1212,
      url: 'https://github.com/kestrel/api/pull/1212',
      title: 'Honour Retry-After on refund webhooks',
      author: 'ninemate',
      outside: true,
      fork: true,
      drafter: 'Claude Code',
      account: 'ada',
      suggested: 'approve',
      verdict: null,
      summary: 'The fix is **right**, but it needs a test.',
      comments: [
        { id: 'c1', path: 'src/retry.ts', line: 41, body: 'Nothing covers the cap.', severity: 'blocking', kept: true },
        { id: 'c2', path: 'src/retry.ts', line: 57, body: 'Nit: seconds.', severity: 'nit', kept: true },
      ],
      state: 'pending',
      error: null,
      review: null,
      ...content,
    },
  }),
  run: (content: Partial<Extract<ThreadItem, { kind: 'run' }>['content']> = {}): ThreadItem => ({
    ...next(),
    agentId: null,
    kind: 'run',
    content: {
      launchId: 'proc_1',
      taskId: 't1',
      where: 'Fix the login timeout',
      command: 'bun run dev',
      url: 'http://localhost:4173/',
      startedAt: NOW,
      ended: null,
      ...content,
    },
  }),
  /** Althar setting up the task's worktree, installing the dependencies its lockfile names, still running unless told otherwise. */
  setup: (content: Partial<Extract<ThreadItem, { kind: 'setup' }>['content']> = {}): ThreadItem => ({
    ...next(),
    agentId: null,
    kind: 'setup',
    content: {
      repository: 'kestrel',
      command: 'bun install --frozen-lockfile',
      kept: false,
      startedAt: NOW,
      ended: null,
      ...content,
    },
  }),
  push: (content: Partial<Extract<ThreadItem, { kind: 'push_request' }>['content']> = {}): ThreadItem => ({
    ...next(),
    agentId: null,
    kind: 'push_request',
    content: {
      url: 'https://github.com/kestrel/api/pull/12',
      where: 'PR #12',
      product: 'github',
      head: 'def4567890',
      commits: [
        { sha: 'abc1234', subject: 'Read Retry-After as seconds' },
        { sha: 'def4567', subject: 'Name the retry option' },
      ],
      count: 2,
      moved: false,
      blocked: null,
      state: 'open',
      settledAt: null,
      ...content,
    },
  }),
  /** An automation's card in the coordinator's thread: proposed, as the coordinator made it, by default. */
  automation: (content: Partial<HeardAutomationCard> = {}, id?: string): ThreadItem => ({
    ...next(),
    ...(id === undefined ? {} : { id }),
    agentId: null,
    kind: 'automation',
    content: {
      automationId: 'auto1',
      definition: definition(),
      was: null,
      ask: null,
      state: 'proposed',
      nextAt: null,
      ...content,
    },
  }),
  /** The coordinator asking to stop a task, from a turn the person didn't start. */
  taskAsk: (content: Partial<Extract<ThreadItem, { kind: 'task_ask' }>['content']> = {}, id?: string): ThreadItem => ({
    ...next(),
    ...(id === undefined ? {} : { id }),
    agentId: null,
    kind: 'task_ask',
    content: {
      taskId: 'task1',
      threadId: 'th-task1',
      slug: 'review-the-importer',
      title: 'Review the importer',
      move: 'stop',
      why: 'Its pull request was closed.',
      state: 'open',
      said: null,
      ...content,
    },
  }),
  /** An agent's change to a setting: made, with Undo, unless said otherwise. */
  setting: (content: Partial<Extract<ThreadItem, { kind: 'setting' }>['content']> = {}, id?: string): ThreadItem => ({
    ...next(),
    ...(id === undefined ? {} : { id }),
    agentId: null,
    kind: 'setting',
    content: {
      changeId: 'change1',
      section: 'althar/plans-and-reviews',
      title: 'Plans and reviews',
      project: null,
      moves: [{ key: 'rounds', label: 'Review rounds', before: '3', after: '5', changes: ['Review rounds: 3 → 5'] }],
      by: { kind: 'coordinator', taskId: null, title: null },
      loosens: false,
      words: null,
      why: null,
      state: 'done',
      said: null,
      ...content,
    },
  }),
}

/** What an automation is: the morning review, of each new pull request, every weekday at 9:00, led by Claude Code. */
export const definition = (overrides: Partial<AutomationDefinition> = {}): AutomationDefinition => ({
  name: 'Morning review',
  prompt: 'Review the pull requests opened since yesterday by anyone but me.',
  schedule: { every: 'week', days: [1, 2, 3, 4, 5], at: '09:00' },
  zone: 'Europe/London',
  lead: { agentId: 'claude-code', model: null, effort: null },
  work: { kind: 'review' },
  allowEverything: true,
  minutes: 45,
  late: 'once',
  ...overrides,
})

/** One of its runs: one that made a review, today at 9:00, by default. */
export const automationRun = (overrides: Partial<AutomationRun> = {}): AutomationRun => ({
  id: 'occ1',
  cause: 'schedule',
  state: 'made',
  dueAt: '2026-09-29T09:00:00.000Z',
  at: '2026-09-29T09:02:00.000Z',
  subject: 'Review #264',
  reason: null,
  task: { id: 't9', threadId: 'th9', title: 'Review #264' },
  ...overrides,
})

/** The morning review as the Automations tab lists it: on, next tomorrow at 9:00. */
export const automationSummary = (overrides: Partial<HeardAutomationSummary> = {}): HeardAutomationSummary => ({
  id: 'auto1',
  projectId: 'p1',
  name: 'Morning review',
  prompt: 'Review the pull requests opened since yesterday by anyone but me.',
  schedule: { every: 'week', days: [1, 2, 3, 4, 5], at: '09:00' },
  work: 'review',
  state: 'on',
  pausedBy: null,
  pauseReason: null,
  nextAt: '2026-09-30T09:00:00.000Z',
  latest: [automationRun()],
  ...overrides,
})

/** A project's automations, for its tab: the morning review alone, by default. */
export const automationsSnapshot = (overrides: Partial<AutomationsSnapshot> = {}): AutomationsSnapshot => ({
  cursor: 6,
  automations: [automationSummary()],
  allPaused: false,
  ...overrides,
})

/** The morning review as its page shows it. */
export const automationView = (overrides: Partial<HeardAutomationView> = {}): HeardAutomationView => ({
  ...automationSummary(),
  definition: definition(),
  postsReviews: false,
  runs: [automationRun()],
  allPaused: false,
  ...overrides,
})

type TaskCardContent = Extract<ThreadItem, { kind: 'task' }>['content']

/** The workspace with the one project, nothing running and nothing waiting, looked at the day before. */
export const home = (overrides: Partial<HomeSnapshot> = {}): HomeSnapshot => ({
  cursor: 1,
  looked: '2026-10-06T18:00:00.000Z',
  since: '2026-10-06T18:00:00.000Z',
  tasks: [],
  calls: [],
  events: [],
  projects: [project],
  ...overrides,
})

/** A task's card as the coordinator's thread has it: planned by default, starting in 20 seconds. */
export const card = (overrides: Partial<TaskCardContent> = {}): TaskCardContent => ({
  taskId: 't1',
  threadId: 'th1',
  title: 'Add a retry',
  slug: 'add-a-retry',
  phase: 'planned',
  kind: 'change',
  plan: {
    id: 'pln1',
    steps: [
      { key: 'implement', agentId: 'claude-code', model: null, skipped: false },
      { key: 'review', agentId: 'codex', model: null, skipped: false },
    ],
    startsAt: new Date(Date.now() + 20_000).toISOString(),
    reason: 'It knows the code.',
    end: null,
  },
  issue: null,
  change: null,
  step: null,
  summary: null,
  lead: 'claude-code',
  leadModel: null,
  leadEffort: null,
  branch: 'althar/add-a-retry',
  startedAt: null,
  waits: null,
  queued: null,
  ...overrides,
})

/** The coordinator's thread, as GetCoordinator gives it: no one working, starting on Claude Code. */
export const coordinatorSnapshot = (overrides: Partial<CoordinatorSnapshot> = {}): CoordinatorSnapshot => ({
  threadId: 'thc',
  cursor: 5,
  project: { id: 'p1', name: 'kestrel' },
  session: null,
  suggested: { agentId: 'claude-code', agentName: 'Claude Code', model: null, effort: null, available: true },
  items: [],
  earlier: false,
  view: { cleared: false, earlierOpen: false, from: null, clearable: false, forgettable: false, version: 1 },
  host: null,
  runnables: [],
  launches: [],
  ...overrides,
})

/** A task's pull request, as last seen: a draft on GitHub, one check failed. */
export const change = (overrides: Partial<ChangeSummary> = {}): ChangeSummary => ({
  product: 'github',
  number: 12,
  title: 'Add a retry',
  url: 'https://github.com/kestrel/api/pull/12',
  state: 'open',
  draft: true,
  noun: 'pull request',
  short: 'PR',
  prefix: '#',
  repository: 'kestrel/api',
  slug: null,
  additions: 12,
  deletions: 3,
  changedFiles: 2,
  head: 'abc123',
  checks: {
    outcome: 'failed',
    passed: 1,
    failed: 1,
    running: 0,
    total: 2,
    failing: ['test'],
    list: [
      { name: 'test', state: 'failed', summary: '2 failed' },
      { name: 'lint', state: 'passed', summary: null },
    ],
  },
  listening: true,
  localHead: null,
  unpushed: 0,
  diverged: null,
  ...overrides,
})

export const snapshot = (overrides: Partial<ThreadSnapshot> = {}): ThreadSnapshot => ({
  threadId: 'th1',
  cursor: 10,
  project: { id: 'p1', name: 'kestrel' },
  host: { product: 'github', name: 'GitHub', webUrl: 'https://github.com', connected: true },
  task: {
    id: 't1',
    title: 'Add a retry',
    description: '',
    request: null,
    slug: 'add-a-retry',
    state: 'active',
    branch: 'althar/add-a-retry',
    worktree: '/w/kestrel',
    baseRef: 'main',
    phase: 'running',
    waits: null,
    queued: null,
    steps: [],
    lead: null,
    step: null,
    stepAt: null,
    startedAt: null,
    settledAt: null,
    issue: null,
    changes: [],
    files: [],
    commits: 0,
    here: [],
    merged: [],
    actions: ['stop', 'abandon'],
    planId: null,
    runnables: [],
    launches: [],
    resolveConflicts: { task: null, project: false },
    allowEverything: { task: false, project: false },
  },
  session: {
    id: 's1',
    agentId: 'claude-code',
    agentName: 'Claude Code',
    state: 'active',
    model: 'opus',
    account: null,
    effort: 'high',
    models: ['opus', 'sonnet'],
    turnRunning: false,
    turnStartedAt: null,
    turnEndedAt: null,
    held: true,
    context: null,
    background: [],
  },
  attention: [],
  items: [],
  earlier: false,
  reports: [],
  ...overrides,
})

export const githubConnection: ConnectionSummary = {
  id: 'conn1',
  product: 'github',
  name: 'GitHub',
  webUrl: 'https://github.com',
  account: { login: 'you', name: 'You' },
  auth: 'device_flow',
  state: 'ready',
}

/** What can be connected here, and what is: GitHub and Linear take a token; nothing connected yet; kestrel's code is on GitHub. */
export const connectionList: ConnectionList = {
  cursor: 2,
  connections: [],
  products: [
    {
      product: 'github',
      service: 'github',
      name: 'GitHub',
      host: true,
      tracker: true,
      hostedUrl: 'https://github.com',
      selfHosted: true,
      browserSignIn: false,
      tokenNeeds: null,
      tokenPrefixes: ['github_pat_', 'ghp_'],
      tokenHelpForKey: null,
      keyChecks: [],
    },
    {
      product: 'linear',
      service: 'linear',
      name: 'Linear',
      host: false,
      tracker: true,
      hostedUrl: 'https://linear.app',
      selfHosted: false,
      workspaces: true,
      browserSignIn: false,
      tokenNeeds: null,
      tokenPrefixes: ['lin_api_'],
      tokenHelpForKey: null,
      keyChecks: [],
    },
  ],
  places: [{ product: 'github', webUrl: 'https://github.com', project: 'kestrel', remote: null, repositories: ['northwind/kestrel-api'] }],
}

/** Where a GitHub token is made for kestrel, filled in. */
export const GITHUB_TOKEN_PAGE =
  'https://github.com/settings/personal-access-tokens/new?name=Althar+for+kestrel&target_name=northwind&expires_in=90&contents=write'

/** What connecting GitHub starts from: kestrel's repository on it, and gh signed in to it as you. */
export const githubGuide: ConnectGuide = {
  service: 'github',
  places: [
    { product: 'github', webUrl: 'https://github.com', project: 'kestrel', remote: 'origin', repositories: ['northwind/kestrel-api'] },
  ],
  clis: [{ product: 'github', webUrl: 'https://github.com', tool: 'gh', account: 'you', scopes: ['repo', 'workflow', 'read:org'] }],
  email: null,
  tokenPages: [{ product: 'github', webUrl: 'https://github.com', url: GITHUB_TOKEN_PAGE }],
}

/** Everything a GitHub connection needs, which it can do; its token has another 30 days to run. */
export const githubCheck: ConnectionCheck = {
  connectionId: 'conn1',
  lines: [
    { need: 'account', state: 'ok', fact: 'you', count: null, reason: null },
    { need: 'reach', state: 'ok', fact: 'northwind', count: null, reason: null },
    { need: 'push', state: 'ok', fact: null, count: null, reason: null },
    { need: 'changes', state: 'ok', fact: null, count: null, reason: null },
    { need: 'checks', state: 'ok', fact: null, count: null, reason: null },
    { need: 'issues', state: 'ok', fact: null, count: null, reason: null },
  ],
  expiresAt: isoAfter(30 * 86_400_000),
  renews: false,
  settings: 'https://github.com/settings/personal-access-tokens',
}

/** A skill the person has installed, and one from GitHub to review. */
export const installedSkill: InstalledSkill = {
  id: 'brainstorming',
  source: 'local',
  description: 'Use before building a new feature or change whose intent or design is not settled yet.',
  license: 'MIT',
  repo: null,
  subpath: null,
  ref: null,
  sha: null,
  treeHash: 'b'.repeat(64),
  review: 'reviewed',
  active: true,
  canRollBack: false,
}

export const skillCard: SkillReviewCard = {
  id: 'release-notes',
  source: { kind: 'github', repo: 'acme/agent-skills', ref: 'HEAD', sha: 'a'.repeat(40), subpath: 'skills/release-notes' },
  treeHash: 'c'.repeat(64),
  name: 'release-notes',
  description: 'Use when writing the notes for a release.',
  license: 'MIT',
  instructions: '---\nname: release-notes\n---\nWrite the notes.\n',
  files: [{ path: 'SKILL.md', bytes: 48, sha256: 'd'.repeat(64), executable: false }],
  findings: [],
  installable: true,
  installed: null,
  changes: [],
}

/** The person's MCP servers and skills, as a profile that reads none has them. */
export const agentTools: AgentTools = {
  enabled: true,
  servers: [],
  skills: [],
  serverSync: { on: false, settle: [], since: [], targets: [], errors: [] },
  skillSync: { on: false, settle: [], since: [], targets: [], errors: [] },
  places: [
    { agent: 'claude', file: '~/.claude.json', folder: '~/.claude/skills' },
    { agent: 'codex', file: '~/.codex/config.toml', folder: '~/.agents/skills' },
    { agent: 'opencode', file: '~/.config/opencode/opencode.json', folder: '~/.config/opencode/skills' },
  ],
  checkedAt: null,
}

/** What a client has that isn't a call: its connection, and what a promise or a printout looks for. */
const NOT_CALLS = new Set(['connection', 'then', 'toJSON'])

/**
 * A client with the calls given, and every other call a mock made the first time it is read, resolving to nothing:
 * the same mock each time after, so a test can still say what it answers, spy on it or ask how it was called.
 */
const callsOnDemand = (given: Partial<Client>): Client => {
  const made = (target: Partial<Client>, name: string | symbol) => {
    const call = typeof name === 'string' && /^[a-z][A-Za-z]*$/.test(name) && !NOT_CALLS.has(name)
    if (!call || name in target) return
    const answersNothing = vi.fn(async () => undefined)
    Reflect.set(target, name, answersNothing)
  }
  return new Proxy(given, {
    get: (target, name) => {
      made(target, name)
      return Reflect.get(target, name)
    },
    // As `vi.spyOn` looks.
    getOwnPropertyDescriptor: (target, name) => {
      made(target, name)
      return Reflect.getOwnPropertyDescriptor(target, name)
    },
  }) as Client
}

/**
 * A thread read as a workspace reads it: an item read again with the same words keeps the id and place it was first read with,
 * and its items are in their order. A fixture made afresh for each read (`vi.fn(async () => thread())`) numbers its
 * items anew each time, and one made once beside them has a number from before theirs, as no workspace does; the window's
 * store, which reads a thread's items beside the screen's own reads and puts them in their order, would take them for
 * other items, or put them elsewhere. Only the fixtures' own numbers (`i1`, `i2`…) are kept so: an id a test names stays
 * as it is, in its place. The client's read passes each call to the one the test gave, its answers one at a time
 * (`mockResolvedValueOnce`) too, and keeps what it answers; what a test makes the client's read answer later
 * (`vi.mocked(client.getThread).mockImplementation`) answers as it says.
 */
const keepItemIds = (client: Client) => {
  const first = new Map<string, Pick<ThreadItem, 'id' | 'sequence'>>()
  const kept = (read: unknown) => {
    if (typeof read !== 'object' || read === null || !('items' in read) || !('threadId' in read) || !Array.isArray(read.items)) return read
    const seen = new Map<string, number>()
    let renumbered = false
    let last = Number.NEGATIVE_INFINITY
    const items = (read.items as ReadonlyArray<ThreadItem>).map((item) => {
      // One a test names is itself; a fixture's own number, by its words without the times in them, which a fixture
      // works out from now, as when a plan starts. The same words twice in one read are two items.
      const named = !/^i\d+$/.test(item.id)
      const words = `${String(read.threadId)} ${item.kind} ${item.agentId} ${JSON.stringify(item.content).replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, 'then')}`
      const times = named ? 0 : (seen.get(words) ?? 0) + 1
      if (!named) seen.set(words, times)
      const key = named ? `${String(read.threadId)} ${item.id}` : `${words} ${times}`
      let was = first.get(key)
      if (was === undefined) {
        // First read, after the one before it in the read.
        was = { id: item.id, sequence: item.sequence > last ? item.sequence : last + 1 }
        first.set(key, was)
      }
      last = Math.max(last, was.sequence)
      if (was.id === item.id && was.sequence === item.sequence) return item
      renumbered = true
      return { ...item, id: was.id, sequence: was.sequence }
    })
    return renumbered ? { ...read, items } : read
  }
  for (const name of ['getThread', 'getCoordinator'] as const) {
    const given = client[name] as (...args: ReadonlyArray<unknown>) => Promise<unknown>
    Reflect.set(
      client,
      name,
      vi.fn(async (...args: ReadonlyArray<unknown>) => kept(await given(...args))),
    )
  }
}

/**
 * A client whose calls resolve with the fixtures, or with nothing where there are none, and whose watch the test
 * drives with `emit`.
 */
export const fakeClient = (overrides: Partial<Client> = {}) => {
  const listeners = new Set<(event: WatchEvent) => void>()
  const watching: Array<import('@althar/contracts').FeedPositions | undefined> = []
  const starts = new Set<() => void>()
  const logs = storeWorkspaceOf(() => client)
  const client: Client = callsOnDemand({
    listProjectWorkers: vi.fn(async () => []),
    listAgentCommands: vi.fn(async () => ({ started: false, said: false, commands: [] })),
    status: vi.fn(async () => status),
    listProjects: vi.fn(async () => ({ cursor: 3, projects: [project] })),
    openProject: vi.fn(async () => project),
    readFolder: vi.fn(async () => ({ kind: 'repository' as const, name: 'kestrel', repositories: [], project: null })),
    lookElsewhere: vi.fn(async () => ({ worktrees: [], setups: [], conversations: [] })),
    findWorkspaceFolders: vi.fn(async () => workspaceFolders),
    getMachine: vi.fn(async () => ({
      system: 'Ubuntu 24.04.1 LTS',
      cores: 8,
      memory: 32 * 1024 ** 3,
      disk: { free: 212 * 1000 ** 3, size: 512 * 1000 ** 3 },
      git: '2.43.0',
    })),
    bringIn: vi.fn(async () => ({ tasks: [], asides: [], setups: 0, histories: 0, failed: [] })),
    placeRepository: vi.fn(async ({ name }: { name: string }) => ({
      name: name.toLowerCase().replace(/[^a-z0-9]+/g, '-'),
      path: `/Users/ada/code/${name.toLowerCase().replace(/[^a-z0-9]+/g, '-')}`,
    })),
    makeRepository: vi.fn(async ({ name }: { name: string }) => ({
      grant: 'grant_made',
      path: `/Users/ada/code/${name.toLowerCase().replace(/[^a-z0-9]+/g, '-')}`,
    })),
    prepareFolder: vi.fn(async ({ grant, path }: { grant: string; path?: string }) => ({
      did: 'started' as const,
      path: path ?? `/Users/ada/code/${grant.replace(/^grant_/, '')}`,
      branch: 'main',
      files: 1,
    })),
    listHostRepositories: vi.fn(async (): Promise<ReadonlyArray<HostRepository>> => []),
    readHostReach: vi.fn(async (): Promise<HostReach> => ({ limited: null })),
    listRepositoryOwners: vi.fn(async (): Promise<ReadonlyArray<RepositoryOwner>> => [{ id: 'ada', name: 'ada', kind: 'user' as const }]),
    cloneRepository: vi.fn(
      async ({ from, folder }: { from: { readonly path: ReadonlyArray<string> } | { readonly url: string }; folder?: string }) => {
        const name = folder ?? ('url' in from ? (from.url.split('/').at(-1) ?? 'repo') : (from.path.at(-1) ?? 'repo')).replace(/\.git$/, '')
        return { grant: `grant_${name}`, path: `/Users/ada/code/${name}` }
      },
    ),
    publishRepository: vi.fn(async (input: { readonly owner: RepositoryOwner; readonly name: string }) => ({
      remote: `${input.owner.id}/${input.name}`,
      webUrl: `https://github.com/${input.owner.id}/${input.name}`,
      branch: 'main',
    })),
    listTasks: vi.fn(async () => ({ cursor: 4, tasks: [task] })),
    getSearchDocuments: vi.fn(async () => ({ documents: [], next: null })),
    getSearchFiles: vi.fn(async () => ({ files: [] })),
    searchTasks: vi.fn(async () => ({ tasks: [] })),
    createTask: vi.fn(async () => task),
    getThread: vi.fn(async () => snapshot()),
    getThreadItem: vi.fn(async ({ itemId }: { itemId: string }) => ({ ...items.says('Read again'), id: itemId })),
    behind: (start) => start(),
    readOutput: vi.fn(async () => ({ text: ' ✓ charges/limit (14)\n ✓ refunds/router (38)\n', dropped: 0 })),
    readBackgroundOutput: vi.fn(async () => ({ text: 'VITE ready in 312 ms\n\n  ➜  Local:   http://localhost:5173/\n', dropped: 0 })),
    readLaunchOutput: vi.fn(async () => ({ text: 'VITE ready in 312 ms\n\n  ➜  Local:   http://localhost:5173/\n', dropped: 0 })),
    readDocument: vi.fn(async ({ path }: { path: string }) => ({
      path,
      body: '# Notes\n\nRefunds share the partner budget.\n',
      bytes: 42,
      lines: 3,
    })),
    // A small table, read whole in its first page.
    readTable: vi.fn(async ({ path }: { path: string }) => ({
      path,
      bytes: 2048,
      head: ['day', 'refunds'],
      rows: [
        ['2026-11-02', '14'],
        ['2026-11-03', '9'],
      ],
      next: null,
    })),
    countTableRows: vi.fn(async () => ({ rows: 2 })),
    listCanvases: vi.fn(async () => []),
    listArtifactsDrawing: vi.fn(async () => []),
    seeCanvas: vi.fn(async () => {}),
    deleteCanvas: vi.fn(async () => {}),
    getCanvas: vi.fn(async () => {
      throw new Error('No canvas')
    }),
    readCanvasText: vi.fn(async () => ({ path: 'README.md', text: '# Canvas', bytes: 8 })),
    getArtifactsPlace: vi.fn(async () => ({ home: null, guess: null })),
    listRepositoryFolders: vi.fn(async () => ({ folders: [], truncated: false })),
    getBoard: vi.fn(async () => ({ cursor: 1, tasks: [], calls: [], settledTotal: 0 })),
    getPins: vi.fn(async (): Promise<ReadonlyArray<string>> => []),
    getOlderSettled: vi.fn(async () => ({ tasks: [] })),
    // A project made in the spring, with nothing merged yet.
    getProjectPulse: vi.fn(async () => ({ since: '2026-03-02T09:00:00.000Z', days: [] })),
    getHome: vi.fn(async () => home()),
    mergeNote: vi.fn(async () => 'Merge them.'),
    listEditors: vi.fn(async () => [
      { id: 'zed', name: 'Zed' },
      { id: 'finder', name: 'Finder' },
    ]),
    getLoad: vi.fn(async () => load),
    getPlaces: vi.fn(async () => ({ busy: 2, configured: 4, atOnce: 4, why: null, waiting: 0 })),
    getWorkers: vi.fn(async () => ({ enabled: false, workers: [] })),
    addWorker: vi.fn(async () => {
      throw new Error('No worker to add here.')
    }),
    createWorkerCode: vi.fn(async () => ({ code: 'althar-worker1.e30', expiresAt: Date.now() + 600_000 })),
    getPlanUsage: vi.fn(async () => ({ accounts: [] })),
    getModelRooms: vi.fn(async () => []),
    getMissedReports: vi.fn(async () => []),
    openInEditor: vi.fn(async () => true),
    openCode: vi.fn(async () => true),
    placeInTask: vi.fn(async () => null),
    placeOfCode: vi.fn(async () => null),
    // Names no code, unless a test says what they name.
    findCode: vi.fn(async ({ messages }: { messages: ReadonlyArray<unknown> }) => ({
      place: { kind: 'task' as const, repositories: [{ slug: 'kestrel', name: 'kestrel', branch: 'althar/retry-the-checkout' }] },
      messages: messages.map(() => ({ found: [] })),
    })),
    readCode: vi.fn(async ({ path }: { path: string }) => ({ path, text: 'const tries = 5\n', from: 1, total: 1, cut: false })),
    getAgentCatalog: vi.fn(async () => ({ revision: 0, items: [], connections: [], problem: null, refreshing: false })),
    saveAcpConnection: vi.fn(async () => 1),
    checkAcpConnection: vi.fn(async () => 1),
    removeAcpConnection: vi.fn(async () => 1),
    getFileDiff: vi.fn(async ({ path }: { path: string }) => ({
      file: { path, from: null, status: 'modified' as const, add: 1, del: 1, binary: false, uncommitted: false },
      lines: [
        { kind: 'hunk' as const, text: '@@ -1 +1 @@' },
        { kind: 'removed' as const, old: 1, text: 'const tries = 3', changed: ['3'] },
        { kind: 'added' as const, new: 1, text: 'const tries = 5', changed: ['5'] },
      ],
      truncated: false,
    })),
    getTaskFindings: vi.fn(async (): Promise<TaskFindings> => ({ findings: [], review: null })),
    // No point but the base offered, and the look kept.
    getDiffRanges: vi.fn(async () => ({ seen: null, rounds: [], answered: false, missing: null })),
    seeTaskDiff: vi.fn(async () => null),
    getLineComments: vi.fn(async (): Promise<TaskLineComments> => ({ comments: [] })),
    startSession: vi.fn(async () => 's1'),
    switchAgent: vi.fn(async () => 's2'),
    getModels: vi.fn(async () => models),
    getAgentTools: vi.fn(async () => agentTools),
    getServerDetail: vi.fn(async ({ name }: { name: string }) => ({ name, runs: '', files: [], tools: null, toolsWhy: null })),
    getSettings: vi.fn(async () => ({
      coAuthor: { on: true, line: 'Co-authored-by: Althar <337922799+AltharAi@users.noreply.github.com>' },
      reviewSeal: { on: true, style: 'ring' as const },
      agentsAtOnce: { count: 4, own: null, machine: { count: 4, cores: 10, memory: 16 } },
      postTeamReviews: false,
      automationsPaused: false,
      folderWait: 'smart' as const,
      plansAndReviews: { countdown: 25, rounds: 3, roundsOut: 'settled' } as const,
      newProjects: {
        usageLimit: 'move',
        rotateAccounts: true,
        accountStrategy: 'most_room',
        end: 'draft',
        pushCommits: true,
        postScreenshots: false,
        resolveConflicts: true,
        moveIssues: true,
        afterMergeReview: 'major',
      } as const,
    })),
    listPresets: vi.fn(async () => []),
    savePreset: vi.fn(async () => ({ name: 'Preset' })),
    runIt: vi.fn(async () => ({ kind: 'ran' as const, trust: 'safe' as const, said: '' })),
    stopRunning: vi.fn(async () => ''),
    applyPreset: vi.fn(async () => ''),
    getAutomations: vi.fn(async () => automationsSnapshot({ automations: [] })),
    getAutomation: vi.fn(async () => ({ cursor: 6, automation: automationView() })),
    makeAutomation: vi.fn(async () => 'auto2'),
    getSettingChanges: vi.fn(async () => []),
    listSkills: vi.fn(async () => ({ enabled: true, skills: [installedSkill] })),
    findSkills: vi.fn(async ({ source }) => ({ repo: source, ref: 'HEAD', sha: 'a'.repeat(40), paths: ['skills/release-notes'] })),
    stageSkill: vi.fn(async () => skillCard),
    approveSkill: vi.fn(async () => ({ ...installedSkill, id: skillCard.id, source: 'github' as const, repo: skillCard.source.repo })),
    checkSkillUpdates: vi.fn(async () => []),
    rollBackSkill: vi.fn(async () => installedSkill),
    getPhoneAccess: vi.fn(async () => ({ origin: null, switchable: true, on: false })),
    setPhoneAccess: vi.fn(async ({ on }: { on: boolean }) => ({
      origin: on ? 'https://studio-mac.local:6769' : null,
      switchable: true,
      on,
    })),
    createPairingCode: vi.fn(async () => ({
      code: 'althar-pairing1.e30',
      link: 'https://althar.ai/pair#1.e30',
      tokenHash: 'a'.repeat(64),
      expiresAt: Date.now() + 5 * 60_000,
      left: 5 * 60_000,
    })),
    getPairingStatus: vi.fn(async () => ({ state: 'waiting' as const, expiresAt: Date.now() + 5 * 60_000 })),
    listClientDevices: vi.fn(async () => ({ clients: [], next: null })),
    getStorageSize: vi.fn(async () => ({ state: 'done' as const, bytes: 3 * 1024 ** 3, approximate: false, unreadable: 0 })),
    getTaskFolders: vi.fn(async () => ({ disk: null, folders: [], measuring: false })),
    cleanUpFolders: vi.fn(async () => ({ freed: 0, failed: 0 })),
    removeTaskFolder: vi.fn(async () => ({ freed: 0, failed: 0 })),
    startAnyway: vi.fn(async () => true),
    setThreadGoal: async () => null,
    undoTurn: vi.fn(async () => ({ prompt: '', messages: [], restored: 0 })),
    getCoordinator: vi.fn(async () => coordinatorSnapshot()),
    startTask: vi.fn(async () => task),
    holdPlan: vi.fn(async () => true),
    moveTask: vi.fn(async () => ({ kind: 'moved' as const })),
    moveTaskTo: vi.fn(async () => ({ kind: 'placed' as const, said: 'Moved.' })),
    workToward: vi.fn(async () => []),
    listConnections: vi.fn(async () => connectionList),
    startSignIn: vi.fn(async () => ({
      flowId: 'flow1',
      kind: 'device' as const,
      userCode: 'ABCD-1234',
      verificationUri: 'https://github.com/login/device',
      expiresAt: NOW,
    })),
    getSignIn: vi.fn(async () => ({ state: 'waiting' as const })),
    connectToken: vi.fn(async () => connectionList.connections[0] ?? githubConnection),
    getConnectGuide: vi.fn(async () => githubGuide),
    findServer: vi.fn(async ({ webUrl }: { webUrl: string }) => ({
      product: null,
      webUrl,
      reason: 'unreachable' as const,
      tokenPage: null,
    })),
    connectCli: vi.fn(async () => githubConnection),
    checkConnection: vi.fn(async () => githubCheck),
    getProjectTracker: vi.fn(async (): Promise<ProjectTracker | null> => null),
    listContainers: vi.fn(async (): Promise<ReadonlyArray<TrackerContainer>> => []),
    getRepositories: vi.fn(async () => repositories),
    createBranch: vi.fn(async ({ branch }: { readonly branch: string }) => branch.trim()),
    getProjectRules: vi.fn(async ({ projectId }: { projectId: string }) => ({ ...projectRules, projectId })),
    getProjectNotes: vi.fn(async (): Promise<ReadonlyArray<ProjectNote>> => []),
    // The person's instructions: none, for every project and the project.
    getInstructions: vi.fn(async ({ projectId }: { readonly projectId?: string } = {}): Promise<ReadonlyArray<Instructions>> => [
      { scope: 'everywhere', body: '', changedAt: null },
      ...(projectId === undefined ? [] : [{ scope: 'project' as const, body: '', changedAt: null }]),
    ]),
    getVocabulary: vi.fn(async () => ['RefundLedger', 'useEffect']),
    setProjectRules: vi.fn(async ({ projectId, ...change }: ProjectRulesChange) => ({
      ...withChange(projectRules, change),
      projectId,
    })),
    addAccount: vi.fn(async (input: { readonly agentId: string; readonly name: string; readonly grant?: string }) => ({
      ...usual('acc_added', 'signed_out'),
      name: input.name,
      home: '/Users/me/Library/Application Support/Althar/accounts/acc_added',
    })),
    findAccounts: vi.fn(async () => [{ grant: 'grant_work', name: 'work', path: '/Users/me/.codex-work', tool: 'codex-profiles' }]),
    signInAccount: vi.fn(async () => ({ line: 'codex login', opened: true })),
    startAccountSignIn: vi.fn(async () => ({ flowId: 'flow_account', state: { state: 'starting' as const } })),
    getAccountSignIn: vi.fn(async (): Promise<AccountSignInState> => ({ state: 'starting' })),
    listIssues: vi.fn(async () => ({ issues: [] })),
    attachPullRequest: vi.fn(async () => ({
      kind: 'attached' as const,
      name: 'PR #1',
      source: 'feature',
      started: false,
      kept: 0,
      own: 0,
    })),
    closePullRequest: vi.fn(async () => ({ branch: null })),
    runProject: vi.fn(async ({ taskId, runnableId }: { taskId: string | null; runnableId?: string }) => ({
      id: 'proc_run',
      taskId,
      runnableId: runnableId ?? 'rnbl_dev',
      where: taskId === null ? 'main' : 'the task',
      command: 'bun run dev',
      url: null,
      startedAt: NOW,
      ended: null,
    })),
    listLaunches: vi.fn(async () => []),
    openTerminal: vi.fn(async (input: { id: string; projectId: string; taskId: string | null; launchId?: string }) => ({
      id: input.id,
      projectId: input.projectId,
      taskId: input.taskId,
      launchId: input.launchId ?? null,
      folder: '/repo',
      where: 'althar',
      title: 'zsh',
      busy: false,
      startedAt: '2026-11-18T23:00:00.000Z',
      exited: null,
    })),
    listTerminals: vi.fn(async () => []),
    attachTerminal: vi.fn(() => () => {}),
    keepRunnable: vi.fn(async () => ({ id: 'rnbl_kept' })),
    getRepositoryScripts: vi.fn(async () => scripts),
    getRunnableRefs: vi.fn(async () => []),
    // What happens now, apart from the logs: listening from the moment it starts, as the runtime's stream does once open.
    watchLive: (listener, onWatching) => {
      watching.push(undefined)
      listeners.add(listener as (event: WatchEvent) => void)
      if (onWatching !== undefined) {
        starts.add(onWatching)
        onWatching()
      }
      return () => {
        listeners.delete(listener as (event: WatchEvent) => void)
        if (onWatching !== undefined) starts.delete(onWatching)
      }
    },
    // The workspace its store reads: the reads above, and the logs the test emits.
    workspace: logs.workspace,
    ...overrides,
  })
  keepItemIds(client)
  return {
    client,
    /** A change of the logs goes to the store, which the feed hears as it does; what happens now, to `watchLive`. */
    emit: (event: WatchEvent) => (ofTheLogs(event) ? logs.emit(event) : listeners.forEach((listener) => listener(event))),
    /** A card's change sent with the card and its project, as a workspace that sends objects does: nothing is read again. */
    emitMoved: logs.emitMoved,
    /** An item's change sent with the item, as a workspace that sends objects does: nothing is read again. */
    emitItem: logs.emitItem,
    /** Where the workspace's order stands, which each read and change emitted is at. */
    cursor: logs.cursor,
    /** The watch broke and started again, as after the runtime restarted: it listens again from now. */
    rewatch: () => starts.forEach((start) => start()),
    listeners,
    watching,
  }
}

/** The app's preferences as a main process would keep them: where each starts, then each change. */
const keptPreferences = (): Pick<Host, 'preferences' | 'setPreference' | 'onPreferences'> => {
  let kept: AppPreferences = DEFAULT_PREFERENCES
  return {
    preferences: vi.fn(async () => kept),
    setPreference: vi.fn(async (key, value) => {
      kept = { ...kept, [key]: value }
      return kept
    }),
    onPreferences: vi.fn(() => () => {}),
  }
}

/** The main process's pages beside the conversations, doing nothing: a test sets what it looks at. */
export const fakePagesHost = (overrides: Partial<PagesHost> = {}): PagesHost => ({
  open: vi.fn(async () => null),
  states: vi.fn(async () => []),
  show: vi.fn(),
  move: vi.fn(async () => {}),
  viewport: vi.fn(async () => {}),
  point: vi.fn(async () => null),
  stopPointing: vi.fn(async () => {}),
  pins: vi.fn(async () => null),
  find: vi.fn(async () => null),
  still: vi.fn(async () => null),
  cover: vi.fn(async () => {}),
  outside: vi.fn(async () => {}),
  dismiss: vi.fn(async () => {}),
  close: vi.fn(async () => {}),
  clear: vi.fn(async () => {}),
  clearAll: vi.fn(async () => {}),
  onState: () => () => {},
  onKey: () => () => {},
  onOpened: () => () => {},
  onClosed: () => () => {},
  ...overrides,
})

/** The feature flags as a host hands them, each off unless given: `set` only where it is a build from source's (`dev`). */
export const featuresHost = (flags: Partial<FeatureFlags> = {}, dev = false): NonNullable<Host['features']> => {
  let now: FeatureFlags = { ...ALL_OFF, ...flags }
  const listeners = new Set<(flags: FeatureFlags) => void>()
  return {
    // Copied each time, as the preload's contextBridge hands it over.
    now: () => ({ ...now }),
    onChange: (listener) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    ...(dev
      ? {
          set: vi.fn(async (flag: FeatureFlag, on: boolean) => {
            now = { ...now, [flag]: on }
            for (const listener of listeners) listener(now)
            return now
          }),
        }
      : {}),
  }
}

/** A host with the person's Althar account on, as a build from source with its feature flag on hands it. */
export const accountsOn = (): Partial<Host> => ({ features: featuresHost({ accounts: true }) })

export const fakeHost = (overrides: Partial<Host> = {}): Host => ({
  ...keptPreferences(),
  platform: 'darwin',
  window: vi.fn(),
  maximized: vi.fn(async () => false),
  onMaximized: vi.fn(() => () => {}),
  sounds: vi.fn(async () => ['Basso', 'Glass', 'Ping', 'Purr']),
  editorPicture: vi.fn(async (id: string) => `data:image/png;base64,${id}`),
  playSound: vi.fn(async () => {}),
  pickFolder: vi.fn(async () => 'grant_picked'),
  pickFolders: vi.fn(async (): Promise<ReadonlyArray<string>> => ['grant_picked']),
  pickPlace: vi.fn(async (): Promise<string | null> => 'grant_place'),
  grantDropped: vi.fn(async () => 'grant_dropped'),
  attach: vi.fn(async (file: File) => ({
    ok: true as const,
    grant: `grant_${file.name}`,
    name: file.name,
    kind: file.type === '' && !file.name.includes('.') ? ('folder' as const) : ('file' as const),
    bytes: file.size,
    entries: file.type === '' && !file.name.includes('.') ? 3 : null,
  })),
  attachPasted: vi.fn(async () => []),
  findRepositories: vi.fn(async () => ({ lookedIn: [], repositories: [] })),
  grantFound: vi.fn(async (id: string) => `grant_${id}`),
  clonePlace: vi.fn(async () => ({ grant: 'grant_code', where: '~/code' })),
  openFolderAccess: vi.fn(async () => true),
  pickClonePlace: vi.fn(async () => ({ grant: 'grant_elsewhere', where: '~/elsewhere' })),
  onOpen: vi.fn(() => () => {}),
  onStoreFailed: vi.fn(() => () => {}),
  showBackup: vi.fn(async () => {}),
  storage: {
    places: vi.fn(async () => ({
      profile: '/home/me/.local/share/althar',
      logs: '/home/me/.local/share/althar/logs',
      worktrees: '/home/me/Althar',
    })),
    show: vi.fn(async () => {}),
  },
  tryAgain: vi.fn(async () => {}),
  appIcon: vi.fn(async () => 'cobalt'),
  setAppIcon: vi.fn(async () => {}),
  edge: vi.fn(async () => ({ place: 'island', notch: true, platform: 'darwin', tray: true })),
  setEdge: vi.fn(async () => {}),
  edgeDrawn: vi.fn(),
  onEdgePointed: vi.fn(() => () => {}),
  edgeSize: vi.fn(),
  openInWindow: vi.fn(),
  clipboardToken: vi.fn(async () => null),
  ...overrides,
})

/** An account's plan usage as the runtime reads it: a Codex account on its plan, its 5-hour window 60% used. */
export const usageAccount = (over: Partial<PlanUsage['accounts'][number]> = {}): PlanUsage['accounts'][number] => ({
  agentId: 'codex',
  agentName: 'Codex',
  accountId: 'acc_codex_work',
  accountName: 'work',
  paidBy: 'plan',
  source: 'agent',
  observedAt: '2026-10-15T10:00:00.000Z',
  plan: 'pro',
  windows: [{ kind: 'five_hour', label: null, usedPercent: 60, resetsAt: '2026-10-15T15:00:00.000Z' }],
  resetWindows: [],
  fault: null,
  noReading: null,
  resetSince: false,
  ...over,
})

/** The usage feed carries, whole. */
export const planUsage = (accounts: PlanUsage['accounts'] = [usageAccount()]): PlanUsage => ({ accounts })

/** A change the runtime's feed reports. */
export const changed = (
  aggregateType: string,
  aggregateId: string,
  threadId: string | null = 'th1',
  projectId: string | null = 'p1',
): WatchEvent => ({
  _tag: 'Changed',
  cursor: 20,
  log: projectId ?? `home_${'1'.repeat(32)}`,
  sequence: 20,
  checkpoint: '2'.repeat(32),
  aggregateType,
  aggregateId,
  projectId,
  threadId,
})

/** Text an agent is still writing, as the runtime streams it. */
export const streamed = (
  itemId: string,
  text: string,
  threadId = 'th1',
  kind: 'agent_message' | 'agent_thought' = 'agent_message',
  agentId = 'claude-code',
  sequence = 1,
): WatchEvent => ({
  _tag: 'Streaming',
  threadId,
  itemId,
  sequence,
  kind,
  agentId,
  text,
})

/**
 * A window on a Linux workspace of its own, reached over SSH (studio): main's word for the window's workspace, and the
 * connection the window has to it, with the calls a workspace says it may make today, which don't take workers out.
 */
export const onLinuxWorkspace = (name = 'studio') => {
  const workspace = { id: `remote_${'5'.repeat(32)}`, name, workspaceId: `home_${'6'.repeat(32)}`, ssh: { target: name } }
  const identity = {
    workspaceId: workspace.workspaceId,
    actorId: `act_${'7'.repeat(32)}`,
    deviceId: `dev_${'8'.repeat(32)}`,
    role: 'socket' as const,
  }
  const state: WorkspaceState = { current: { kind: 'ssh', workspace }, connection: 'connected', identity }
  const off = () => () => undefined
  const workspaces: WorkspacesHost = {
    state: vi.fn(async () => state),
    list: vi.fn(async () => [workspace]),
    overview: vi.fn(async () => ({
      workspaces: [workspace],
      windows: { [workspace.workspaceId]: 'connected' as const },
      projects: {},
      opened: {},
    })),
    inspect: vi.fn(async () => Promise.reject(new Error('Not in this test'))),
    connect: vi.fn(async () => undefined),
    save: vi.fn(async () => undefined),
    open: vi.fn(async () => undefined),
    openNew: vi.fn(async () => undefined),
    rename: vi.fn(async () => undefined),
    change: vi.fn(async () => undefined),
    forget: vi.fn(async () => undefined),
    restore: vi.fn(async () => undefined),
    cancelCheck: vi.fn(async () => undefined),
    reconnect: vi.fn(async () => undefined),
    report: vi.fn(),
    onState: vi.fn(off),
    onOverview: vi.fn(off),
    onOpen: vi.fn(off),
    onProject: vi.fn(off),
    onNewProject: vi.fn(off),
    editors: vi.fn(async () => [
      { id: 'cursor', name: 'Cursor' },
      { id: 'zed', name: 'Zed' },
    ]),
    openInEditor: vi.fn(async () => true),
  }
  return {
    workspaces,
    connection: {
      identity,
      hostDeviceId: identity.deviceId,
      apiVersion: API_VERSION,
      appVersion: 'test',
      positions: { workspaceId: workspace.workspaceId, logs: [{ log: workspace.workspaceId, sequence: 0, checkpoint: null }] },
      calls: SOCKET_CALLS,
    },
  }
}

/**
 * A window's connection to a workspace on another computer, with the calls the
 * workspace says it may make: today's, by default; none said, as a workspace from
 * before it said, where `calls` is null. `has` is every call the workspace has,
 * where it says: fewer than the window knows, for a workspace of an older release.
 */
export const remoteConnection = (calls: ReadonlyArray<string> | null = SOCKET_CALLS, has?: ReadonlyArray<string>): ConnectionInfo => {
  const workspaceId = `home_${'1'.repeat(32)}`
  return {
    identity: { workspaceId, actorId: `act_${'2'.repeat(32)}`, deviceId: `dev_${'3'.repeat(32)}`, role: 'socket' },
    hostDeviceId: `dev_${'3'.repeat(32)}`,
    apiVersion: API_VERSION,
    appVersion: 'fixture',
    positions: { workspaceId, logs: [{ log: workspaceId, sequence: 0, checkpoint: null }] },
    ...(calls === null ? {} : { calls }),
    ...(has === undefined ? {} : { has }),
  }
}

/** Every call the API has, by its tag. */
const API_TAGS: ReadonlySet<string> = new Set(Api.requests.keys())

/**
 * A fake client as a window on another computer's workspace has it: each call the workspace doesn't list for this connection is
 * refused, as the real client refuses it (`refusedHere`, or `workspaceLacks` for one a workspace of an older release doesn't have),
 * so a screen meets what that window meets. Every call the API has, as the fake makes a call only when it is first read.
 */
export const onWorkspaceWindow = (
  overrides: Partial<Client> = {},
  calls: ReadonlyArray<string> = SOCKET_CALLS,
  has?: ReadonlyArray<string>,
) => {
  const fake = fakeClient({ ...overrides, connection: remoteConnection(calls, has) })
  const client = fake.client as unknown as Record<string, unknown>
  for (const tag of API_TAGS) {
    const lacks = has !== undefined && !has.includes(tag) && socketCanCall(tag)
    if (calls.includes(tag) && !lacks) continue
    client[`${tag.slice(0, 1).toLowerCase()}${tag.slice(1)}`] = vi.fn(async () =>
      Promise.reject(lacks ? workspaceLacks(tag) : refusedHere(tag)),
    )
  }
  return fake
}

/** What a workspace on another computer finds where its person keeps code, and where new code goes there. */
export const workspaceFolders: WorkspaceFolders = {
  lookedIn: ['~/code'],
  repositories: [
    { grant: 'grant_site', name: 'site', where: '~/code/site', branch: 'main', worked: 1_700_000_000_000 },
    { grant: 'grant_api', name: 'api', where: '~/code/api', branch: 'main', worked: 1_690_000_000_000 },
  ],
  place: { grant: 'grant_code', where: '~/code' },
}
