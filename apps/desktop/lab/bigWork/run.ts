import type { Moment } from './state.ts'

/*
 * The run the lab shows: one lead, "Rust rewrite", that split the work into
 * seventeen tasks on six workers and this Mac, and three helpers in its own
 * worktree for the shared engine, which must change the same files and land
 * together. Each task works on a branch of its own and lands on the lead's
 * branch, rust-rewrite, which goes to main as one pull request at the end.
 * Where each stands depends on the moment the bar picks: under way (Monday
 * late morning), Claude's week run out (Monday afternoon), and landing
 * (Thursday, after the week came back).
 */

export type Standing = 'asks' | 'failed' | 'conflict' | 'held' | 'working' | 'waiting' | 'ready' | 'landing' | 'landed'

/** What a task last said to its lead, by kind: the lead hears these, and only these wake it. */
export type ReportKind = 'done' | 'progress' | 'asks' | 'failed' | 'plan' | 'held' | 'waiting'

export interface Said {
  readonly from: 'lead' | 'task' | 'you' | 'althar'
  readonly text: string
  /** Minutes ago. */
  readonly ago: number
}

export interface Lead {
  readonly agent: 'claude-code' | 'codex'
  readonly model: string
  readonly effort: string
}

export interface Child {
  readonly slug: string
  readonly short: string
  readonly title: string
  readonly wave: 1 | 2 | 3
  /** A worker by name, a worktree on this Mac, or a helper in the lead's own worktree. */
  readonly where: string
  readonly helper?: boolean
  readonly lead: Lead
  readonly waitsFor: ReadonlyArray<string>
  readonly standing: Standing
  readonly report: { readonly kind: ReportKind; readonly text: string; readonly ago: number }
  /** Points of its plan's week it has taken, and on which plan. */
  readonly week: number
  readonly plan: 'Claude' | 'Codex'
  /** Millions of tokens, cache reads included. */
  readonly tokens: number
  readonly commits: number
  readonly unpushed: number
  readonly checks: 'passed' | 'failed' | 'running' | null
  readonly add: number
  readonly del: number
  /** Minutes since it started; null before. */
  readonly started: number | null
  readonly said: ReadonlyArray<Said>
  /** A question it asks, with the answers it offers. */
  readonly asks?: { readonly question: string; readonly options: ReadonlyArray<string> }
  /** Where it was moved for a usage limit, until when. */
  readonly moved?: { readonly to: Lead; readonly until: string }
}

const OPUS_XHIGH: Lead = { agent: 'claude-code', model: 'opus', effort: 'xhigh' }
const OPUS_HIGH: Lead = { agent: 'claude-code', model: 'opus', effort: 'high' }
const SONNET_HIGH: Lead = { agent: 'claude-code', model: 'sonnet', effort: 'high' }
const SONNET_MEDIUM: Lead = { agent: 'claude-code', model: 'sonnet', effort: 'medium' }
const SOL_HIGH: Lead = { agent: 'codex', model: 'gpt-6.2-sol', effort: 'high' }
const SOL_MEDIUM: Lead = { agent: 'codex', model: 'gpt-6.2-sol', effort: 'medium' }

/** The lead of the whole run. */
export const RUN = {
  taskId: 't_rust_rewrite',
  threadId: 'th_rust_rewrite',
  slug: 'rust-rewrite',
  title: 'Rust rewrite',
  branch: 'rust-rewrite',
  lead: OPUS_XHIGH,
} as const

interface Shape {
  readonly slug: string
  /** What a chip or a node calls it, where the area goes without saying. */
  readonly short: string
  readonly title: string
  readonly wave: 1 | 2 | 3
  readonly where: string
  readonly helper?: boolean
  readonly lead: Lead
  readonly waitsFor?: ReadonlyArray<string>
  readonly plan?: 'Claude' | 'Codex'
}

