import type {
  AgentStatus,
  AgentModels,
  BoardTask,
  CanvasDetail,
  CanvasSummary,
  CanvasVersionFacts,
  CoordinatorSnapshot,
  ProjectSummary,
  ThreadItem,
  ThreadSnapshot,
} from '@althar/contracts'

import type { Client } from '../../src/renderer/data/client'
import {
  agents as fixtureAgents,
  card,
  change,
  connectionList,
  coordinatorSnapshot,
  efforts,
  fakeClient,
  githubConnection,
  home,
  items,
  repositories,
  snapshot,
} from '../../tests/fixtures'
import { wins } from './a/Record'
import { chosenOf, lab, type LabState, makerOf, type Maker } from './state'
import { FACTS, NOTES, REVIEWED } from './said'
import { BRIEF, CHOICE, FLAT, MODEL, NOTE } from './takes'

/*
 * What the lab's fake runtime says. Kiln, a pottery studio's bookings site,
 * wants a page where someone gives a class to a friend; each direction says
 * what the chat, the board, the artifacts and the task hold at each moment
 * of the round (state.ts). The designs, and what each model said of its own,
 * are real (entries/, said.ts); the project round them is made up.
 */

export const KILN = 'p_kiln'
export const COORDINATOR = 'thc_kiln'
export const ARENA = 'arena'
export const ARENA_TITLE = 'Gift a class'
export const BOOKING = 'cnv_booking'
export const GIFT = 'cnv_gift'
export const TASK_THREAD = 'th_gift'
export const leadThread = (maker: Maker) => `th_gift_${maker}`
const giftChat = (maker: Maker) => ({ taskId: `t_gift_${maker}`, threadId: `th_chat_${maker}` })
const BOOKING_CHAT = { taskId: 't_booking-chat', threadId: 'th_booking-chat' }
const REPO = 'r_kiln'

const opened = Date.now()
export const minutesAgo = (minutes: number) => new Date(opened - minutes * 60_000).toISOString()

/* ---- Agents and models ------------------------------------------------ */

export const agents: ReadonlyArray<AgentStatus> = fixtureAgents
  .filter((one) => one.id !== 'opencode')
  .map((one) => ({ ...one, signIn: 'signed_in' as const }))

const LEVELS = efforts('Low', 'Medium', 'High', 'Extra high')
const offered = (id: string, name: string) => ({ id, name, description: null, efforts: LEVELS, effort: 'high' })
const models: ReadonlyArray<AgentModels> = [
  {
    agentId: 'claude-code',
    models: [offered('opus-5.5', 'Claude Opus 5.5'), offered('sonnet-5.5', 'Claude Sonnet 5.5'), offered('haiku-5.5', 'Claude Haiku 5.5')],
    model: 'opus-5.5',
    effort: 'high',
    defaults: [],
    blocked: [],
    probing: false,
    images: true,
  },
  {
    agentId: 'codex',
    models: [offered('gpt-6.2-sol', 'GPT-6.2 Sol'), offered('gpt-6.1-terra', 'GPT-6.1 Terra')],
    model: 'gpt-6.2-sol',
    effort: 'high',
    defaults: [],
    blocked: [],
    probing: false,
    images: true,
  },
]

const step = (maker: Maker, key: 'implement' | 'review' = 'implement') => ({
  key,
  agentId: CHOICE[maker].agentId,
  model: CHOICE[maker].model,
  effort: CHOICE[maker].effort,
  skipped: false,
})

/* ---- Items ------------------------------------------------------------ */

let sequence = 0
const at = <T extends ThreadItem>(item: T, minutes: number): T => {
  sequence += 1
  return { ...item, id: `i_lab_${sequence}`, sequence, createdAt: minutesAgo(minutes) }
}
/** An item that stays the same one while its moment changes what it shows. */
const kept = <T extends ThreadItem>(id: string, item: T): T => ({ ...item, id })
const you = (text: string, ago: number) => at(items.you(text), ago)
const says = (text: string, ago: number, maker: Maker = 'opus') => at(items.says(text, CHOICE[maker].agentId), ago)
const notice = (title: string, description: string | null, ago: number) =>
  at(items.notice({ title, description, source: 'runtime' }, null), ago)
const ran = (title: string, command: string | null, toolKind: 'read' | 'edit' | 'execute', ago: number, maker: Maker) =>
  at(items.tool({ title, toolKind, command, status: 'completed' }, CHOICE[maker].agentId), ago)
