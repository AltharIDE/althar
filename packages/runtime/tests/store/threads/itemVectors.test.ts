import type { ThreadItemKind } from '@althar/domain'
import { sha256Hex } from '@althar/persistence-sqlite'
import { vectors } from '@althar/testing/vectors'
import { expect, it } from 'vitest'

import { asKept, contentOf, type ItemContent, stepOf, storedOf, subjectOf } from '../../../src/store/threads/itemContent'

/*
 * What an item of each kind reads as, and is written back as, for the Rust that keeps it to do the same
 * (apps/runtime/crates/store/src/items): a content with every field its kind names, out of order and with fields it
 * doesn't, then each field of it with a value of every other shape in its place.
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/store/tests/vectors/items.json', import.meta.url))

const picture = {
  bytes: 4,
  zoom: 2,
  artifactId: 'a',
  sha256: null,
  mediaType: 'image/png',
  width: 2,
  height: null,
  name: 'p.png',
  why: 'unkept',
}
const file = { title: null, path: '/w/a.md', how: 'wrote', mediaType: 'text/markdown', bytes: 12, more: [1] }
const ended = { last: 'done', at: 't', code: 0, stopped: false, extra: 1 }
const weekly = {
  prompt: 'Look',
  name: 'Weekly',
  schedule: { at: '09:00', every: 'week', days: [1, 5] },
  zone: 'UTC',
  lead: { model: null, agentId: 'claude' },
  work: { end: null, kind: 'task', review: null, more: 1 },
  allowEverything: false,
  minutes: 30,
  late: 'once',
}

/** Every field of each kind, in another order than its schema's, with some it doesn't name. */
const SAMPLES: Readonly<Record<ThreadItemKind, Readonly<Record<string, unknown>>>> = {
  user_message: {
    comments: [{ path: 'a' }],
    text: 'Do it',
    unknown: { b: 1, a: 2 },
    sender: { via: 'window' },
    brought: 'codex',
    links: [{ url: 'u' }, 3],
    pictures: [],
    files: [{}],
  },
  agent_message: { files: [file, 'x'], text: 'Done “it”\n', answer: true, pictures: [picture, 4], brought: 'b', 7: 'seven' },
  agent_thought: { text: 'Hm', tokens: 3 },
  tool_call: {
    status: 'completed',
    title: 'Run it',
    kind: 'execute',
    rawInput: { command: 'ls', cwd: '/w' },
    locations: [{ line: 3, path: '/w/a' }, { path: 4, line: null }, 'x'],
    cut: ['content', 5],
    skill: { reported: true, names: ['a', 1] },
    mcp: { tool: 't', server: 's', acts: true, did: 'd', words: 'w', link: 'https://a.test', more: 1 },
    server: { down: 'd', name: 'n', agentId: 'claude' },
    web: { query: 'q', action: 'search', url: 'u' },
    subAgent: { type: 't', label: 'l', model: 'm', said: 's', guessed: true },
    parent: 'item',
    parentCall: 'call',
    althar: [{ input: { a: 'b' }, tool: 't', error: 'e' }],
    output: { sha256: 's', artifactId: 'a', lines: 1, bytes: 2, dropped: 3, error: null },
    exit: 0,
    diagnostic: { kind: 'x' },
    stopped: { why: 'x' },
    files: [file],
    pictures: [picture],
    zed: null,
  },
  plan: { entries: [{ status: 'pending', content: 'One', priority: 'high' }, null, { content: 2 }], at: 1 },
  step_result: {
    summary: 'It works',
    step: 'review',
    round: 1,
    title: 'Fix it',
    verdict: 'approve',
    findings: [{ title: 'x' }],
    change: { url: 'u' },
    built: 'built',
    evidence: [1],
    unverified: 'u',
    descriptions: { 'b/a': 'x', a: 1 },
    keptViews: [],
    gallery: {},
    afterMerge: { words: 'w', url: 'u', kept: true },
    instructions: [{ path: 'REVIEW.md', repository: 'web', branch: 'main', cut: false, extra: 1 }, { path: 'x' }],
    model: null,
    agentId: 'claude',
  },
  notice: {
    title: 'A line',
    source: 'runtime',
    severity: 'info',
    description: null,
    copy: { with: { host: 'h', a: 'b' }, key: 'k', later: 1 },
    details: 'd',
    links: [{ url: 'u', label: 'l', at: 2, more: 1 }, { url: 'u' }],
    logs: [{ log: null, name: 'n', url: 'u', missing: 'm', more: 1 }, { name: 'n' }],
    role: 'aside',
    about: 'stall',
    compaction: { summary: 's', status: 'completed', error: 'e' },
    task: { slug: 's', taskId: 't', title: 'T', threadId: 'th', more: 1 },
    errand: { quiet: true, id: 'e', merges: [{ url: null, label: 'l', task: 't', once: 'o' }, 3] },
    step: { name: 'n', kind: 'k', branch: 'b', toward: null, by: 'b', waits: 'w', thread: 't', attemptId: 'a' },
    offer: { what: 'x' },
    brought: { from: 'x' },
    failure: 'f',
    handover: true,
    lead: 'Claude Code',
    skills: [
      { path: '/s', name: 's', from: 'person', about: 1 },
      { path: '/s', name: 's', from: 'elsewhere' },
    ],
    hidden: false,
    situation: { state: 'x' },
    startFailed: { model: null, agentId: 'claude', effort: 'high' },
    startedAgain: 's',
    restarted: 'r',
    crashed: true,
    waitsForWorker: 'w',
    requestId: 'r',
    fixing: { findings: [{ title: 'x' }], url: 'u' },
  },
  task: { more: 1, taskId: 'task_1' },
  arrival: {
    kind: 'comment',
    source: 'github',
    from: 'ada',
    where: 'w',
    text: 't',
    verdict: null,
    path: 'p',
    line: 4,
    passed: 1,
    failed: 2,
    failing: ['a'],
    optional: [],
    logs: [{}],
    url: 'u',
    outsider: false,
    bot: { name: 'n', login: 'l', trusted: true },
  },
  question: { message: 'Which?', attentionId: 'att_1', toolCallId: null, fields: [{ id: 'a' }], said: 1 },
  run: {
    launchId: 'l',
    where: 'here',
    taskId: null,
    runnableId: 'r',
    name: 'dev',
    branch: 'b',
    ref: { which: 'w', kind: 'k' },
    command: 'npm start',
    url: 'http://localhost:1',
    shown: 's',
    startedAt: 't',
    ended,
  },
  issue_draft: {
    product: 'linear',
    draftId: 'draft_1',
    tracker: 'Merrymake',
    container: 'MER',
    title: 'T',
    body: 'B',
    labels: ['bug'],
    priority: null,
    state: 'filed',
    error: null,
    issue: { url: 'u', key: 'MER-1', number: 1 },
    fields: [
      { to: 'x', field: 'status' },
      { remove: [], field: 'labels', add: ['bug'] },
    ],
    direct: false,
    leftOff: ['a'],
    waitingUntil: null,
    revision: 2,
    older: 1,
  },
  setup: {
    command: 'npm ci',
    repository: 'web',
    kept: true,
    startedAt: 't',
    cloned: ['node_modules', 4],
    copied: ['.env'],
    ended: { missing: ['x', 1], timedOut: true, ...ended },
  },
  push_request: {
    where: 'owner/web',
    url: 'u',
    product: 'github',
    head: 'h',
    commits: [{ subject: 's', sha: 'x', author: 'a' }],
    count: 1,
    moved: false,
    blocked: null,
    state: 'open',
    settledAt: null,
    note: 'later',
  },
  review_draft: {
    number: 4,
    draftId: 'review_1',
    product: 'github',
    repository: 'owner/web',
    url: 'u',
    title: 'T',
    author: 'ada',
    outside: true,
    fork: false,
    drafter: null,
    account: 'me',
    suggested: 'comment',
    verdict: null,
    summary: 's',
    comments: [{ path: 'a.ts', id: 'c', line: 2, body: 'b', severity: 'nit', kept: true, was: 1 }],
    state: 'pending',
    error: null,
    review: { at: 't', url: 'u' },
    automation: { name: 'n', id: 'a', postsReviews: true },
    revision: 1,
    instructions: [{ path: 'REVIEW.md', repository: 'web', branch: 'main', cut: false }],
  },
  issue_changes: {
    note: null,
    changesId: 'changes_1',
    noteUrl: 'u',
    task: 'MER-2',
    state: 'applied',
    error: null,
    direct: true,
    issues: [
      {
        key: 'MER-1',
        product: 'linear',
        tracker: 'Merrymake',
        url: 'u',
        title: 'T',
        from: 'Todo',
        became: null,
        changes: [{ to: null, field: 'due' }],
        applied: true,
        error: null,
      },
    ],
  },
  automation: {
    wasState: 'on',
    automationId: 'auto_1',
    revision: 1,
    definition: weekly,
    was: { ...weekly, schedule: { every: 'pullRequestOpened', only: [{ value: 'x', field: 'title', match: 'contains' }] } },
    ask: { done: false, what: 'run' },
    state: 'on',
    nextAt: null,
  },
  pictures: { source: 'screenshot', pictures: [picture], more: 1 },
  task_ask: { move: 'stop', taskId: 'task_1', threadId: 'th', slug: 's', title: 'T', to: 'x', why: null, state: 'open', said: null },
  setting: {
    section: 'rules',
    changeId: null,
    title: 'T',
    project: null,
    moves: [{ label: 'l', key: 'k', before: 'a', after: 'b', changes: ['c'], more: 1 }],
    by: { title: null, kind: 'lead', taskId: 'task_1' },
    loosens: true,
    words: 'w',
    why: null,
    state: 'asked',
    said: null,
  },
  small_change: {
    threadId: 'th',
    taskId: 'task_1',
    slug: 's',
    title: 'T',
    lead: { model: null, agentId: 'claude' },
    skips: ['plan'],
    reviewAfterMerge: true,
    steps: [{ what: 'w', key: 'started', at: null, done: true }],
    change: null,
    review: null,
    fullTask: { slug: 's', taskId: 't', threadId: 'th', title: 'T' },
    reviewBefore: { findings: 0, state: 'clear', at: null },
    afterMerge: { task: null, project: 'major', holds: 'major' },
    reviewer: null,
    reviewAfter: { item: null, state: 'quiet', findings: 1, at: 't' },
  },
  model_move: {
    kept: false,
    taskId: 'task_1',
    from: { model: 'large', agentId: 'claude' },
    to: { model: 'small', agentId: 'claude' },
    why: { plan: 'p', percent: 92, window: 'w', resetsAt: null },
  },
  canvas: {
    name: 'n',
    canvasId: 'c',
    title: 't',
    canvasKind: 'page',
    entry: 'index.html',
    version: 2,
    note: null,
    action: 'published',
    open: true,
  },
  merge_line: {
    rows: [{ title: 'T', number: 4, url: 'u', state: 'waiting', extra: true, reason: 'r' }],
    key: 'main',
    branch: null,
    at: 'later',
  },
  artifact: { title: 't', taskId: 'task_1', threadId: 'th', projectId: 'p', version: null },
}

