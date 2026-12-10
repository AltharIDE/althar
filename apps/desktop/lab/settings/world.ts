import type { BoardSnapshot, BoardTask, ProjectRepository, ProjectSummary, ThreadItem, ThreadSnapshot } from '@althar/contracts'

import type { Client } from '../../src/renderer/data/client'
import type { HomesHost, HomeState } from '../../src/homes/homes'
import {
  automationRun,
  automationSummary,
  automationsSnapshot,
  card,
  change,
  connectionList,
  coordinatorSnapshot,
  fakeClient,
  githubConnection,
  home,
  items,
  projectRules,
  repositories as fixtureRepositories,
  snapshot,
} from '../../tests/fixtures'

/*
 * What the lab's fake runtime says to the window: althar, made of its four repositories, with work on its board, a few
 * asides over its coordinator's conversation, and meridian beside it; a worker the window could go to, so the home leads
 * the bar as This Mac. Everything a screen asks for that isn't here, the shared fixtures answer.
 */

export const ALTHAR = 'p_althar'
export const MERIDIAN = 'p_meridian'

export const NOW = Date.now()
const MIN = 60_000
const ago = (minutes: number) => new Date(NOW - minutes * MIN).toISOString()

const BOARD: ReadonlyArray<{ slug: string; title: string; phase: BoardTask['phase']; ago: number; lead?: string; scratch?: boolean }> = [
  { slug: 'window-chrome', title: 'Prototype: window chrome, coordinator bar, settings', phase: 'running', ago: 25 },
  { slug: 'worker-fetches', title: 'A worker fetches, reviews and pushes a task’s code', phase: 'running', ago: 70 },
  { slug: 'compaction-tokens', title: 'Every compaction line says its token counts', phase: 'running', ago: 40, lead: 'codex' },
  { slug: 'load-popover', title: 'Prototype: the load popover shows workers at a glance', phase: 'ready', ago: 90 },
  { slug: 'audit-life', title: 'Audit: a task’s whole life on a worker', phase: 'running', ago: 12, scratch: true },
  { slug: 'audit-moving', title: 'Audit: moving a task to another worker or the home', phase: 'ready', ago: 33, scratch: true },
  { slug: 'free-disk', title: 'Free disk space: delete old worktrees safely', phase: 'ready', ago: 180, scratch: true },
  { slug: 'hi', title: 'Why does the merge queue rerun checks?', phase: 'ready', ago: 600, scratch: true },
]

const taskCard = (task: (typeof BOARD)[number]): BoardTask => ({
  ...card({
    taskId: `t_${task.slug}`,
    threadId: `th_${task.slug}`,
    title: task.title,
    slug: task.slug,
    phase: task.phase,
    kind: task.scratch === true ? 'plain' : 'change',
    branch: `althar/${task.slug}`,
    plan: null,
    change: null,
    step: 'implement',
    lead: task.lead ?? 'claude-code',
    startedAt: ago(task.ago),
  }),
  state: 'open',
  createdAt: ago(task.ago),
  settledAt: null,
  changed: null,
  here: [],
  ...(task.scratch === true
    ? { scratch: true, latest: { at: ago(task.ago), by: 'lead' as const, said: 'Looked through the worker ledger.' } }
    : {}),
})

const REPOS = ['althar', 'althar-mobile', 'althar-cloud', 'althar-brand'] as const

// A project's name and colour as the person last set them, until the page reloads.
const named = new Map<string, { name?: string; ink?: string }>()