const drew = (canvasId: string, name: string, title: string, version: number, note: string, ago: number, maker: Maker): ThreadItem =>
  at(
    {
      id: '',
      sequence: 0,
      createdAt: '',
      agentId: CHOICE[maker].agentId,
      kind: 'canvas',
      content: { canvasId, name, title, canvasKind: 'html', version, note, action: 'published', open: false },
    } as ThreadItem,
    ago,
  )

/* ---- The coordinator's chat ------------------------------------------- */

const round = (): ThreadItem =>
  kept(
    'i_round',
    at(
      {
        id: '',
        sequence: 0,
        createdAt: '',
        agentId: null,
        kind: 'artifact',
        content: { taskId: ARENA, threadId: 'th_arena', projectId: KILN, title: ARENA_TITLE, version: null },
      } as ThreadItem,
      7,
    ),
  )

const coordinatorItems = (s: LabState): ReadonlyArray<ThreadItem> => {
  const won = makerOf(s, chosenOf(s))
  if (s.d === 'a')
    return [
      you(
        'Two takes on a page where someone gives a class to a friend: pick the class, say who it’s for, a few words, pay. It should feel like giving a present, not like a checkout.',
        8,
      ),
      says('Both get the same words, and neither sees the other’s.', 7),
      round(),
      ...(s.m === 4
        ? [you('That one. Build it.', 2), at(items.card(giftCard(s)), 1), ...(wins(won, won) >= 4 ? [at(leads(won, s.kept), 0)] : [])]
        : []),
    ]
  if (s.d === 'c')
    return [
      you(
        'Build the page where someone gives a class to a friend. I can’t picture it yet, so have Opus and Sol each build it and I’ll take the better one.',
        3,
      ),
      says('Each builds it on a branch of its own. You choose one, and the other reviews it.', 2),
      at(items.card(giftCard(s)), 1),
    ]
  return [
    you('What’s left before the January classes open?', 60),
    says('The booking page is drawn, and nobody can give a class to a friend yet.', 59),
  ]
}

/** The offer a record like this one earns: whoever keeps being chosen leads designs from now on. */
const leads = (won: Maker, done: boolean): ThreadItem =>
  kept(
    'i_leads',
    items.setting({
      section: 'althar/presets',
      title: 'Prototype',
      moves: [
        {
          key: 'lead',
          label: 'Lead',
          before: 'The coordinator’s pick',
          after: MODEL[won].name,
          changes: [`Lead: The coordinator’s pick → ${MODEL[won].name}`],
        },
      ],
      why: `You’ve chosen ${MODEL[won].short} in ${wins(won, won)} of 5 rounds here.`,
      state: done ? 'done' : 'asked',
    }),
  )

/** The task's card: A's, built after the round by the one chosen; C's, with two leads. */
const giftCard = (s: LabState) => {
  const won = makerOf(s, chosenOf(s))
  const planned = s.d === 'c' && s.m === 0
  return card({
    taskId: 't_gift',
    threadId: TASK_THREAD,
    title: s.d === 'a' ? 'Build the Gift a class page' : 'A page to give a class to a friend',
    slug: 'gift-a-class',
    phase: planned ? 'planned' : 'running',
    plan: {
      id: 'pln_gift',
      steps: [step(won), step(won === 'opus' ? 'sol' : 'opus', 'review')],
      startsAt: null,
      reason: null,
      end: 'ready',
      preset: 'Change',
      worksIn: 'worktree',
    } as never,
    step: planned ? null : 'implement',
    lead: CHOICE[won].agentId,
    leadModel: CHOICE[won].model,
    leadEffort: 'high',
    branch: 'althar/gift-a-class',
    startedAt: planned ? null : minutesAgo(1),
  })
}

/* ---- The board -------------------------------------------------------- */

const boardTasks = (s: LabState): ReadonlyArray<BoardTask> => {
  const on = (one: ReturnType<typeof card>): BoardTask =>
    ({ ...one, state: 'active', createdAt: minutesAgo(8), settledAt: null, changed: null, here: [] }) as BoardTask
  if (s.d === 'a' && s.m === 1)
    return [
      on({
        ...card({ taskId: ARENA, threadId: 'th_arena', title: ARENA_TITLE, slug: 'gift', phase: 'running', kind: 'plain', plan: null }),
        lead: CHOICE.opus.agentId,
        branch: null,
        startedAt: minutesAgo(2),
        artifact: { canvasId: null },
      } as never),
    ]
  if ((s.d === 'a' && s.m === 4) || (s.d === 'c' && s.m > 0)) return [on(giftCard(s))]
  return []
}