const SHAPES: ReadonlyArray<Shape> = [
  { slug: 'engine-layout', short: 'Layout', title: 'Engine: layout', wave: 1, where: 'rust-rewrite', helper: true, lead: SONNET_HIGH },
  {
    slug: 'engine-text',
    short: 'Text shaping',
    title: 'Engine: text shaping',
    wave: 1,
    where: 'rust-rewrite',
    helper: true,
    lead: SONNET_HIGH,
  },
  {
    slug: 'engine-events',
    short: 'Event loop',
    title: 'Engine: event loop',
    wave: 1,
    where: 'rust-rewrite',
    helper: true,
    lead: SONNET_HIGH,
  },
  { slug: 'kit-primitives', short: 'Primitives', title: 'Kit: primitives', wave: 1, where: 'build-1', lead: OPUS_HIGH },
  { slug: 'kit-chrome', short: 'Chrome', title: 'Kit: chrome and tabs', wave: 1, where: 'build-2', lead: OPUS_HIGH },
  { slug: 'runtime-store', short: 'Store', title: 'Runtime wave 1: the store', wave: 1, where: 'build-6', lead: OPUS_XHIGH },
  { slug: 'kit-thread', short: 'Thread', title: 'Kit: thread', wave: 2, where: 'build-3', lead: OPUS_HIGH, waitsFor: ['kit-primitives'] },
  {
    slug: 'kit-composer',
    short: 'Composer',
    title: 'Kit: composer',
    wave: 2,
    where: 'build-4',
    lead: SONNET_HIGH,
    waitsFor: ['kit-primitives'],
  },
  { slug: 'kit-board', short: 'Board', title: 'Kit: board', wave: 2, where: 'build-1', lead: SONNET_MEDIUM, waitsFor: ['kit-primitives'] },
  {
    slug: 'kit-outputs',
    short: 'Outputs',
    title: 'Kit: outputs and diffs',
    wave: 2,
    where: 'build-2',
    lead: SONNET_HIGH,
    waitsFor: ['kit-primitives'],
  },
  {
    slug: 'window-shell',
    short: 'Shell',
    title: 'Window: shell and title bar',
    wave: 2,
    where: 'build-5',
    lead: OPUS_XHIGH,
    waitsFor: ['kit-chrome'],
  },
  {
    slug: 'window-channels',
    short: 'Channels',
    title: 'Window: channels to the runtime',
    wave: 2,
    where: 'build-4',
    lead: SOL_HIGH,
    plan: 'Codex',
    waitsFor: ['runtime-store'],
  },
  {
    slug: 'runtime-records',
    short: 'Records',
    title: 'Runtime wave 2: records and moves',
    wave: 2,
    where: 'build-6',
    lead: OPUS_XHIGH,
    waitsFor: ['runtime-store'],
  },
  {
    slug: 'workers-grpc',
    short: 'gRPC',
    title: 'Workers: gRPC handshake',
    wave: 2,
    where: 'build-5',
    lead: SOL_HIGH,
    plan: 'Codex',
    waitsFor: ['runtime-store'],
  },
  {
    slug: 'a11y',
    short: 'Accessibility',
    title: 'Accessibility tree',
    wave: 2,
    where: 'This Mac',
    lead: SONNET_HIGH,
    waitsFor: ['kit-primitives'],
  },
  {
    slug: 'runtime-agents',
    short: 'Agents',
    title: 'Runtime wave 3: agents over ACP',
    wave: 3,
    where: 'build-6',
    lead: OPUS_XHIGH,
    waitsFor: ['runtime-records'],
  },
  {
    slug: 'runtime-git',
    short: 'Git',
    title: 'Runtime wave 3: git and worktrees',
    wave: 3,
    where: 'build-2',
    lead: OPUS_HIGH,
    waitsFor: ['runtime-records'],
  },
  {
    slug: 'kit-settings',
    short: 'Settings',
    title: 'Kit: settings screens',
    wave: 3,
    where: 'build-4',
    lead: SONNET_MEDIUM,
    waitsFor: ['window-shell'],
  },
  {
    slug: 'packaging',
    short: 'Packaging',
    title: 'Packaging: macOS and Linux',
    wave: 3,
    where: 'build-1',
    lead: SOL_MEDIUM,
    plan: 'Codex',
    waitsFor: ['window-shell'],
  },
  {
    slug: 'bench',
    short: 'Bench',
    title: 'Bench: startup and scrolling',
    wave: 3,
    where: 'This Mac',
    lead: SONNET_MEDIUM,
    waitsFor: ['kit-thread'],
  },
]

/** How a task stands at a moment, beside its shape. */
type Now = Omit<Child, keyof Shape | 'waitsFor' | 'plan'> & { readonly lead?: Lead }

