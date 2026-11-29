import type {
  ArtifactDrawing,
  CanvasDetail,
  CanvasSummary,
  CanvasVersionFacts,
  ProjectSummary,
  ThreadItem,
  ThreadSnapshot,
} from '@althar/contracts'

import type { Client } from '../../src/renderer/data/client'
import {
  connectionList,
  coordinatorSnapshot,
  fakeClient,
  githubConnection,
  home,
  items,
  repositories,
  snapshot,
} from '../../tests/fixtures'
import { type LabState, lab } from './state'

/*
 * What the lab's fake runtime says. The person asked the coordinator for
 * first directions for the phone app's App Store and Play screenshots; it
 * started an artifact (start_artifact), whose own chat draws it. In a lead's
 * thread, the lead of the store listing's task started the same artifact.
 * Moment by moment (state.ts): 1, its chat is drawing it, nothing published;
 * 2, v1 is published, four directions on boards; 3, later, v2, with the
 * headlines written, after the person talked to it; 4, the person talks to
 * it from where they are.
 */

export const PROJECT = 'p_mobile'
export const COORDINATOR = 'thc_mobile'
export const LEAD_TASK = 't_listing'
export const LEAD_THREAD = 'th_listing'
export const CHAT_TASK = 't_shots_chat'
export const CHAT_THREAD = 'th_shots_chat'
export const CANVAS = 'cnv_store_shots'
export const REPO = 'r_mobile'

export const TITLE = 'App Store and Play screenshots: first directions'

const opened = Date.now()
const minutesAgo = (minutes: number) => new Date(opened - minutes * 60_000).toISOString()

/* ---- The artifact itself ---------------------------------------------- */

export interface Way {
  readonly key: 'a' | 'b' | 'c' | 'd'
  readonly name: string
}

/** Its directions, a page of boards each: the frames at the stores' sizes. */
export const WAYS: ReadonlyArray<Way> = [
  { key: 'a', name: 'Calm paper' },
  { key: 'b', name: 'Big type on cobalt' },
  { key: 'c', name: 'Full bleed' },
  { key: 'd', name: 'One story at night' },
]

/** The frames each direction has, by their headline once written. */
export const HEADLINES = [
  'See what needs you',
  'Answer from anywhere',
  'Every task at a glance',
  'Merge once it’s green',
  'Your coordinator, in your pocket',
] as const

/** The artifact as the thread shows it, at a moment: what its chat is doing, its latest version and what it said. */
export interface ArtifactNow {
  /** Its latest version; 0 while its chat draws the first. */
  readonly version: number
  /** Its chat is at work: on the first version, or on the next. */
  readonly drawing: boolean
  /** The latest version's own line: what it is, or what changed. */
  readonly note: string | null
  /** When its latest version came, or how long its chat has drawn the first. */
  readonly when: string
  /** What its chat is at right now, while it works: the step its turn shows. */
  readonly now: string | null
  /** What its chat last said, in a line. */
  readonly said: string | null
  /** Words the person sent it from the thread, in this moment. */
  readonly you: string | null
  /** v2 on: the headlines are written, and the chat says which it would pick. */
  readonly written: boolean
  /** The direction its chat would pick, once it says. */
  readonly pick: Way['key'] | null
}

const NOTES = {
  1: 'Four directions, five frames each at iPhone 6.9″, placeholder headlines',
  2: 'Headlines written on every frame; B is the one I’d pick',
} as const

const SAID = {
  1: 'v1 is up: four directions, five frames each, built from the app’s real screens, with placeholder headlines.',
  2: 'v2 has the headlines on every frame. I’d pick B: the big type reads at thumbnail size, where the store shows them.',
  answering: 'On it: B’s headlines a size bigger, and D on the dark screens. v3 in a few minutes.',
} as const

export const TALKED = 'Make B’s headlines a size bigger, and try D on the dark screens.'

export const nowOf = (s: Pick<LabState, 'm' | 'sent' | 'd'>): ArtifactNow => {
  // What the person sent its chat, from the thread or its room: moment 4 starts with it sent.
  const you = s.sent ?? (s.m === 3 ? TALKED : null)
  switch (s.m) {
    case 0:
      return {
        version: 0,
        drawing: true,
        note: null,
        when: '2 min',
        now: 'Reading the phone app’s screens',
        said: 'Starting from the app’s real screens, colours and type.',
        you: s.sent,
        written: false,
        pick: null,
      }
    case 1:
      return {
        version: 1,
        drawing: false,
        note: NOTES[1],
        when: 'just now',
        now: null,
        said: SAID[1],
        you: null,
        written: false,
        pick: null,
      }
    default: {
      const talking = s.m === 3 || you !== null
      return {
        version: 2,
        drawing: talking && you !== null,
        note: NOTES[2],
        when: s.m === 2 ? '1 min ago' : '6 min ago',
        now: talking && you !== null ? 'Setting B’s headlines a size up' : null,
        said: talking && you !== null ? SAID.answering : SAID[2],
        you: talking ? you : null,
        written: true,
        pick: 'b',
      }
    }
  }
}