/* ---- The artifacts ---------------------------------------------------- */

const facts = (
  canvas: string,
  title: string,
  number: number,
  note: string,
  ago: number,
  chat: { readonly taskId: string; readonly threadId: string },
): CanvasVersionFacts => ({
  number,
  base: number > 1 ? number - 1 : null,
  title,
  kind: 'html',
  entry: 'index.html',
  manifest: `${canvas}:${number}`,
  entrySha256: `e_${canvas}_${number}`,
  note,
  files: 1,
  bytes: 27_038,
  by: { role: 'chat', taskId: chat.taskId, taskTitle: title, threadId: chat.threadId },
  at: minutesAgo(ago),
})

/** The round's winner as an artifact of the project (B, after the pick): its versions so far. */
const giftVersions = (s: LabState): ReadonlyArray<CanvasVersionFacts> => {
  const won = makerOf(s, chosenOf(s))
  const chat = giftChat(won)
  return [
    facts(`gift_${won}`, ARENA_TITLE, 1, NOTES[won].v1, 14, chat),
    facts(`gift_${won}`, ARENA_TITLE, 2, NOTES[won].v2, 6, chat),
    ...(s.m >= 4 ? [facts(`gift_${won}`, ARENA_TITLE, 3, NOTES[won].v3, 0, chat)] : []),
  ]
}
const bookingVersions = (s: LabState): ReadonlyArray<CanvasVersionFacts> => {
  const won = makerOf(s, chosenOf(s))
  return [
    facts('booking', 'Booking page', 1, 'The class’s page', 4320, BOOKING_CHAT),
    facts('booking', 'Booking page', 2, 'Warmer colours, the studio’s address', 2880, BOOKING_CHAT),
    ...(s.d === 'd' && s.m >= 3 ? [facts('booking', 'Booking page', 3, NOTES[won].part, 0, BOOKING_CHAT)] : []),
  ]
}

const summary = (
  id: string,
  name: string,
  versions: ReadonlyArray<CanvasVersionFacts>,
  chat: { readonly taskId: string; readonly threadId: string } | null,
): CanvasSummary => ({
  id,
  projectId: KILN,
  name,
  group: null,
  latest: versions.at(-1)!,
  versions: versions.length,
  openComments: 0,
  archived: false,
  seen: versions.length,
  saved: null,
  ...(chat === null ? {} : { chat }),
})

const canvases = (s: LabState): ReadonlyArray<CanvasSummary> => [
  ...(s.d === 'b' && s.m >= 3 ? [summary(GIFT, 'gift', giftVersions(s), giftChat(makerOf(s, chosenOf(s))))] : []),
  summary(BOOKING, 'booking', bookingVersions(s), BOOKING_CHAT),
]

const detail = (s: LabState, id: string): CanvasDetail => ({
  summary: canvases(s).find((one) => one.id === id) ?? summary(id, 'gift', giftVersions(s), null),
  versions: id === BOOKING ? bookingVersions(s) : giftVersions(s),
  comments: [],
})

/* ---- The chats and the task's threads --------------------------------- */

const chat = (
  ids: { readonly taskId: string; readonly threadId: string },
  title: string,
  canvasId: string,
  maker: Maker,
  all: ReadonlyArray<ThreadItem>,
  turning = false,
): ThreadSnapshot => {
  const base = snapshot()
  return snapshot({
    threadId: ids.threadId,
    cursor: ++cursor,
    project: { id: KILN, name: 'kiln' },
    task: {
      ...base.task,
      id: ids.taskId,
      title,
      slug: canvasId,
      scratch: true,
      artifact: { canvasId },
      kind: 'plain',
      branch: null,
      worktree: null,
      phase: turning ? 'running' : 'ready',
      steps: [step(maker)],
      lead: { agentId: CHOICE[maker].agentId, model: CHOICE[maker].model, account: null },
      startedAt: minutesAgo(14),
    } as ThreadSnapshot['task'],
    session: {
      ...(base.session as NonNullable<ThreadSnapshot['session']>),
      agentId: CHOICE[maker].agentId,
      agentName: maker === 'opus' ? 'Claude Code' : 'Codex',
      model: CHOICE[maker].model,
      effort: 'high',
      models: [CHOICE[maker].model!],
      turnRunning: turning,
      turnStartedAt: turning ? minutesAgo(0.3) : null,
      turnEndedAt: turning ? null : (all.at(-1)?.createdAt ?? null),
    },
    items: all as Array<ThreadItem>,
  })
}
let cursor = 3

