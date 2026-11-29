import type {
  ArtifactDrawing,
  AutomationSummary,
  BoardCall,
  BoardTask,
  CanvasDetail,
  CanvasKind,
  CanvasSummary,
  CanvasVersionFacts,
  ProjectSummary,
  ThreadItem,
} from '@althar/contracts'

import type { Client } from '../../src/renderer/data/client'
import {
  automationRun,
  automationsSnapshot,
  automationSummary,
  card,
  connectionList,
  coordinatorSnapshot,
  fakeClient,
  githubConnection,
  home,
  items,
  repositories,
} from '../../tests/fixtures'
import { type LabState, lab } from './state'

/*
 * What the lab's fake runtime says: the phone app's project, its board, its
 * conversation, its automations and its artifacts, moment by moment
 * (state.ts). Which artifacts are new to you is the lab's, not the
 * runtime's: an artifact is new while its latest version came after you last
 * opened it, and opening it, anywhere, sees it.
 */

export const PROJECT = 'p_mobile'
export const COORDINATOR = 'thc_mobile'
export const REPO = 'r_mobile'

const opened = Date.now()
const minutesAgo = (minutes: number) => new Date(opened - minutes * 60_000).toISOString()

/* ---- The artifacts ---------------------------------------------------- */

interface Made {
  readonly id: string
  readonly name: string
  readonly title: string
  readonly kind: CanvasKind
  readonly version: number
  readonly ago: number
  readonly by: CanvasVersionFacts['by']
  readonly note: string
  readonly comments?: number
  readonly text?: string
}

const SHOTS = 'cnv_store_shots'
const ONBOARDING = 'cnv_onboarding'
const SIGN_IN = 'cnv_sign_in'
const FEEDBACK = 'cnv_feedback'
const CRASHES = 'cnv_crashes'
const NOTIFICATIONS = 'cnv_notifications'

const lead = (taskId: string, taskTitle: string): CanvasVersionFacts['by'] => ({
  role: 'lead',
  taskId,
  taskTitle,
  threadId: `th_${taskId}`,
})
const chat = (taskId: string, taskTitle: string): CanvasVersionFacts['by'] => ({
  role: 'chat',
  taskId,
  taskTitle,
  threadId: `th_${taskId}`,
})
const coordinator: CanvasVersionFacts['by'] = { role: 'coordinator', taskId: null, taskTitle: null, threadId: COORDINATOR }

/** Every artifact as it stands before anything new: an hour and more old, all seen. */
const BEFORE: ReadonlyArray<Made> = [
  {
    id: SHOTS,
    name: 'store-screenshots',
    title: 'App Store and Play screenshots',
    kind: 'boards',
    version: 1,
    ago: 70,
    by: chat('t_shots_chat', 'App Store and Play screenshots'),
    note: 'Four directions, five frames each, placeholder headlines',
  },
  {
    id: ONBOARDING,
    name: 'onboarding',
    title: 'Onboarding: three ways in',
    kind: 'boards',
    version: 2,
    ago: 95,
    by: lead('t_onboarding', 'Rework onboarding'),
    note: 'Three directions for the first screens',
    comments: 2,
  },
  {
    id: SIGN_IN,
    name: 'sign-in-flow',
    title: 'Sign-in with a paired Mac',
    kind: 'mermaid',
    version: 1,
    ago: 180,
    by: coordinator,
    note: 'The pairing handshake, step by step',
    text: `sequenceDiagram
  participant Phone
  participant Relay
  participant Mac
  Phone->>Relay: Scan the Mac's code
  Relay->>Mac: Pairing asked
  Mac-->>Phone: Approve on the Mac
  Phone->>Mac: Signed in`,
  },
  {
    id: CRASHES,
    name: 'crash-free',
    title: 'Crash-free sessions by build',
    kind: 'html',
    version: 3,
    ago: 260,
    by: lead('t_crashes', 'Find the beta’s crashes'),
    note: 'Builds 41 to 47',
  },
  {
    id: NOTIFICATIONS,
    name: 'push-copy',
    title: 'Push notification copy',
    kind: 'markdown',
    version: 2,
    ago: 1440,
    by: coordinator,
    note: 'Every push the app sends, with its words',
    text: '# Push notification copy\n\n- **Needs you:** “Store listing asks you to allow a command.”\n- **Ready:** “Rework onboarding is ready to look at.”\n- **Merged:** “#142 merged.”',
  },
]