const projectOf = (projectId: string): ProjectSummary => {
  const name = projectId === ALTHAR ? 'althar' : 'meridian'
  return {
    id: projectId,
    name: named.get(projectId)?.name ?? name,
    slug: name,
    ink: named.get(projectId)?.ink ?? (projectId === ALTHAR ? 'teal' : 'clay'),
    lastWorkAt: ago(2),
    repository: `/Users/balazs/Projects/charrette-project/${name}`,
    repositories: projectId === ALTHAR ? [...REPOS] : [name],
    worktrees: `/Users/balazs/Charrette/${name}`,
    tasks: projectId === ALTHAR ? BOARD.length : 0,
    running: projectId === ALTHAR ? 3 : 0,
    yours: projectId === ALTHAR ? 1 : 0,
    working: projectId === ALTHAR ? 3 : 0,
    usageLimit: 'move',
    rotateAccounts: false,
    onlyAccounts: null,
    coordinatorThreadId: `thc_${projectId}`,
  } as ProjectSummary
}

const projectsNow = () => [projectOf(ALTHAR), projectOf(MERIDIAN)]

let cursor = 3
const boardOf = (projectId: string): BoardSnapshot => {
  cursor += 1
  return projectId === ALTHAR
    ? { cursor, tasks: BOARD.map(taskCard), calls: [], settledTotal: 777 }
    : { cursor, tasks: [], calls: [], settledTotal: 64 }
}

const said = (who: 'you' | 'lead', text: string, minutes: number): ThreadItem =>
  ({ ...(who === 'you' ? items.you(text) : items.says(text, 'claude-code')), createdAt: ago(minutes) }) as ThreadItem

const COORDINATOR = [
  said('you', 'Right. This markdown file has a list of issues I want to work through, one by one, in order.', 30),
  said(
    'lead',
    'Started **Prototype: window chrome, coordinator bar, settings** on Claude Opus 5.5 at xhigh: directions for each of the eight on one live page.',
    29,
  ),
  said('you', 'And the load popover one, where is it at?', 12),
  said('lead', '**Prototype: the load popover shows workers at a glance** waits on you: three directions to pick from.', 11),
]

/** The pull request item 2 looks at: open and ready, its checks part run, Merge when checks pass pressed. */
const WAITING = change({
  number: 1496,
  title: 'The load popover shows workers at a glance',
  url: 'https://github.com/charrette/althar/pull/1496',
  repository: 'charrette/althar',
  draft: false,
  additions: 412,
  deletions: 96,
  changedFiles: 9,
  head: 'f4c21a9',
  checks: {
    outcome: 'running',
    passed: 4,
    failed: 0,
    running: 3,
    total: 7,
    failing: [],
    list: [
      { name: 'lint', state: 'passed', summary: null },
      { name: 'typecheck', state: 'passed', summary: null },
      { name: 'unit (ui)', state: 'passed', summary: '1,204 passed' },
      { name: 'unit (runtime)', state: 'passed', summary: '2,871 passed' },
      { name: 'unit (desktop)', state: 'running', summary: null },
      { name: 'e2e (macOS)', state: 'running', summary: null },
      { name: 'CodeQL', state: 'running', summary: null },
    ],
  },
  whenGreen: { state: 'waiting', press: 'lab' },
})

const threadOf = (threadId: string): ThreadSnapshot => {
  const task = BOARD.find((one) => `th_${one.slug}` === threadId) ?? BOARD[0]!
  const base = snapshot()
  const waits = task.slug === 'load-popover'
  return snapshot({
    threadId,
    project: { id: ALTHAR, name: 'althar' },
    task: {
      ...base.task,
      id: `t_${task.slug}`,
      title: task.title,
      slug: task.slug,
      branch: `althar/${task.slug}`,
      phase: waits ? 'ready' : task.phase,
      ...(waits
        ? {
            changes: [WAITING],
            shipping: { route: { review: true, far: 'merge' }, at: 'merge' },
            shipRoute: { route: { review: true, far: 'merge' }, reviewable: true, bent: null },
          }
        : {}),
    } as ThreadSnapshot['task'],
  })
}

// Each repository's setup as the person last changed it, until the page reloads; null cleared.
const setupsKept = new Map<string, unknown>()