const giftChatItems = (s: LabState): ReadonlyArray<ThreadItem> => {
  const won = makerOf(s, chosenOf(s))
  const lost = won === 'opus' ? 'sol' : 'opus'
  return [
    you(BRIEF, 16),
    drew(GIFT, 'gift', ARENA_TITLE, 1, NOTES[won].v1, 14, won),
    says(NOTES[won].v1Said, 14, won),
    you(NOTE, 9),
    drew(GIFT, 'gift', ARENA_TITLE, 2, NOTES[won].v2, 6, won),
    says(NOTES[won].v2Said, 6, won),
    notice(`You chose this over ${MODEL[lost].name}’s`, null, 2),
    ...(s.m >= 4
      ? [you(NOTES[won].borrow, 1), drew(GIFT, 'gift', ARENA_TITLE, 3, NOTES[won].v3, 0, won), says(NOTES[won].v3Said, 0, won)]
      : []),
  ]
}

const bookingChatItems = (s: LabState): ReadonlyArray<ThreadItem> => {
  const won = makerOf(s, chosenOf(s))
  const before = [
    you('Draw the page for the beginners’ wheel-throwing class.', 4325),
    drew(BOOKING, 'booking', 'Booking page', 1, 'The class’s page', 4320, 'opus'),
    you('Warmer, and say where the studio is.', 2885),
    drew(BOOKING, 'booking', 'Booking page', 2, 'Warmer colours, the studio’s address', 2880, 'opus'),
    says('v2 has clay colours through the picture and the type, and the studio’s address with the date.', 2880),
  ]
  if (s.d !== 'd' || s.m < 1) return before
  const asked = [...before, you(`On Book a place: ${FLAT}`, 4)]
  if (s.m < 3) return asked
  return [
    ...asked,
    drew(BOOKING, 'booking', 'Booking page', 3, NOTES[won].part, 0, won),
    says(`v3 has ${MODEL[won].short}’s take on it. ${NOTES[won].partSaid}`, 0),
  ]
}

const leadItems = (s: LabState, maker: Maker): ReadonlyArray<ThreadItem> => {
  const done = s.m >= 2
  const other = maker === 'opus' ? 'sol' : 'opus'
  return [
    you(BRIEF, 12),
    ran('Read how the site’s pages and bookings are built', null, 'read', 11, maker),
    ran('Edit site/src/pages/gift.astro', null, 'edit', 8, maker),
    ran('Run the site', 'bun run dev', 'execute', 7, maker),
    ...(done
      ? [ran('Run the tests', 'bun test', 'execute', 3, maker), says(NOTES[maker].v1Said, 2, maker)]
      : [says(NOTES[maker].doing, 1, maker)]),
    ...(s.m >= 3 ? [notice(`You chose this. ${MODEL[other].name} reviews it next`, null, 1)] : []),
    ...(s.m >= 4
      ? [
          at(
            items.step({
              step: 'review',
              summary: REVIEWED[maker].summary,
              verdict: 'changes_requested',
              findings: REVIEWED[maker].findings.map((one) => ({ severity: 'major' as const, file: null, line: null, ...one })),
              agentId: CHOICE[other].agentId,
            }),
            1,
          ),
        ]
      : []),
  ]
}

const leadThreadOf = (s: LabState, maker: Maker): ThreadSnapshot => {
  const base = snapshot()
  const turning = s.m === 1
  const all = leadItems(s, maker)
  const other = maker === 'opus' ? 'sol' : 'opus'
  const after = s.m >= 3
  return snapshot({
    threadId: after ? TASK_THREAD : leadThread(maker),
    cursor: ++cursor,
    project: { id: KILN, name: 'kiln' },
    task: {
      ...base.task,
      id: 't_gift',
      title: 'A page to give a class to a friend',
      slug: 'gift-a-class',
      kind: 'change',
      branch: maker === 'opus' ? 'althar/gift-a-class' : 'althar/gift-a-class-2',
      worktree: `/Users/you/Charrette/kiln/gift-a-class${maker === 'opus' ? '' : '-2'}`,
      phase: s.m === 4 ? 'ready' : 'running',
      steps: [step(maker), step(other, 'review')],
      step: s.m === 3 ? 'review' : 'implement',
      stepAt: minutesAgo(s.m === 3 ? 0.4 : 12),
      lead: { agentId: CHOICE[maker].agentId, model: CHOICE[maker].model, account: null },
      startedAt: minutesAgo(12),
      changes: s.m === 4 ? [giftChange(maker)] : [],
      commits: 3,
    } as ThreadSnapshot['task'],
    session: {
      ...(base.session as NonNullable<ThreadSnapshot['session']>),
      agentId: CHOICE[maker].agentId,
      agentName: maker === 'opus' ? 'Claude Code' : 'Codex',
      model: CHOICE[maker].model,
      effort: 'high',
      models: [CHOICE[maker].model!],
      turnRunning: turning,
      turnStartedAt: turning ? minutesAgo(11) : null,
      turnEndedAt: turning ? null : (all.at(-1)?.createdAt ?? null),
    },
    items: all as Array<ThreadItem>,
  })
}