const idle = (wait: string, ago = 0): Now => ({
  standing: 'waiting',
  report: { kind: 'waiting', text: `Starts once ${wait} lands.`, ago },
  week: 0,
  tokens: 0,
  commits: 0,
  unpushed: 0,
  checks: null,
  add: 0,
  del: 0,
  started: null,
  said: [],
})

const landed = (
  text: string,
  week: number,
  tokens: number,
  commits: number,
  add: number,
  del: number,
  ago: number,
  started: number,
): Now => ({
  standing: 'landed',
  report: { kind: 'done', text, ago },
  week,
  tokens,
  commits,
  unpushed: 0,
  checks: 'passed',
  add,
  del,
  started,
  said: [
    { from: 'task', text, ago: ago + 4 },
    { from: 'althar', text: 'Merged into rust-rewrite.', ago },
  ],
})

/** Each task, at each moment. */
const AT: Record<Moment, Record<string, Now>> = {
  under: {
    'engine-layout': {
      standing: 'working',
      report: { kind: 'progress', text: 'Flex and grid pass the old layout snapshots; text wrapping next.', ago: 6 },
      week: 2.1,
      tokens: 61,
      commits: 0,
      unpushed: 3,
      checks: null,
      add: 2140,
      del: 0,
      started: 190,
      said: [{ from: 'task', text: 'Flex and grid pass the old layout snapshots; text wrapping next.', ago: 6 }],
    },
    'engine-text': {
      standing: 'working',
      report: { kind: 'progress', text: 'Shaping through swash; emoji fallback works on macOS, not yet on Linux.', ago: 11 },
      week: 1.8,
      tokens: 54,
      commits: 0,
      unpushed: 2,
      checks: null,
      add: 1310,
      del: 0,
      started: 190,
      said: [{ from: 'task', text: 'Shaping through swash; emoji fallback works on macOS, not yet on Linux.', ago: 11 }],
    },
    'engine-events': {
      standing: 'working',
      report: { kind: 'progress', text: 'Input events reach the tree; focus moves by Tab.', ago: 3 },
      week: 1.2,
      tokens: 38,
      commits: 0,
      unpushed: 2,
      checks: null,
      add: 860,
      del: 0,
      started: 190,
      said: [{ from: 'task', text: 'Input events reach the tree; focus moves by Tab.', ago: 3 }],
    },
    'kit-primitives': landed('41 components ported; 212 tests pass on Linux and macOS.', 6.4, 214, 23, 9800, 0, 95, 520),
    'kit-chrome': landed('Tabs, title bar parts and menus ported; screenshots match within 1 px.', 5.2, 188, 17, 7400, 0, 140, 520),
    'runtime-store': landed('The store reads and writes the same SQLite file; all 64 migrations replay.', 7.3, 240, 31, 11200, 0, 70, 520),
    'kit-thread': {
      standing: 'ready',
      report: { kind: 'done', text: 'Thread ported: 38 item kinds draw as before; checks pass. Ready to land.', ago: 9 },
      week: 5.9,
      tokens: 201,
      commits: 19,
      unpushed: 0,
      checks: 'passed',
      add: 8900,
      del: 0,
      started: 90,
      said: [
        { from: 'lead', text: 'Start once Primitives lands. Port every item kind; match the screenshots in kit/shots.', ago: 92 },
        { from: 'task', text: 'Halfway: 19 kinds. Markdown tables are slow; caching their layout.', ago: 41 },
        { from: 'task', text: 'Thread ported: 38 item kinds draw as before; checks pass. Ready to land.', ago: 9 },
      ],
    },
    'kit-composer': {
      standing: 'working',
      report: { kind: 'progress', text: 'Ported 9 of 14 parts; dictation and IME next.', ago: 14 },
      week: 3.1,
      tokens: 104,
      commits: 9,
      unpushed: 1,
      checks: 'running',
      add: 4100,
      del: 0,
      started: 90,
      said: [
        { from: 'lead', text: 'Start once Primitives lands. Keep the history and the quote behaviour exactly.', ago: 92 },
        { from: 'task', text: 'Ported 9 of 14 parts; dictation and IME next.', ago: 14 },
      ],
    },
    'kit-board': {
      standing: 'working',
      report: {
        kind: 'plan',
        text: 'Plan changed: the card’s list motion needs a spring the engine lacks; adding it here, small.',
        ago: 22,
      },
      week: 2.2,
      tokens: 77,
      commits: 6,
      unpushed: 0,
      checks: 'passed',
      add: 3300,
      del: 0,
      started: 90,
      said: [
        { from: 'lead', text: 'Start once Primitives lands.', ago: 92 },
        { from: 'task', text: 'Plan changed: the card’s list motion needs a spring the engine lacks; adding it here, small.', ago: 22 },
      ],
    },
    'kit-outputs': {
      standing: 'ready',
      report: { kind: 'done', text: 'Outputs and the diff viewer ported; checks pass. Ready to land.', ago: 25 },
      week: 3.8,
      tokens: 132,
      commits: 12,
      unpushed: 0,
      checks: 'passed',
      add: 5200,
      del: 0,
      started: 90,
      said: [{ from: 'task', text: 'Outputs and the diff viewer ported; checks pass. Ready to land.', ago: 25 }],
    },
    'window-shell': {
      standing: 'asks',
      report: { kind: 'asks', text: 'On Linux, draw the title bar ourselves or use the desktop’s?', ago: 18 },
      week: 4.4,
      tokens: 150,
      commits: 7,
      unpushed: 0,
      checks: 'passed',
      add: 2900,
      del: 0,
      started: 140,
      said: [
        { from: 'lead', text: 'Start once Chrome lands. The window, its title bar and its tabs, on winit.', ago: 141 },
        { from: 'task', text: 'On Linux, draw the title bar ourselves or use the desktop’s?', ago: 18 },
        { from: 'lead', text: 'That one is the person’s: passing it up.', ago: 17 },
      ],
      asks: {
        question:
          'On Linux, should the window draw its own title bar, as on macOS and Windows, or use the desktop’s? GNOME’s and KDE’s differ, and the tabs sit in ours.',
        options: ['Draw our own', 'Use the desktop’s'],
      },
    },
    'window-channels': {
      standing: 'working',
      report: { kind: 'progress', text: '31 of 58 channels typed; the rest are generated from channels.ts.', ago: 8 },
      week: 3.4,
      tokens: 96,
      commits: 8,
      unpushed: 0,
      checks: 'passed',
      add: 2600,
      del: 0,
      started: 70,
      said: [{ from: 'task', text: '31 of 58 channels typed; the rest are generated from channels.ts.', ago: 8 }],
    },
    'runtime-records': {
      standing: 'working',
      report: { kind: 'progress', text: 'Moves and lifecycles in; 9 of 14 record modules pass their old tests.', ago: 5 },
      week: 6.6,
      tokens: 223,
      commits: 14,
      unpushed: 0,
      checks: 'running',
      add: 6100,
      del: 0,
      started: 70,
      said: [{ from: 'task', text: 'Moves and lifecycles in; 9 of 14 record modules pass their old tests.', ago: 5 }],
    },
    'workers-grpc': {
      standing: 'failed',
      report: { kind: 'failed', text: 'The build ran out of memory on build-5 linking tonic. 4 commits pushed.', ago: 31 },
      week: 2.7,
      tokens: 81,
      commits: 4,
      unpushed: 0,
      checks: 'failed',
      add: 1400,
      del: 0,
      started: 70,
      said: [
        { from: 'task', text: 'Handshake compiles; the build is slow on this box.', ago: 52 },
        { from: 'althar', text: 'Stopped: the build ran out of memory on build-5 (8 GB). 4 commits were pushed.', ago: 31 },
      ],
    },
    a11y: {
      standing: 'working',
      report: { kind: 'progress', text: 'The tree reaches VoiceOver; names come through, roles next.', ago: 12 },
      week: 2.3,
      tokens: 70,
      commits: 5,
      unpushed: 2,
      checks: 'passed',
      add: 1900,
      del: 0,
      started: 90,
      said: [{ from: 'task', text: 'The tree reaches VoiceOver; names come through, roles next.', ago: 12 }],
    },
    'runtime-agents': idle('Runtime wave 2'),
    'runtime-git': idle('Runtime wave 2'),
    'kit-settings': idle('Window: shell'),
    packaging: idle('Window: shell'),
    bench: idle('Kit: thread'),
  },
  out: {} as Record<string, Now>,
  landing: {} as Record<string, Now>,
}