const repositoriesOf = (projectId: string): ReadonlyArray<ProjectRepository> => {
  const base = fixtureRepositories[0]!
  const names = projectId === ALTHAR ? REPOS : (['meridian'] as const)
  return names
    .map((name, index) => ({
      ...base,
      id: `repo_${name}`,
      name,
      path: index === 0 ? `/Users/balazs/Projects/charrette-project/${name}` : `/Users/balazs/Projects/${name}`,
      branch: 'main',
      defaultBranch: 'main',
      workToward: 'main',
      branches: ['main', 'release/0.10', 'release/host-0.2'],
      host: { ...base.host!, path: `charrette/${name}`, url: `https://github.com/charrette/${name}` },
      setup:
        index === 0
          ? {
              copy: ['.env.local', 'apps/desktop/.env'],
              commands: ['bun install --frozen-lockfile', 'bun run build:contracts'],
              teardown: ['docker compose down --volumes'],
              by: 'agent',
            }
          : index === 2
            ? { copy: [], commands: ['cargo fetch'], by: 'person' }
            : null,
      tasks: index === 0 ? 4 : 0,
    }))
    .map((one) => (setupsKept.has(one.id) ? { ...one, setup: setupsKept.get(one.id) } : one)) as ReadonlyArray<ProjectRepository>
}

/** A call's project, given as its id or in its input. */
const idOf = (input: unknown): string =>
  typeof input === 'string' ? input : ((input as { projectId?: string } | null)?.projectId ?? ALTHAR)
const threadIdOf = (input: unknown): string =>
  typeof input === 'string' ? input : ((input as { threadId?: string } | null)?.threadId ?? '')

/** althar's artifacts: what its leads and its coordinator drew to keep, the newest first. */
const ARTIFACTS: ReadonlyArray<
  readonly [name: string, title: string, kind: string, versions: number, by: string | null, minutes: number, comments: number]
> = [
  ['load-popover', 'Load popover: workers at a glance', 'boards', 4, 'Prototype: the load popover shows workers at a glance', 35, 2],
  ['worker-row', 'A worker’s sidebar row shows its load', 'boards', 3, 'Prototype: a worker’s sidebar row shows its load', 140, 0],
  ['task-life-on-worker', 'A task’s life on a worker', 'mermaid', 2, null, 190, 0],
  ['usage-lobby', 'Usage lobby: grounds and emblems', 'html', 7, 'Prototype: usage and analytics of your work', 600, 1],
  ['merge-queue-reruns', 'Why the merge queue reruns checks', 'markdown', 1, null, 900, 0],
  ['wsl-touchpoints', 'WSL touchpoints in Althar', 'boards', 2, 'Prototype: WSL touchpoints in Althar', 1500, 0],
  ['christmas-icon', 'Althar’s Christmas icon', 'svg', 5, 'Althar’s Christmas icon, first directions', 2900, 3],
  ['store-screenshots', 'App Store and Play screenshots', 'boards', 2, 'App Store and Play screenshots, first directions', 4300, 0],
  ['reviewer-change', 'How a person changes their reviewer', 'html', 3, 'Prototype: how a person changes their reviewer', 5800, 0],
  [
    'triage-checkpoint',
    'Triage checkpoint and question designs',
    'boards',
    6,
    'Prototype: triage checkpoint and question designs',
    8200,
    0,
  ],
  ['coverage-plan', 'Where test coverage is lacking', 'markdown', 1, 'Raise test coverage where it’s lacking', 9900, 0],
  ['relay-protocol', 'The relay’s handshake', 'mermaid', 2, null, 12000, 0],
]