const giftChange = (maker: Maker) =>
  change({
    number: 231,
    title: 'A page to give a class to a friend',
    url: 'https://github.com/kiln-studio/kiln/pull/231',
    repository: 'kiln-studio/kiln',
    draft: false,
    additions: FACTS[maker].added,
    deletions: 4,
    changedFiles: 3,
    checks: {
      outcome: 'passed',
      passed: 2,
      failed: 0,
      running: 0,
      total: 2,
      failing: [],
      list: [
        { name: 'test', state: 'passed', summary: null },
        { name: 'build', state: 'passed', summary: null },
      ],
    } as never,
  })

const threadOf = (s: LabState, threadId: string): ThreadSnapshot => {
  sequence = 0
  const won = makerOf(s, chosenOf(s))
  if (threadId === BOOKING_CHAT.threadId) return chat(BOOKING_CHAT, 'Booking page', BOOKING, 'opus', bookingChatItems(s))
  if (threadId === leadThread('opus')) return leadThreadOf(s, 'opus')
  if (threadId === leadThread('sol')) return leadThreadOf(s, 'sol')
  if (threadId === TASK_THREAD) return leadThreadOf(s, won)
  return chat(giftChat(won), ARENA_TITLE, GIFT, won, giftChatItems(s))
}

/* ---- The project, and the client the app reads ------------------------ */

const project: ProjectSummary = {
  id: KILN,
  name: 'kiln',
  slug: 'kiln',
  ink: 'clay',
  lastWorkAt: minutesAgo(2),
  repository: '/Users/you/Code/kiln',
  repositories: ['kiln'],
  worktrees: '/Users/you/Charrette/kiln',
  tasks: 2,
  running: 0,
  yours: 0,
  working: 0,
  usageLimit: 'move',
  rotateAccounts: false,
  onlyAccounts: null,
  coordinatorThreadId: COORDINATOR,
}

const coordinator = (): CoordinatorSnapshot => {
  sequence = 0
  return coordinatorSnapshot({
    threadId: COORDINATOR,
    cursor: ++cursor,
    project: { id: KILN, name: 'kiln' },
    suggested: { agentId: 'claude-code', agentName: 'Claude Code', model: 'opus-5.5', effort: 'high', available: true },
    host: { product: 'github', name: 'GitHub', webUrl: 'https://github.com', connected: true },
    items: coordinatorItems(lab.get()) as Array<ThreadItem>,
  })
}

export const makeClient = (): Client =>
  fakeClient({
    status: async () => ({ apiVersion: 1, appVersion: '0.0.0', agents }),
    getModels: async () => models,
    listProjects: async () => ({ cursor: 3, projects: [project] }),
    openProject: async () => project,
    getHome: async () => home({ looked: minutesAgo(180), since: minutesAgo(180), projects: [project] }),
    getBoard: async () => ({ cursor: ++cursor, tasks: boardTasks(lab.get()) as Array<BoardTask>, calls: [], settledTotal: 12 }),
    getCoordinator: async () => coordinator(),
    getThread: async ({ threadId }: { threadId: string }) => threadOf(lab.get(), threadId),
    getRepositories: async () => repositories.slice(0, 1).map((one) => ({ ...one, id: REPO, name: 'kiln', path: '/Users/you/Code/kiln' })),
    listConnections: async () => ({ ...connectionList, connections: [githubConnection] }),
    listCanvases: async () => canvases(lab.get()),
    startPlan: async () => lab.set({ m: 1 }) as never,
    // The standing offer taken (A): the one chosen leads designs from now on.
    answerSettingChange: async ({ yes }: { yes: boolean }) => lab.set({ kept: yes }) as never,
    getCanvas: async ({ canvasId }: { canvasId: string }) => detail(lab.get(), canvasId),
  }).client

/** The tabs the window keeps at every load. */
export const TABS = { open: [KILN], places: {}, rooms: {} }