const facts = (version: number): CanvasVersionFacts => ({
  number: version,
  base: version > 1 ? version - 1 : null,
  title: TITLE,
  kind: 'boards',
  entry: 'canvas.json',
  manifest: `m_store_${version}`,
  entrySha256: `e_store_${version}`,
  note: version === 1 ? NOTES[1] : NOTES[2],
  files: 21,
  bytes: 184_000,
  by: { role: 'chat', taskId: CHAT_TASK, taskTitle: TITLE, threadId: CHAT_THREAD },
  at: minutesAgo(version === 1 ? 12 : 1),
})

const versionsOf = (s: LabState) => (s.m === 0 ? [] : s.m === 1 ? [1] : [1, 2])

const summaryOf = (s: LabState): CanvasSummary | null => {
  const all = versionsOf(s)
  const latest = all.at(-1)
  if (latest === undefined) return null
  return {
    id: CANVAS,
    projectId: PROJECT,
    name: 'store-screenshots',
    group: null,
    latest: facts(latest),
    versions: all.length,
    openComments: 0,
    archived: false,
    saved: null,
    chat: { taskId: CHAT_TASK, threadId: CHAT_THREAD },
  }
}

/** Its boards, as canvas.json says them: a page a direction, a board a frame. */
const boardsText = () =>
  JSON.stringify({
    pages: WAYS.map((way) => ({
      name: `${way.key.toUpperCase()} · ${way.name}`,
      boards: HEADLINES.map((_, i) => ({ name: `iPhone ${i + 1}`, file: `${way.key}/${i + 1}.html`, width: 1320, height: 2868 })),
    })),
  })

/* ---- Threads ----------------------------------------------------------- */

let sequence = 0
const stamp = (minutes: number) => {
  sequence += 1
  return { id: `i_lab_${sequence}`, sequence, createdAt: minutesAgo(minutes) }
}
const at = <T extends ThreadItem>(item: T, minutes: number): T => ({ ...item, ...stamp(minutes) })

const you = (text: string, ago: number) => at(items.you(text), ago)
const says = (text: string, ago: number) => at(items.says(text, 'claude-code'), ago)
const tool = (title: string, ago: number, toolKind: 'read' | 'edit' | 'other' | 'search' = 'read', running = false) =>
  at(items.tool({ title, toolKind, status: running ? 'in_progress' : 'completed' }), ago)
const thinks = (text: string, ago: number) => at(items.thinks(text), ago)

/**
 * The artifact in a thread: the lab speaks it as a canvas line, which kit.ts draws as the direction has it. In the app it
 * would be an item of its own that Althar posts as start_artifact returns, and keeps current, as it does a task's card.
 */
const artifact = (version: number, ago: number): ThreadItem =>
  at(
    {
      id: '',
      sequence: 0,
      createdAt: '',
      agentId: 'claude-code',
      kind: 'canvas',
      content: {
        canvasId: CANVAS,
        name: 'store-screenshots',
        title: TITLE,
        canvasKind: 'boards',
        version,
        note: null,
        action: 'published',
        open: false,
      },
    } as ThreadItem,
    ago,
  )

const ASKED =
  'Start an artifact with first directions for the phone app’s App Store and Play screenshots, for the first beta. Use the app’s real screens.'

const COORDINATOR_SAID = `I’ve started an artifact, **${TITLE}**. Claude Opus 5.5 draws it at xhigh effort.

- **What it’ll show:** 3–4 directions for the screenshot set, side by side. Each is a full set of about 5–6 frames at the stores’ sizes: iPhone 6.9″ and an Android phone.
- **What it’s built from:** the phone app’s real screens, colours and type, with placeholder headlines until you work on the copy together. It also says which direction it would pick.
- **What it leaves out:** the first beta is mostly for reading, so the story doesn’t depend on answering asks from the phone.`

/** B: each version arrives in the thread that started it, as a picture of its own. */
const arrives = (s: LabState) => s.d === 'b' && s.m >= 2