const canvasesOf = (projectId: string) =>
  projectId !== ALTHAR
    ? []
    : ARTIFACTS.map(([name, title, kind, versions, by, minutes, comments], index) => ({
        id: `cnv_${name}`,
        projectId,
        name,
        group: null,
        latest: {
          number: versions,
          base: versions > 1 ? versions - 1 : null,
          title,
          kind,
          entry: kind === 'markdown' ? 'index.md' : kind === 'mermaid' ? 'index.mmd' : kind === 'svg' ? 'index.svg' : 'canvas.json',
          manifest: `m_${name}`,
          entrySha256: `e_${name}`,
          note: null,
          files: 3,
          bytes: 24000,
          by: by === null ? { role: 'coordinator' } : { role: 'lead', taskId: `t_${name}`, taskTitle: by },
          at: ago(minutes),
        },
        versions,
        openComments: comments,
        archived: false,
        saved: index === 3 ? { repository: 'althar', path: 'docs/designs/usage-lobby', state: 'saved' } : null,
        seen: index < 2 ? versions - 1 : versions,
      }))

/** althar's automations: the dependency check that paused itself; with ?autos=2 (M on the bar), the morning review beside it. */
const WEEKDAYS = [1, 2, 3, 4, 5]
const twoAutomations = () =>
  new URLSearchParams(window.location.search).get('autos') === '2' || window.localStorage.getItem('chrome-lab-autos') === '2'
const failed = (days: number, n: number) =>
  automationRun({
    id: `occ_dep_${n}`,
    state: 'failed',
    dueAt: new Date(NOW - days * 86_400_000).toISOString(),
    at: new Date(NOW - days * 86_400_000 + 4 * MIN).toISOString(),
    subject: null,
    reason: 'Althar couldn’t start its task.',
    task: null,
  } as never)
export const AUTOMATIONS = () => [
  automationSummary({
    id: 'auto_deps',
    projectId: ALTHAR,
    name: 'Weekly dependency check',
    prompt: 'Check the dependencies for new releases and security advisories, update what is safe, and open a draft pull request.',
    schedule: { every: 'week', days: [5], at: '16:00' },
    work: 'task',
    state: 'paused',
    pausedBy: 'itself',
    pauseReason: 'Its last 3 runs failed. The last: Althar couldn’t start its task.',
    nextAt: null,
    latest: [
      failed(5, 1),
      failed(12, 2),
      failed(19, 3),
      automationRun({
        id: 'occ_dep_4',
        dueAt: ago(26 * 1440),
        at: ago(26 * 1440 - 3),
        subject: 'Bump vite to 7.2',
        task: { id: 't_vite', threadId: 'th_vite', title: 'Bump vite to 7.2' },
      } as never),
    ],
  } as never),
  ...(twoAutomations()
    ? [
        automationSummary({
          id: 'auto_review',
          projectId: ALTHAR,
          name: 'Morning review',
          prompt: 'Review the pull requests opened since yesterday by anyone but me.',
          schedule: { every: 'week', days: WEEKDAYS, at: '09:00' },
          nextAt: new Date(NOW + 12 * 3_600_000).toISOString(),
          latest: [1, 2, 3, 4, 5].map((day) =>
            automationRun({
              id: `occ_rev_${day}`,
              dueAt: ago(day * 1440),
              at: ago(day * 1440 - 2),
              subject: `Review #${1490 - day}`,
              task: { id: `t_rev${day}`, threadId: `th_rev${day}`, title: `Review #${1490 - day}` },
            } as never),
          ),
        } as never),
      ]
    : []),
]