const held = (was: Now, text: string): Now => ({
  ...was,
  standing: 'held',
  report: { kind: 'held', text, ago: 2 },
  unpushed: 0,
  said: [
    ...was.said,
    { from: 'althar', text: 'Claude’s week ran out. Its work was committed and pushed; it carries on Thursday at 09:00.', ago: 2 },
  ],
})

/** The same, some minutes on: what it said is that much older. */
const later = (was: Now, minutes: number): Now => ({
  ...was,
  report: { ...was.report, ago: was.report.ago + minutes },
  said: was.said.map((line) => ({ ...line, ago: line.ago + minutes })),
  started: was.started === null ? null : was.started + minutes,
})

const under = AT.under
AT.out = {
  ...under,
  'kit-primitives': later(under['kit-primitives']!, 240),
  'kit-chrome': later(under['kit-chrome']!, 240),
  'runtime-store': later(under['runtime-store']!, 240),
  'engine-layout': held({ ...under['engine-layout']!, week: 3.4, add: 3200 }, 'Text wrapping half done; carries on Thursday.'),
  'engine-text': held({ ...under['engine-text']!, week: 2.9 }, 'Linux emoji fallback next; carries on Thursday.'),
  'engine-events': held({ ...under['engine-events']!, week: 2.0 }, 'Scrolling physics next; carries on Thursday.'),
  'kit-thread': landed('Thread ported: 38 item kinds draw as before; checks pass.', 5.9, 201, 19, 8900, 0, 200, 330),
  'kit-outputs': landed('Outputs and the diff viewer ported; checks pass.', 3.8, 132, 12, 5200, 0, 180, 330),
  'kit-composer': held({ ...under['kit-composer']!, week: 5.0, commits: 13, add: 5900 }, 'IME done; dictation next. Carries on Thursday.'),
  'kit-board': {
    ...under['kit-board']!,
    standing: 'ready',
    report: { kind: 'done', text: 'Board ported with its list motion; checks pass. Ready to land.', ago: 40 },
    week: 3.6,
    commits: 11,
    add: 4800,
  },
  'window-shell': held(
    {
      ...under['window-shell']!,
      asks: undefined,
      week: 6.9,
      commits: 12,
      add: 4700,
      said: [...under['window-shell']!.said, { from: 'you', text: 'Draw our own.', ago: 230 }],
    },
    'Own title bar on Linux done; tabs dragging next. Carries on Thursday.',
  ),
  'window-channels': {
    ...under['window-channels']!,
    standing: 'ready',
    report: { kind: 'done', text: 'All 58 channels typed and generated; checks pass.', ago: 15 },
    week: 5.1,
    commits: 13,
    add: 3900,
  },
  'runtime-records': landed('Records and moves in; all 14 modules pass their old tests.', 9.8, 330, 22, 9100, 0, 130, 310),
  'workers-grpc': {
    ...under['workers-grpc']!,
    standing: 'working',
    where: 'build-2',
    report: { kind: 'progress', text: 'Moved to build-2 (32 GB); handshake passes, streaming next.', ago: 9 },
    checks: 'passed',
    week: 4.0,
    commits: 7,
    said: [
      ...under['workers-grpc']!.said,
      { from: 'you', text: 'Move it to build-2 and carry on.', ago: 220 },
      { from: 'task', text: 'Moved to build-2 (32 GB); handshake passes, streaming next.', ago: 9 },
    ],
  } as Now,
  a11y: held({ ...under.a11y!, week: 3.9, commits: 8 }, 'Roles done; focus order next. Carries on Thursday.'),
  'runtime-agents': {
    standing: 'working',
    report: { kind: 'progress', text: 'Moved to GPT-6.2 Sol until Thursday; ACP sessions start and stream.', ago: 1 },
    week: 4.1,
    tokens: 120,
    commits: 6,
    unpushed: 0,
    checks: 'running',
    add: 2800,
    del: 0,
    started: 125,
    said: [
      { from: 'lead', text: 'Records landed: start. Sessions, turns and the fake agent first.', ago: 125 },
      {
        from: 'althar',
        text: 'Claude’s week ran out. Moved to GPT-6.2 Sol on Codex until Thursday at 09:00, as the project says.',
        ago: 2,
      },
    ],
    moved: { to: SOL_HIGH, until: 'Thursday 09:00' },
  },
  'runtime-git': held(
    {
      ...idle('Runtime wave 2'),
      week: 3.3,
      tokens: 98,
      commits: 5,
      add: 2200,
      started: 125,
      checks: 'passed',
      said: [{ from: 'lead', text: 'Records landed: start. Worktrees and fetch first.', ago: 125 }],
    },
    'Worktrees in; fetch and push next. Carries on Thursday.',
  ),
  'kit-settings': idle('Window: shell'),
  packaging: idle('Window: shell'),
  bench: {
    standing: 'working',
    report: { kind: 'progress', text: 'Cold start 410 ms against Electron’s 1.9 s; measuring scroll.', ago: 6 },
    week: 0.9,
    tokens: 30,
    commits: 3,
    unpushed: 0,
    checks: 'passed',
    add: 600,
    del: 0,
    started: 150,
    said: [{ from: 'althar', text: 'Claude’s week ran out. Moved to GPT-6.2 Sol on Codex until Thursday at 09:00.', ago: 2 }],
    moved: { to: SOL_MEDIUM, until: 'Thursday 09:00' },
  },
}