const coordinatorItems = (s: LabState): ReadonlyArray<ThreadItem> => {
  sequence = 0
  const latest = s.m === 0 ? 0 : s.m === 1 ? 1 : 2
  return [
    you('Can you check what’s left in the TestFlight checklist?', 64),
    says('Two things: the export compliance answer and the beta’s description. The build itself is through review.', 63),
    you(ASKED, 14),
    thinks('A thing to look at, not work in the repository: an artifact, drawn by a Claude model.', 14),
    tool('list_models', 14, 'other'),
    tool(`start_artifact ${TITLE}`, 14, 'other'),
    says(COORDINATOR_SAID, 13),
    // B keeps v1 where it started; A, C and D keep one item current, at its latest.
    artifact(arrives(s) ? 1 : latest, 13),
    ...(s.m >= 2
      ? [
          you('Which privacy answers does the beta need?', 4),
          says(
            'Three: no tracking, the sign-in email as linked to the person, and crash logs as not linked. I’ve put them in the listing task’s brief.',
            3,
          ),
          ...(arrives(s) ? [artifact(2, 1)] : []),
        ]
      : []),
  ]
}

const LEAD_SAID = `I’ve started an artifact for the screenshots, **${TITLE}**, drawn in its own chat while I write the description and the privacy answers.`

const leadItems = (s: LabState): ReadonlyArray<ThreadItem> => {
  sequence = 0
  const latest = s.m === 0 ? 0 : s.m === 1 ? 1 : 2
  return [
    you('Get the store listing ready for the first beta: description, privacy answers and screenshots.', 30),
    thinks('Screenshots are a thing to look at: an artifact of their own, while I write.', 16),
    tool('Read app.json', 16),
    tool('Read docs/beta.md', 16),
    tool(`start_artifact ${TITLE}`, 15, 'other'),
    says(LEAD_SAID, 14),
    artifact(arrives(s) ? 1 : latest, 14),
    ...(s.m >= 1
      ? [
          tool('Write store/description.md', 8, 'edit'),
          tool('Write store/privacy.md', 6, 'edit'),
          says(
            'The description is in `store/description.md`: 3 short paragraphs, under the App Store’s 4,000 characters. The privacy answers are in `store/privacy.md`.',
            5,
          ),
        ]
      : []),
    ...(arrives(s) ? [artifact(2, 1)] : []),
  ]
}

/** The artifact's own chat, which draws it. */
const chatItems = (s: LabState): { readonly items: ReadonlyArray<ThreadItem>; readonly running: boolean } => {
  sequence = 0
  const now = nowOf(s)
  const opening = [
    you(ASKED, 13),
    thinks('Five frames a direction; read the screens first so every frame is the real app.', 13),
    tool('Read app/(tabs)/needs-you.tsx', 13),
    tool('Read app/(tabs)/tasks.tsx', 12),
    tool('Read theme/colors.ts', 12, 'read', s.m === 0),
  ]
  if (s.m === 0) return { items: s.sent === null ? opening : [...opening, you(s.sent, 0)], running: true }
  const first = [...opening, tool('Write store-shots/canvas.json', 12, 'edit'), at(canvasPublished(1), 12), says(SAID[1], 12)]
  if (s.m === 1) return { items: first, running: false }
  const second = [
    ...first,
    you('Write real headlines on every frame, and say which direction you’d pick.', 3),
    at(canvasPublished(2), 1),
    says(SAID[2], 1),
  ]
  if (now.you === null) return { items: second, running: false }
  return { items: [...second, you(now.you, 0), thinks('Bigger type on B, D on the dark theme.', 0)], running: true }
}

const canvasPublished = (version: number): ThreadItem =>
  ({
    id: '',
    sequence: 0,
    createdAt: '',
    agentId: 'claude-code',
    kind: 'canvas',
    // The chat's own lines name the version it drew: in the room, kit.ts leaves them the app's own.
    content: {
      canvasId: CANVAS,
      name: 'store-screenshots',
      title: TITLE,
      canvasKind: 'boards',
      version,
      note: version === 1 ? NOTES[1] : NOTES[2],
      action: 'published',
      open: false,
    },
  }) as ThreadItem

/* ---- The project, and the client the app reads ----------------------- */

const project: ProjectSummary = {
  id: PROJECT,
  name: 'althar-mobile',
  slug: 'althar-mobile',
  ink: 'indigo',
  lastWorkAt: minutesAgo(1),
  repository: '/Users/you/Code/althar-mobile',
  repositories: ['althar-mobile'],
  worktrees: '/Users/you/Charrette/althar-mobile',
  tasks: 3,
  running: 1,
  yours: 0,
  working: 1,
  usageLimit: 'move',
  rotateAccounts: false,
  onlyAccounts: null,
  coordinatorThreadId: COORDINATOR,
}

let cursor = 3