/** What althar runs, as the person's own list has it: worked out, added by them, kept by agents. */
const RUNNABLES = [
  { id: 'r_dev', name: null, command: 'bun run dev', repository: 'althar', own: true, from: 'repository' },
  { id: 'r_test', name: 'Test', command: 'bun run test', repository: 'althar', own: false, from: 'person' },
  {
    id: 'r_fresh',
    name: 'Althar, fresh profile',
    command: 'cd apps/desktop && ALTHAR_PROFILE="$(mktemp -d -t althar-fresh)" bun run dev',
    repository: 'althar',
    own: false,
    from: 'coordinator',
  },
  {
    id: 'r_thread',
    name: 'Thread lab',
    command: 'cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/thread/vite.config.ts',
    repository: 'althar',
    own: false,
    from: 'agent',
  },
  {
    id: 'r_bar',
    name: 'Conversation bar lab',
    command: 'cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/conversation-bar/vite.config.ts',
    repository: 'althar',
    own: false,
    from: 'agent',
  },
  {
    id: 'r_chrome',
    name: 'Chrome and settings lab',
    command: 'cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/chrome/vite.config.ts',
    repository: 'althar',
    own: false,
    from: 'agent',
  },
  { id: 'r_mobile', name: null, command: 'bun run start', repository: 'althar-mobile', own: false, from: 'repository' },
  {
    id: 'r_ios',
    name: 'Mobile on iOS simulator',
    command: '([ -d .git/modules/vendor/althar ] || rm -rf vendor/althar) && git submodule update --init && npx expo run:ios',
    repository: 'althar-mobile',
    own: false,
    from: 'agent',
  },
  {
    id: 'r_android',
    name: 'Mobile on Android emulator',
    command: '([ -d .git/modules/vendor/althar ] || rm -rf vendor/althar) && git submodule update --init && npx expo run:android',
    repository: 'althar-mobile',
    own: false,
    from: 'agent',
  },
  { id: 'r_cloud', name: 'Cloud worker', command: 'bunx wrangler dev', repository: 'althar-cloud', own: false, from: 'repository' },
  { id: 'r_brand', name: 'Brand site', command: 'bun run dev', repository: 'althar-brand', own: false, from: 'repository' },
] as const

/** What althar's leads run outside their sandbox, and the sites they reach, as many as the person's own rules have. */
const SANDBOX_COMMANDS = [
  'playwright',
  'electron',
  'vitest',
  'node dist/althar.js',
  'bunx vp test run',
  'bunx vp test run --coverage',
  'node scripts/e2e.ts',
  'node dist/althar-host.js',
  'bunx wrangler dev',
  'vp dev',
  'bunx vp test bench --run',
  'bunx vp test run --config vite.realtime.config.ts',
  'bunx vp test run --config vite.agents.config.ts',
  'node relay/main.ts',
  'xcrun simctl',
  'xcodebuild',
  'pod install',
  'bundle exec pod install',
  'xcrun devicectl',
  'xcrun xctrace',
  'emulator',
  'gradle',
  './gradlew',
  'expo run:ios',
  'expo run:android',
  'bunx expo start --dev-client',
  'git submodule',
  'cargo fetch',
  'rm -rf vendor/althar',
  'git submodule update --init',
  'npx expo prebuild -p ios',
  'security find-identity -v -p codesigning',
  '$HOME/.cargo/bin/cargo run -- migrate',
  '$HOME/.cargo/bin/cargo run -- serve',
  'ps',
  'env -i',
  'open',
  'osascript',
  'docker',
  'docker-compose',
  'vite',
  'next dev',
  'next start',
  'astro dev',
  'nuxt dev',
  'storybook dev',
  'webpack serve',
  'react-scripts start',
  'jest',
  'vp test',
  'npm run dev',
  'npm run start',
  'npm run test',
]
const SANDBOX_HOSTS = [
  'github.com',
  'api.github.com',
  'codeload.github.com',
  'raw.githubusercontent.com',
  'objects.githubusercontent.com',
  'release-assets.githubusercontent.com',
  'registry.npmjs.org',
  'crates.io',
  'index.crates.io',
  'static.crates.io',
  'cdn.playwright.dev',
  'playwright.download.prss.microsoft.com',
  'playwright.azureedge.net',
  'nodejs.org',
  'linear.app',
  'api.linear.app',
  'uploads.linear.app',
  'app.clickup.com',
  'api.clickup.com',
  'trello.com',
  'api.trello.com',
]
const RULES = {
  ...projectRules,
  projectId: ALTHAR,
  sandbox: { ...projectRules.sandbox, commands: SANDBOX_COMMANDS, hosts: SANDBOX_HOSTS },
  // A few commands with rules of their own, as a project gathers them.
  commands: [
    { pattern: 'terraform destroy', decision: 'never' },
    { pattern: 'gh pr merge', decision: 'ask' },
    { pattern: 'bun run lint', decision: 'allow', match: 'exact' },
  ],
  tally: [
    { kind: 'credentials', asked: 0, allowed: 0, refused: 2, workedAround: 2 },
    { kind: 'outside', asked: 52, allowed: 47, refused: 20, workedAround: 22 },
    { kind: 'reader', asked: 0, allowed: 0, refused: 362, workedAround: 311 },
    { kind: 'unclear', asked: 3, allowed: 3, refused: 2, workedAround: 2 },
  ],
} as typeof projectRules