const out = AT.out
AT.landing = {
  'engine-layout': landed('Layout engine in the lead’s branch.', 4.9, 150, 0, 4100, 0, 900, 4300),
  'engine-text': landed('Text shaping in the lead’s branch.', 4.0, 120, 0, 2900, 0, 900, 4300),
  'engine-events': landed('Event loop in the lead’s branch.', 3.1, 90, 0, 1800, 0, 900, 4300),
  'kit-primitives': later(out['kit-primitives']!, 4300),
  'kit-chrome': later(out['kit-chrome']!, 4300),
  'runtime-store': later(out['runtime-store']!, 4300),
  'kit-thread': later(out['kit-thread']!, 4300),
  'kit-outputs': later(out['kit-outputs']!, 4300),
  'kit-board': landed('Board ported with its list motion.', 3.6, 120, 11, 4800, 0, 3000, 4300),
  'window-channels': landed('All 58 channels typed and generated.', 5.1, 150, 13, 3900, 0, 2900, 4300),
  'runtime-records': later(out['runtime-records']!, 4300),
  'workers-grpc': landed('Handshake and streaming over gRPC.', 6.2, 160, 12, 3400, 0, 2500, 4300),
  'window-shell': landed('Shell, own title bar everywhere, tabs.', 8.3, 260, 19, 6900, 0, 240, 4300),
  a11y: landed('Accessibility tree; VoiceOver and Orca read every screen.', 5.4, 170, 12, 3100, 0, 200, 4300),
  'runtime-agents': landed('Agents over ACP, on GPT-6.2 Sol then Opus.', 7.9, 230, 15, 5600, 0, 120, 4300),
  'kit-composer': {
    ...later(out['kit-composer']!, 4300),
    standing: 'conflict',
    report: { kind: 'failed', text: 'Conflicts with Kit: thread in kit/src/thread/composer.rs, which both changed.', ago: 20 },
    week: 6.8,
    commits: 18,
    checks: 'passed',
    said: [
      ...later(out['kit-composer']!, 4300).said,
      { from: 'task', text: 'Composer done: dictation, IME, history, quotes. Checks pass.', ago: 45 },
      { from: 'althar', text: 'Doesn’t merge into rust-rewrite: kit/src/thread/composer.rs changed in Kit: thread too.', ago: 20 },
    ],
  },
  'runtime-git': {
    ...out['runtime-git']!,
    standing: 'landing',
    report: { kind: 'done', text: 'Git and worktrees ported; checks pass. Ready to land.', ago: 35 },
    week: 6.1,
    commits: 14,
    add: 5300,
  },
  'kit-settings': {
    standing: 'ready',
    report: { kind: 'done', text: 'Every settings screen ported; checks pass. Ready to land.', ago: 50 },
    week: 3.0,
    tokens: 90,
    commits: 10,
    unpushed: 0,
    checks: 'passed',
    add: 4400,
    del: 0,
    started: 240,
    said: [{ from: 'task', text: 'Every settings screen ported; checks pass. Ready to land.', ago: 50 }],
  },
  packaging: {
    standing: 'ready',
    report: { kind: 'done', text: 'DMG and AppImage build; signing waits for the real certificate.', ago: 30 },
    week: 2.4,
    tokens: 60,
    commits: 8,
    unpushed: 0,
    checks: 'running',
    add: 900,
    del: 0,
    started: 240,
    said: [{ from: 'task', text: 'DMG and AppImage build; signing waits for the real certificate.', ago: 30 }],
  },
  bench: {
    standing: 'working',
    report: { kind: 'progress', text: 'Scroll holds 120 fps on the long thread; memory next.', ago: 4 },
    week: 1.6,
    tokens: 44,
    commits: 5,
    unpushed: 0,
    checks: 'passed',
    add: 800,
    del: 0,
    started: 4300,
    said: [{ from: 'task', text: 'Scroll holds 120 fps on the long thread; memory next.', ago: 4 }],
  },
}