const leadThread = (): ThreadSnapshot => {
  const s = lab.get()
  const base = snapshot()
  cursor += 1
  const all = leadItems(s)
  return snapshot({
    threadId: LEAD_THREAD,
    cursor,
    project: { id: PROJECT, name: 'althar-mobile' },
    task: {
      ...base.task,
      id: LEAD_TASK,
      title: 'Store listing for the first beta',
      slug: 'store-listing-for-the-first-beta',
      branch: 'althar/store-listing-for-the-first-beta',
      worktree: '/Users/you/Charrette/althar-mobile/store-listing',
      phase: 'running',
      steps: [{ key: 'implement', agentId: 'claude-code', model: 'claude-opus-5-5', skipped: false }],
      lead: { agentId: 'claude-code', model: 'claude-opus-5-5', account: null },
      startedAt: minutesAgo(30),
    },
    session: {
      ...(base.session as NonNullable<ThreadSnapshot['session']>),
      model: 'claude-opus-5-5',
      turnRunning: true,
      turnStartedAt: minutesAgo(16),
      turnEndedAt: null,
    },
    items: all as Array<ThreadItem>,
  })
}

const chatThread = (): ThreadSnapshot => {
  const s = lab.get()
  const base = snapshot()
  const chat = chatItems(s)
  cursor += 1
  return snapshot({
    threadId: CHAT_THREAD,
    cursor,
    project: { id: PROJECT, name: 'althar-mobile' },
    task: {
      ...base.task,
      id: CHAT_TASK,
      title: TITLE,
      slug: 'store-screenshots',
      scratch: true,
      artifact: { canvasId: s.m === 0 ? null : CANVAS },
      kind: 'plain',
      branch: null,
      worktree: null,
      phase: chat.running ? 'running' : 'ready',
      steps: [{ key: 'implement', agentId: 'claude-code', model: 'claude-opus-5-5', effort: 'xhigh', skipped: false }],
      lead: { agentId: 'claude-code', model: 'claude-opus-5-5', account: null },
      startedAt: minutesAgo(13),
    },
    session: {
      ...(base.session as NonNullable<ThreadSnapshot['session']>),
      model: 'claude-opus-5-5',
      effort: 'xhigh',
      turnRunning: chat.running,
      turnStartedAt: chat.running ? minutesAgo(s.m === 0 ? 2 : 0.2) : null,
      turnEndedAt: chat.running ? null : (chat.items.at(-1)?.createdAt ?? null),
    },
    items: chat.items as Array<ThreadItem>,
  } as Partial<ThreadSnapshot>)
}

const drawingOf = (s: LabState): ReadonlyArray<ArtifactDrawing> =>
  s.m === 0 ? [{ taskId: CHAT_TASK, threadId: CHAT_THREAD, projectId: PROJECT, title: TITLE, startedAt: minutesAgo(2) }] : []

export const makeClient = (): Client =>
  fakeClient({
    listProjects: async () => ({ cursor: 3, projects: [project] }),
    openProject: async () => project,
    getHome: async () => home({ looked: minutesAgo(180), since: minutesAgo(180), projects: [project] }),
    getBoard: async () => ({ cursor: 3, tasks: [], calls: [], settledTotal: 12 }),
    getCoordinator: async () =>
      coordinatorSnapshot({
        threadId: COORDINATOR,
        project: { id: PROJECT, name: 'althar-mobile' },
        host: { product: 'github', name: 'GitHub', webUrl: 'https://github.com', connected: true },
        items: coordinatorItems(lab.get()) as Array<ThreadItem>,
      }),
    getThread: async (threadId) => (threadId === LEAD_THREAD ? leadThread() : chatThread()),
    getRepositories: async () =>
      repositories.slice(0, 1).map((one) => ({ ...one, id: REPO, name: 'althar-mobile', path: '/Users/you/Code/althar-mobile' })),
    listConnections: async () => ({ ...connectionList, connections: [githubConnection] }),
    listCanvases: async () => {
      const one = summaryOf(lab.get())
      return one === null ? [] : [one]
    },
    listArtifactsDrawing: async () => drawingOf(lab.get()),
    getCanvas: async () => {
      const s = lab.get()
      const summary = summaryOf(s)
      if (summary === null) throw new Error('Not drawn yet')
      return { summary, versions: versionsOf(s).map(facts), comments: [] } satisfies CanvasDetail
    },
    readCanvasText: async () => {
      const text = boardsText()
      return { path: 'canvas.json', text, bytes: text.length }
    },
    getArtifactsPlace: async () => ({ home: null, guess: null }),
  }).client

/** The tabs the window keeps at every load: the phone app's, on its conversation. */
export const TABS = { open: [PROJECT], places: {}, rooms: { [PROJECT]: 'talk' } }