export const makeClient = (): Client =>
  fakeClient({
    listProjects: async () => ({ cursor: 3, projects: projectsNow() }),
    openProject: async (input) => projectOf(idOf(input)),
    renameProject: async ({ projectId, name }) => void named.set(projectId, { ...named.get(projectId), name }),
    setProjectInk: async ({ projectId, ink }) => void named.set(projectId, { ...named.get(projectId), ink }),
    getHome: async () => home({ looked: ago(180), since: ago(180), projects: projectsNow() }),
    getBoard: async (input) => boardOf(idOf(input)),
    getCoordinator: async (input) => {
      const projectId = idOf(input)
      return coordinatorSnapshot({
        threadId: `thc_${projectId}`,
        project: { id: projectId, name: projectOf(projectId).name },
        host: { product: 'github', name: 'GitHub', webUrl: 'https://github.com', connected: true },
        items: projectId === ALTHAR ? COORDINATOR : [],
        ...(projectId === ALTHAR ? { runnables: RUNNABLES as never } : {}),
      })
    },
    getThread: async (input) => threadOf(threadIdOf(input)),
    getProjectRules: async (input) => ({ ...RULES, projectId: idOf(input) }),
    getRepositories: async (input) => repositoriesOf(idOf(input)),
    setRepository: async ({ repositoryId, setup }) =>
      void (setup === undefined ? undefined : setupsKept.set(repositoryId, setup === null ? null : { ...setup, by: 'person' })),
    listConnections: async () => ({ ...connectionList, connections: [githubConnection] }),
    listCanvases: async (input) => canvasesOf(idOf(input)) as never,
    getAutomations: async (input) => automationsSnapshot({ automations: idOf(input) === ALTHAR ? AUTOMATIONS() : [] } as never),
  }).client

/** The tabs the window keeps at every load: althar's, on its conversation and board, and meridian's. */
export const TABS = { open: [ALTHAR, MERIDIAN], places: {}, rooms: { [ALTHAR]: 'both', [MERIDIAN]: 'board' } }

/** The window's homes: this Mac, with a worker beside it, so the home leads the bar as This Mac. */
export const makeHomes = (): HomesHost => {
  const studio = { id: `remote_${'5'.repeat(32)}`, name: 'studio', homeId: `home_${'6'.repeat(32)}`, ssh: { target: 'studio' } }
  const state: HomeState = { current: { kind: 'local' }, connection: 'local' } as HomeState
  const off = () => () => undefined
  const nothing = async () => undefined
  return {
    state: async () => state,
    list: async () => [studio],
    overview: async () => ({ homes: [studio], windows: { [studio.homeId]: 'connected' as const }, projects: {}, opened: {} }),
    inspect: async () => Promise.reject(new Error('Not in the lab')),
    connect: nothing,
    save: nothing,
    open: nothing,
    openNew: nothing,
    rename: nothing,
    change: nothing,
    forget: nothing,
    restore: nothing,
    cancelCheck: nothing,
    reconnect: nothing,
    report: () => undefined,
    onState: off,
    onOverview: off,
    onOpen: off,
    onProject: off,
    onNewProject: off,
  } as unknown as HomesHost
}

/** Where the window keeps Althar's own tab's news (features/news/store.ts). */
export const NEWS = 'althar.news'