/** Every task of the run, at the moment the bar picks. */
export const childrenAt = (moment: Moment): ReadonlyArray<Child> =>
  SHAPES.map((shape) => {
    const now = AT[moment][shape.slug]!
    return {
      ...shape,
      plan: shape.plan ?? 'Claude',
      waitsFor: shape.waitsFor ?? [],
      ...now,
      lead: now.lead ?? shape.lead,
      where: (now as { where?: string }).where ?? shape.where,
    } as Child
  })

export const titleOf = (slug: string): string => SHAPES.find((one) => one.slug === slug)?.title ?? slug

/** How the plans stand at each moment: percent of the week used, when it comes back, and the pace. */
export interface Usage {
  readonly claude: { readonly week: number; readonly fiveHour: number; readonly resets: string; readonly runsOutAt: string | null }
  readonly codex: { readonly week: number; readonly resets: string }
  /** What this run has taken of Claude's week, and of Codex's. */
  readonly run: { readonly claude: number; readonly codex: number; readonly tokens: number }
  /** Points of Claude's week an hour, at the pace of the last hour. */
  readonly pace: number
}

export const USAGE: Record<Moment, Usage> = {
  under: {
    claude: { week: 81, fiveHour: 64, resets: 'Thursday 09:00', runsOutAt: '15:40' },
    codex: { week: 34, resets: 'Saturday 18:00' },
    run: { claude: 52, codex: 6, tokens: 2140 },
    pace: 4.6,
  },
  out: {
    claude: { week: 100, fiveHour: 100, resets: 'Thursday 09:00', runsOutAt: null },
    codex: { week: 47, resets: 'Saturday 18:00' },
    run: { claude: 71, codex: 13, tokens: 3010 },
    pace: 0,
  },
  landing: {
    claude: { week: 22, fiveHour: 31, resets: 'next Thursday 09:00', runsOutAt: null },
    codex: { week: 58, resets: 'Saturday 18:00' },
    run: { claude: 96, codex: 19, tokens: 4120 },
    pace: 2.1,
  },
}

/** The order the lead lands the ready ones in, on rust-rewrite. */
export const LANDING_ORDER: Record<Moment, ReadonlyArray<string>> = {
  under: ['kit-thread', 'kit-outputs'],
  out: ['kit-board', 'window-channels'],
  landing: ['runtime-git', 'kit-settings', 'packaging', 'kit-composer'],
}

/** How rust-rewrite itself stands: its pull request to main, and its build. */
export const TRUNK: Record<Moment, { readonly pr: number | null; readonly build: 'passed' | 'failed' | 'running'; readonly note: string }> =
  {
    under: { pr: null, build: 'passed', note: 'Builds on Linux and macOS; 3 tasks landed on it.' },
    out: { pr: null, build: 'passed', note: 'Builds on Linux and macOS; 7 tasks landed on it.' },
    landing: { pr: 1702, build: 'failed', note: 'Build passes; 2 of 1,912 tests fail, in focus order.' },
  }

/** Minutes ago, as an ISO time. */
export const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString()

export const isDone = (one: Child) => one.standing === 'landed'
export const needsYou = (one: Child) => one.standing === 'asks' || one.standing === 'failed' || one.standing === 'conflict'