/** What came in a moment: a new version of one, or an artifact new altogether. */
const NEWER: Readonly<Record<string, Made>> = {
  shots: {
    ...BEFORE[0]!,
    version: 2,
    ago: 1,
    note: 'Headlines written on every frame; B is the one I’d pick',
  },
  onboarding: { ...BEFORE[1]!, version: 3, ago: 6, note: 'C reworked with the welcome video', comments: 0 },
  feedback: {
    id: FEEDBACK,
    name: 'beta-feedback',
    title: 'Beta feedback, week 2',
    kind: 'markdown',
    version: 1,
    ago: 12,
    by: lead('t_feedback', 'Sort the beta’s feedback'),
    note: 'What 31 testers said, grouped',
    text: '# Beta feedback, week 2\n\n31 testers, 54 notes.\n\n## Most asked\n\n1. **Answer from the lock screen** (12)\n2. **Dark icons** (9)\n3. **Find a task by its words** (7)\n\n## Bugs\n\n- Pairing fails on a guest network (4)\n- The board jumps as a card arrives (3)',
  },
}

/** The artifacts in a moment, newest first, and which of them are new to you: those that came since you last looked. */
const madeIn = (s: LabState): { readonly all: ReadonlyArray<Made>; readonly fresh: ReadonlyArray<string> } => {
  const swap = (with_: ReadonlyArray<Made>) => {
    const ids = new Set(with_.map((one) => one.id))
    return [...with_, ...BEFORE.filter((one) => !ids.has(one.id))]
  }
  switch (s.m) {
    case 1:
    case 4:
      return { all: swap([NEWER.shots!]), fresh: [SHOTS] }
    case 2:
      return { all: swap([NEWER.shots!, NEWER.onboarding!, NEWER.feedback!]), fresh: [SHOTS, ONBOARDING, FEEDBACK] }
    default:
      return { all: BEFORE, fresh: [] }
  }
}

/** The artifact whose own chat draws its first version, in the moment where one does. */
export const DRAWING: ArtifactDrawing = {
  taskId: 't_widgets_chat',
  threadId: 'th_widgets_chat',
  projectId: PROJECT,
  title: 'Home screen widgets',
  startedAt: minutesAgo(2),
}

const drawingIn = (s: LabState): ReadonlyArray<ArtifactDrawing> => (s.m === 3 ? [DRAWING] : [])

/** Where the artifacts stand for you, in the moment: those new to you (opened ones aren't), and those still drawing. */
export interface Unseen {
  /** Artifacts whose latest version you haven't opened. */
  readonly fresh: ReadonlySet<string>
  /** Artifacts whose own chat is drawing a first version. */
  readonly drawing: ReadonlySet<string>
}

export const unseenOf = (s: LabState): Unseen => ({
  fresh: new Set(madeIn(s).fresh.filter((id) => !s.seen.has(id))),
  drawing: new Set(drawingIn(s).map((one) => one.taskId)),
})

const factsOf = (one: Made): CanvasVersionFacts => ({
  number: one.version,
  base: one.version > 1 ? one.version - 1 : null,
  title: one.title,
  kind: one.kind,
  entry: one.kind === 'boards' ? 'canvas.json' : one.kind === 'markdown' ? 'README.md' : one.kind === 'html' ? 'index.html' : 'diagram.mmd',
  manifest: `m_${one.id}_${one.version}`,
  entrySha256: `e_${one.id}_${one.version}`,
  note: one.note,
  files: 4,
  bytes: 42_000,
  by: one.by,
  at: minutesAgo(one.ago),
})

const summaryOf = (one: Made): CanvasSummary => ({
  id: one.id,
  projectId: PROJECT,
  name: one.name,
  group: null,
  latest: factsOf(one),
  versions: one.version,
  openComments: one.comments ?? 0,
  archived: false,
  saved:
    one.id === ONBOARDING
      ? {
          repositoryId: REPO,
          repository: 'althar-mobile',
          path: 'design/onboarding/',
          how: 'pr',
          follow: true,
          version: 2,
          commit: 'a1b2c3d',
          pullRequest: null,
          state: 'saved',
          problem: null,
        }
      : null,
  ...(one.by.role === 'chat' ? { chat: { taskId: one.by.taskId ?? '', threadId: one.by.threadId ?? '' } } : {}),
})

/* ---- Pictures of them, as the window keeps one of a page or boards ---- */