/** A value of every shape, to stand where another belongs. */
const ODD: ReadonlyArray<unknown> = [null, true, 3, 'words', [], [3, null, {}, 'x'], {}, { a: 1 }, { a: 'b', 2: 'x' }]

const read = (kind: ThreadItemKind, json: string) => {
  const content = contentOf(kind, json)
  if (content === undefined) return null
  return {
    read: JSON.stringify(content),
    stored: storedOf(kind, content),
    subject: subjectOf(kind, content),
    step: stepOf(kind, content),
  }
}

const KINDS = Object.keys(SAMPLES) as ReadonlyArray<ThreadItemKind>

it('reads each kind as it is kept, and writes back what it read', () => {
  for (const kind of KINDS) {
    const sample = JSON.stringify(SAMPLES[kind])
    const content = contentOf(kind, sample)
    // Every field the sample says reads, so the samples of the cards are read whole.
    expect(Object.keys(content ?? {}).toSorted()).toEqual(Object.keys(SAMPLES[kind]).toSorted())
    const whole = [sample, ' {"a": 1}', 'null', '[]', '[1]', '"text"', '3', 'not json', '']
    vector(
      `${kind} as kept`,
      whole,
      whole.map((json) => read(kind, json)),
    )
    // Each field with a value of another shape in its place, or left out: what both read, by its digest.
    const odd = Object.fromEntries(
      Object.keys(SAMPLES[kind]).map((field) => [
        field,
        [...ODD, undefined].map((value) => sha256Hex(JSON.stringify(read(kind, JSON.stringify({ ...SAMPLES[kind], [field]: value }))))),
      ]),
    )
    vector(`${kind} with odd fields`, { sample, odd: ODD.map((value) => JSON.stringify(value)) }, odd)
  }
})

it('writes what its writer changed, and the rest as it was kept', () => {
  const json = JSON.stringify({
    zed: 1,
    status: 'pending',
    mcp: { server: 's', tool: 4 },
    exit: 'x',
    althar: [3, { tool: 't' }],
    title: 'T',
  })
  const content = contentOf('tool_call', json) as ItemContent<'tool_call'>
  const { mcp: _mcp, exit: _exit, ...without } = content as typeof content & { readonly mcp?: unknown }
  vector('changed', json, {
    set: storedOf('tool_call', { ...content, status: 'completed', exit: 2, kind: 'execute' }),
    without: storedOf('tool_call', without),
    added: storedOf('tool_call', { ...content, althar: [...(asKept(content, 'althar') as ReadonlyArray<never>), { tool: 'u' }] }),
  })
  // The paths of the cases are Unix's: on Windows node reads them another way.
  if (process.platform !== 'win32') kept()
})