const svg = (body: string, dark: boolean) =>
  `data:image/svg+xml;charset=utf-8,${encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 300"><rect width="480" height="300" fill="${dark ? '#24221f' : '#f4f1ea'}"/>${body}</svg>`,
  )}`

/** A phone's frame, as a direction draws it: its headline, a screen. */
const phone = (x: number, ink: string, paper: string, words: boolean) =>
  `<g transform="translate(${x} 40)"><rect width="80" height="170" rx="12" fill="${paper}"/>` +
  (words
    ? `<rect x="10" y="14" width="56" height="9" rx="3" fill="${ink}"/><rect x="10" y="28" width="40" height="9" rx="3" fill="${ink}"/>`
    : `<rect x="10" y="14" width="50" height="6" rx="3" fill="${ink}" opacity=".35"/>`) +
  `<rect x="10" y="50" width="60" height="104" rx="7" fill="#fff" opacity=".9"/><rect x="18" y="62" width="44" height="6" rx="3" fill="#d6d0c4"/><rect x="18" y="76" width="34" height="6" rx="3" fill="#d6d0c4"/><rect x="18" y="128" width="26" height="12" rx="4" fill="#7a3ff0"/></g>`

const PICTURES: Readonly<Record<string, (version: number, dark: boolean) => string>> = {
  [SHOTS]: (version, dark) =>
    svg(
      [
        phone(24, '#1d1b18', '#e9e3d6', version > 1),
        phone(114, '#fff', '#2b3bff', version > 1),
        phone(204, '#1d1b18', '#f2c9a5', version > 1),
        phone(294, '#fff', '#1d1b18', version > 1),
        phone(384, '#1d1b18', '#cfe0d4', version > 1),
      ].join('') + `<rect x="24" y="236" width="140" height="10" rx="4" fill="${dark ? '#8a857b' : '#9a9384'}"/>`,
      dark,
    ),
  [ONBOARDING]: (version, dark) =>
    svg(
      [0, 1, 2]
        .map(
          (i) =>
            `<g transform="translate(${30 + i * 150} 34)"><rect width="120" height="220" rx="14" fill="${dark ? '#34312c' : '#fff'}"/><circle cx="60" cy="70" r="${i === 2 && version > 2 ? 30 : 24}" fill="${['#f2c9a5', '#cfe0d4', '#2b3bff'][i]}"/><rect x="20" y="120" width="80" height="9" rx="3" fill="${dark ? '#d8d2c6' : '#1d1b18'}"/><rect x="28" y="136" width="64" height="6" rx="3" fill="#b8b1a3"/><rect x="20" y="186" width="80" height="18" rx="6" fill="#1d1b18"/></g>`,
        )
        .join(''),
      dark,
    ),
  [CRASHES]: (_version, dark) =>
    svg(
      `<rect x="30" y="30" width="420" height="240" rx="10" fill="${dark ? '#34312c' : '#fff'}"/><rect x="54" y="52" width="150" height="10" rx="4" fill="${dark ? '#d8d2c6' : '#1d1b18'}"/>` +
        [92, 94, 90, 97, 98, 99, 99.4]
          .map(
            (v, i) =>
              `<rect x="${60 + i * 54}" y="${250 - (v - 85) * 10}" width="30" height="${(v - 85) * 10 - 10}" rx="4" fill="${i === 6 ? '#2b3bff' : '#c9c2b3'}"/>`,
          )
          .join(''),
      dark,
    ),
}

/* ---- Its board, conversation and automations ------------------------- */

const task = (overrides: Partial<BoardTask>): BoardTask => ({
  ...card(),
  state: 'active',
  createdAt: minutesAgo(120),
  settledAt: null,
  changed: null,
  here: [],
  plan: null,
  ...overrides,
})

const boardOf = (s: LabState): { tasks: Array<BoardTask>; calls: Array<BoardCall> } => {
  const asks = s.m === 4
  const tasks = [
    task({
      taskId: 't_listing',
      threadId: 'th_t_listing',
      title: 'Store listing for the first beta',
      slug: 'store-listing',
      phase: asks ? 'waiting' : 'running',
      branch: 'althar/store-listing',
      startedAt: minutesAgo(30),
      leadModel: 'claude-opus-5-5',
      summary: 'Writing the description and the privacy answers.',
    }),
    task({
      taskId: 't_onboarding',
      threadId: 'th_t_onboarding',
      title: 'Rework onboarding',
      slug: 'rework-onboarding',
      phase: 'running',
      branch: 'althar/rework-onboarding',
      startedAt: minutesAgo(80),
      leadModel: 'claude-opus-5-5',
    }),
    task({
      taskId: 't_feedback',
      threadId: 'th_t_feedback',
      title: 'Sort the beta’s feedback',
      slug: 'sort-feedback',
      phase: asks ? 'ready' : 'running',
      branch: null,
      kind: 'plain',
      startedAt: minutesAgo(40),
      summary: 'Grouped 54 notes from 31 testers.',
    }),
  ]
  const calls: Array<BoardCall> = asks
    ? [
        {
          id: 'a_listing',
          kind: 'permission',
          title: 'Run eas submit --platform ios',
          reason: 'Publishing always asks.',
          command: 'eas submit --platform ios',
          stuck: null,
          createdAt: minutesAgo(2),
          taskId: 't_listing',
          threadId: 'th_t_listing',
          taskTitle: 'Store listing for the first beta',
          taskSlug: 'store-listing',
        },
      ]
    : []
  return { tasks, calls }
}

let sequence = 0
const at = <T extends ThreadItem>(item: T, minutes: number): T => {
  sequence += 1
  return { ...item, id: `i_lab_${sequence}`, sequence, createdAt: minutesAgo(minutes) }
}

const coordinatorItems = (): ReadonlyArray<ThreadItem> => {
  sequence = 0
  return [
    at(items.you('Where are we on the first beta?'), 40),
    at(
      items.says(
        'Three things are under way: the store listing, the onboarding rework and the beta’s feedback. The screenshots are drawing in their own chat; you’ll see them in Artifacts.',
        'claude-code',
      ),
      39,
    ),
    at(items.you('Sort this week’s feedback too, and tell me what testers ask for most.'), 38),
    at(items.says('Started **Sort the beta’s feedback**. It’ll make an artifact of what it finds.', 'claude-code'), 37),
  ]
}

const automations = (s: LabState): ReadonlyArray<AutomationSummary> => [
  automationSummary({
    id: 'auto_review',
    projectId: PROJECT,
    name: 'Morning review',
    ...(s.m === 4 ? { state: 'paused', pausedBy: 'itself', pauseReason: 'GitHub signed out.' } : { latest: [automationRun()] }),
  }),
]

const project: ProjectSummary = {
  id: PROJECT,
  name: 'althar-mobile',
  slug: 'althar-mobile',
  ink: 'indigo',
  lastWorkAt: minutesAgo(1),
  repository: '/Users/you/Code/althar-mobile',
  repositories: ['althar-mobile'],
  worktrees: '/Users/you/Charrette/althar-mobile',
  tasks: 4,
  running: 2,
  yours: 0,
  working: 2,
  usageLimit: 'move',
  rotateAccounts: false,
  onlyAccounts: null,
  coordinatorThreadId: COORDINATOR,
}

let cursor = 3

export const makeClient = (): Client =>
  fakeClient({
    listProjects: async () => ({ cursor: 3, projects: [project] }),
    openProject: async () => project,
    getHome: async () => home({ looked: minutesAgo(180), since: minutesAgo(180), projects: [project] }),
    getBoard: async () => {
      cursor += 1
      return { cursor, ...boardOf(lab.get()), settledTotal: 12 }
    },
    getCoordinator: async () =>
      coordinatorSnapshot({
        threadId: COORDINATOR,
        project: { id: PROJECT, name: 'althar-mobile' },
        host: { product: 'github', name: 'GitHub', webUrl: 'https://github.com', connected: true },
        items: coordinatorItems() as Array<ThreadItem>,
      }),
    getAutomations: async () => automationsSnapshot({ automations: [...automations(lab.get())] }),
    getRepositories: async () =>
      repositories.slice(0, 1).map((one) => ({ ...one, id: REPO, name: 'althar-mobile', path: '/Users/you/Code/althar-mobile' })),
    listConnections: async () => ({ ...connectionList, connections: [githubConnection] }),
    listCanvases: async () => madeIn(lab.get()).all.map(summaryOf),
    listArtifactsDrawing: async () => drawingIn(lab.get()),
    getCanvas: async (id: string) => {
      const one = madeIn(lab.get()).all.find((made) => made.id === id)
      if (one === undefined) throw new Error('Not drawn yet')
      return {
        summary: summaryOf(one),
        versions: Array.from({ length: one.version }, (_, i) =>
          factsOf({ ...one, version: i + 1, ago: one.ago + (one.version - 1 - i) * 30 }),
        ),
        comments: [],
      } satisfies CanvasDetail
    },
    readCanvasText: async (id: string) => {
      const one = madeIn(lab.get()).all.find((made) => made.id === id)
      const text =
        one?.text ?? JSON.stringify({ pages: [{ name: 'A', boards: [{ name: 'Phone', file: 'a.html', width: 1320, height: 2868 }] }] })
      return { path: one === undefined ? 'canvas.json' : factsOf(one).entry, text, bytes: text.length }
    },
    getArtifactsPlace: async () => ({ home: null, guess: null }),
  } as Partial<Client>).client

/** A picture of an artifact as last drawn, by its version's manifest, as the window keeps one. */
export const pictureOf = (manifest: string): string | null => {
  const found = /^m_(.+)_(\d+)$/.exec(manifest)
  if (found === null) return null
  const draw = PICTURES[found[1] ?? '']
  return draw === undefined ? null : draw(Number(found[2]), lab.get().dark)
}

/** The tabs the window keeps at every load: the phone app's, on its home. */
export const TABS = { open: [PROJECT], places: {}, rooms: { [PROJECT]: 'both' } }
