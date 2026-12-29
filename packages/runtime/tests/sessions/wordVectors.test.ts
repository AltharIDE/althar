import { knownModelName, type LineComment } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import { withLineComments } from '../../src/connections/codeHosts/lineComments'
import { contextFull } from '../../src/sessions/briefs/compact'
import { acceptingOf } from '../../src/sessions/input/admission'
import { forTask, type StandIn } from '../../src/sessions/standIn'
import {
  askedFor,
  asTold,
  canvasesFolderOf,
  compactedWords,
  cwdOf,
  foldersOf,
  localBrief,
  onlyReads,
  ownPlacesOf,
  passedOn,
  passedOnOf,
  promptFor,
  sentWithWords,
  skillsSaid,
  startIn,
  steeredFor,
  type ThreadContext,
  toolRoleOf,
  upFrontSaid,
} from '../../src/sessions/state'
import { timingsFrom, toolClock } from '../../src/sessions/turns/times'
import { waitWords, workerNameFor } from '../../src/sessions/workerWaitWords'
import { awayWords } from '../../src/store/plans/workerWait'

/*
 * What a session says, and works out of what it is given, for the Rust to say the same
 * (apps/runtime/crates/sessions/tests/words.rs). A case's `does` names the function, and `given` what it is given.
 */

const FILE = new URL('../../../../apps/runtime/crates/sessions/tests/vectors/words.json', import.meta.url)
const { kept, vector } = vectors(FILE)
// The paths of the cases are Unix's: on Windows node joins them another way.
if (process.platform !== 'win32') afterAll(kept)

/** The cases of one function, by name. */
const cases = <Given>(does: string, work: (given: Given) => unknown, all: Readonly<Record<string, Given>>) =>
  it(does, () => {
    for (const [name, given] of Object.entries(all)) vector(`${does}: ${name}`, { does, given }, work(given) ?? null)
  })

const REVIEW = {
  repository: ['acme', 'app'],
  number: 12,
  url: 'https://github.com/acme/app/pull/12',
  title: 'Count from zero',
  author: 'someone',
  member: true,
  fork: null,
  outside: false,
  head: 'a'.repeat(40),
  base: 'main',
  baseCommit: 'b'.repeat(40),
  additions: 3,
  deletions: 1,
  changedFiles: 1,
  words: { noun: 'pull request', short: 'PR', prefix: '#' },
}
const now = (body: string, more: object = {}) => ({ body, disposition: 'after_current', ...more })
const BRIEF = { text: 'You lead this.', closing: 'Begin.' }

describe('what a turn says', () => {
  type Prompt = { readonly inputs: Parameters<typeof promptFor>[0]; readonly brief?: typeof BRIEF; readonly news?: string }
  const EVERY = now('Do it.', { cutShort: 'Codex', withheld: 2, filesGone: 3, dictated: 1 })
  cases<Prompt>('prompt', ({ inputs, brief, news }) => promptFor(inputs, brief, news ?? null), {
    'one input': { inputs: [now('Hello.')] },
    'two inputs': { inputs: [now('Hello.'), now('And this.')] },
    'a burst that interrupts': { inputs: [now('Hello.'), now('Stop that.', { disposition: 'interrupt_and_continue' })] },
    'a new session with nothing waiting': { inputs: [], brief: BRIEF },
    'a new session with nothing waiting, and news': { inputs: [], brief: BRIEF, news: 'It merged.' },
    'a new session with words': { inputs: [now('Hello.')], brief: BRIEF },
    'a new session with news and words': { inputs: [now('Hello.')], brief: BRIEF, news: 'It merged.' },
    'news and words': { inputs: [now('Hello.')], news: 'It merged.' },
    'news alone': { inputs: [], news: 'It merged.' },
    'nothing at all': { inputs: [] },
    'news and a burst that interrupts': { inputs: [now('Stop.', { disposition: 'interrupt_and_continue' })], news: 'It merged.' },
    'everything said of an input': { inputs: [EVERY] },
    'one image withheld and one file gone, no words': { inputs: [now('', { withheld: 1, filesGone: 1, dictated: 1 })] },
    'dictated words': { inputs: [now('Hello alpha.', { dictated: 1 })] },
    'nothing said, after a limit': { inputs: [now('', { cutShort: 'Codex' })] },
  })
  cases<Prompt['inputs']>('steered', steeredFor, {
    'one input': [now('Look here.', { disposition: 'interrupt_and_continue' })],
    'two, one dictated': [now('Look here.'), now('And there.', { disposition: 'interrupt_and_continue', dictated: 1 })],
  })
  cases<{ images: number; files: number; withheld: number; gone: number }>(
    'sent with',
    ({ images, files, ...left }) =>
      sentWithWords({ images: Array.from({ length: images }), files: Array.from({ length: files }), ...left }),
    {
      nothing: { images: 0, files: 0, withheld: 0, gone: 0 },
      'an image': { images: 1, files: 0, withheld: 0, gone: 0 },
      'a file': { images: 0, files: 1, withheld: 0, gone: 0 },
      'an image and a file': { images: 1, files: 1, withheld: 0, gone: 0 },
      'several, some it can’t have': { images: 2, files: 3, withheld: 1, gone: 1 },
      'only what it can’t have': { images: 0, files: 0, withheld: 4, gone: 5 },
    },
  )
  cases<{ commands?: string; prompt: string }>(
    'as told',
    ({ commands, prompt }) => asTold({ commands } as Parameters<typeof asTold>[0], prompt),
    {
      'words, on an agent of its own commands': { commands: 'althar', prompt: 'Hello / there' },
      'a slash, on an agent of its own commands': { commands: 'althar', prompt: '  \n/review it' },
      'a compaction': { commands: 'althar', prompt: '/compact' },
      'a compaction with more': { commands: 'althar', prompt: '/compact now' },
      'a slash, on an agent that takes them': { commands: 'person', prompt: '/review it' },
      'a slash, on an agent that says nothing of them': { prompt: '/review it' },
    },
  )
  cases<{ body: string; from?: string }>(
    'passed on',
    ({ body, from }) => {
      const told = passedOn(body, from)
      return { told, by: passedOnOf(told) ?? null }
    },
    {
      'by the coordinator': { body: 'Look at this.' },
      'by another lead': { body: 'Look at this.\n\nAnd that.', from: 'Fix “the” total' },
      'by a lead whose title breaks a line': { body: 'Look at this.', from: 'Fix\nit' },
      'by a lead, of another’s words': { body: 'The lead of “x” passes this on:\n\nWords', from: 'y' },
    },
  )
  cases<string>('passed on by', passedOnOf, { 'no one': 'Look at this.', 'a lead of no title': 'The lead of “” passes this on:\n\nWords' })
})

describe('what the person says of a diff', () => {
  const line = (path: string, code: LineComment['code'], more: Partial<LineComment> = {}): LineComment => ({
    path,
    side: 'new',
    start: 12,
    end: 12 + code.length - 1,
    code,
    note: 'Use the shared one.',
    ...more,
  })
  const added = (text: string) => ({ kind: 'added' as const, text })
  type Commented = { readonly body: string; readonly comments: ReadonlyArray<LineComment> }
  cases<Commented>('comments', ({ body, comments }) => withLineComments(body, comments), {
    none: { body: ' As it was. ', comments: [] },
    'one of a line': { body: ' Look at this.\n', comments: [line('src/router.ts', [added('const limit = 5')])] },
    'several, with no words of their own': {
      body: ' \n',
      comments: [
        line('README', [added('Words'), { kind: 'context', text: 'More' }]),
        line('.env', [added('A=1')], { note: ' \n' }),
        line('a.b/c.TSX', [added('```ts'), added('a ```` b')]),
        line('odd.no such', [added('')]),
      ],
    },
    'on lines taken out': {
      body: 'Why?',
      comments: [
        line('src/old.ts', [{ kind: 'removed', text: 'const wait = 1' }], { side: 'old', under: 2 }),
        line('src/new.ts', [{ kind: 'removed', text: 'a' }, added('b'), { kind: 'context', text: '' }]),
      ],
    },
  })
})

describe('what an agent is told of itself', () => {
  type Used = { readonly used: number } | null
  cases<{ name: string; before: Used; after: Used }>('compacted', ({ name, before, after }) => compactedWords(name, before, after), {
    neither: { name: 'Codex', before: null, after: null },
    'only before': { name: 'Codex', before: { used: 1000 }, after: null },
    'only after': { name: 'Codex', before: null, after: { used: 1000 } },
    both: { name: 'Codex', before: { used: 182_400 }, after: { used: 12_345 } },
    'to nothing': { name: 'Codex', before: { used: 999 }, after: { used: 0 } },
  })
  cases<boolean>('local', localBrief, { one: false, several: true })
  cases<Parameters<typeof askedFor>[0]>('asked for', askedFor, {
    'nothing kept': { title: 'Fix it', description: 'Now', request: null },
    'its title': { title: 'Fix it', description: 'Now', request: 'Fix it' },
    'its title and description': { title: 'Fix it', description: 'Now', request: 'Fix it\n\nNow' },
    'more than that': { title: 'Fix it', description: 'Now', request: 'Fix it, please' },
  })
  cases<{ commands: Array<string>; hosts: Array<string>; deniedHosts: Array<string>; writes: Array<string> }>('up front', upFrontSaid, {
    nothing: { commands: [], hosts: [], deniedHosts: [], writes: [] },
    'commands and caches': { commands: ['bun test', 'git push'], hosts: [], deniedHosts: [], writes: ['~/.bun', '~/.cache'] },
  })
  cases<Array<string>>('skills', (given) => skillsSaid(given.map((id) => ({ id }))), { one: ['debugging'], two: ['debugging', 'planning'] })
  cases<{ context: Parameters<typeof contextFull>[0]; lead: boolean }>('full', ({ context, lead }) => contextFull(context, lead), {
    'not known': { context: null, lead: true },
    'of no size': { context: { used: 10, size: 0 }, lead: true },
    'just under': { context: { used: 799, size: 1000 }, lead: false },
    'just at': { context: { used: 800, size: 1000 }, lead: false },
    'a lead of a large window': { context: { used: 200_000, size: 1_000_000 }, lead: true },
    'a lead just under its most': { context: { used: 199_999, size: 1_000_000 }, lead: true },
    'a coordinator of a large window': { context: { used: 200_000, size: 1_000_000 }, lead: false },
  })
})

describe('where a thread’s agent works', () => {
  const at = (worktree: string, more: object = {}) => ({ worktree, within: null, local: 0, ...more })
  const task = (cwd: string, repositories: ReadonlyArray<object>, more: object = {}) =>
    ({ role: 'task', cwd, repositories, review: null, trust: null, ...more }) as unknown as ThreadContext

  cases<ThreadContext>(
    'places',
    (thread) => ({
      cwd: cwdOf(thread),
      folders: foldersOf(thread),
      onlyReads: onlyReads(thread),
      toolRole: toolRoleOf(thread),
      ...(thread.role === 'task'
        ? { own: ownPlacesOf(thread), canvases: canvasesFolderOf(thread), startIn: startIn(thread.repositories) }
        : {}),
    }),
    {
      'a lead in one repository': task('/work/app', [at('/work/app')]),
      'a lead in a folder of one': task('/work/app/packages/ui', [at('/work/app', { within: 'packages/ui' })]),
      'a lead of several, one Local': task('/work', [at('/work/app'), at('/work/site', { local: 1, within: 'docs' })]),
      'a lead of none yet': task('/work', []),
      'a review’s lead': task('/work/app', [at('/work/app')], { review: REVIEW }),
      'a review’s lead that may run it': task('/work/app', [at('/work/app')], { review: REVIEW, trust: 'safe' }),
      'the coordinator': { role: 'coordinator', folder: { folder: '/copies', repositories: [] } } as unknown as ThreadContext,
      'a reviewer': {
        role: 'reviewer',
        cwd: '/review/app',
        repositories: [at('/review/app'), at('/review/site')],
      } as unknown as ThreadContext,
    },
  )
})

describe('where a turn’s time went', () => {
  cases<string | null>('timings', timingsFrom, {
    'none kept': null,
    'nothing readable': '{',
    'no object': '4',
    nothing: 'null',
    'an empty object': '{}',
    'a list': '[1]',
    everything: JSON.stringify({
      place: 10.5,
      session: 20.4,
      starting: 'handover',
      work: 100,
      tools: 250,
      ready: 7,
      copies: 3,
      first: 400,
      changes: [{ name: 'one', commits: 2 }, { name: 'none', commits: 0 }, { commits: 2 }, null, 'x', { name: 'odd', commits: '3' }],
    }),
    'what isn’t a time': JSON.stringify({
      place: -4,
      session: '5',
      starting: 'other',
      work: null,
      tools: 3,
      ready: -1,
      copies: 'x',
      first: 0,
      changes: {},
    }),
    started: JSON.stringify({ starting: 'start', work: 50, tools: 20, first: 5 }),
  })
  type Heard = readonly [tag: string, id: string, status: string | undefined, at: number]
  cases<{ events: ReadonlyArray<Heard>; until: number }>(
    'tools',
    ({ events, until }) => {
      const clock = toolClock()
      for (const [_tag, toolCallId, status, at] of events)
        clock.heard({ _tag, toolCallId, status } as unknown as Parameters<typeof clock.heard>[0], at)
      return clock.total(until)
    },
    {
      none: { events: [['AgentMessageChunk', '', undefined, 5]], until: 10 },
      'one, whole': {
        events: [
          ['ToolCall', 'a', 'pending', 5],
          ['ToolCallUpdate', 'a', 'completed', 25],
        ],
        until: 100,
      },
      'two at once': {
        events: [
          ['ToolCall', 'a', 'pending', 5],
          ['ToolCall', 'b', 'in_progress', 10],
          ['ToolCallUpdate', 'a', undefined, 12],
          ['ToolCallUpdate', 'a', 'failed', 20],
          ['ToolCallUpdate', 'b', 'completed', 40],
        ],
        until: 100,
      },
      'one still open': { events: [['ToolCall', 'a', 'pending', 5]], until: 30 },
      'one already ended': {
        events: [
          ['ToolCall', 'a', 'completed', 5],
          ['ToolCallUpdate', 'b', undefined, 6],
        ],
        until: 30,
      },
      'one first heard of as it runs': { events: [['ToolCallUpdate', 'b', 'in_progress', 6]], until: 30 },
      'a clock set back': {
        events: [
          ['ToolCall', 'a', 'pending', 50],
          ['ToolCallUpdate', 'a', 'completed', 25],
        ],
        until: 10,
      },
      'a clock set back, one open': { events: [['ToolCall', 'a', 'pending', 50]], until: 10 },
    },
  )
})

describe('where a message lands', () => {
  const free = {
    turnRunning: false,
    handingOver: false,
    nextLead: false,
    moved: false,
    claimed: false,
    compactQueued: false,
    waitingForPlace: false,
  }
  cases<typeof free>('accepting', acceptingOf, {
    'nothing under way': free,
    ...Object.fromEntries(Object.keys(free).map((one) => [one, { ...free, [one]: true }])),
  })
})

describe('a lead that waits for its worker', () => {
  const WORKER = 'wrk_0123456789abcdef'
  type Workers = Parameters<typeof workerNameFor>[0]
  type Named = {
    readonly enrolled?: string
    readonly listed?: string | null
    readonly platform?: string
    readonly none?: boolean
    readonly held?: object
  }
  const platform = ({ enrolled, listed, platform, none, held }: Named): Workers =>
    none === true
      ? undefined
      : ({
          ...(enrolled === undefined ? {} : { enrolled: () => [{ workerId: WORKER, name: enrolled }] }),
          list: () =>
            listed === undefined
              ? []
              : [
                  {
                    workerId: WORKER,
                    ...(listed === null ? {} : { name: listed }),
                    ...(platform === undefined ? {} : { capacity: { platform } }),
                  },
                ],
          ...(held === undefined ? {} : { held: () => held }),
        } as unknown as Workers)
  cases<Named>('worker name', (named) => workerNameFor(platform(named), 'proj_1' as ProjectId, WORKER), {
    'on the workspace’s list': { enrolled: 'Studio', listed: 'Other' },
    'on the project’s': { listed: 'Studio' },
    'a Mac of no name': { listed: null, platform: 'macos' },
    'a Windows computer of no name': { listed: null, platform: 'windows' },
    'one of no name': { listed: null, platform: 'linux' },
    'one that says nothing': { listed: null },
    'on none': {},
    'with no workers': { none: true },
  })
  type Wait = { readonly hold: Parameters<typeof waitWords>[3]; readonly held?: string; readonly own?: boolean; readonly uses?: object }
  cases<Wait>(
    'worker wait',
    ({ hold, held, own, uses }) =>
      waitWords(
        platform({ enrolled: 'Studio', ...(uses === undefined ? {} : { held: uses }) }),
        'proj_1' as ProjectId,
        WORKER,
        hold,
        held === undefined ? undefined : { title: held },
        own === true,
      ),
    {
      away: { hold: { kind: 'away' } },
      'never connected': { hold: { kind: 'away', never: true } },
      updating: { hold: { kind: 'updating' } },
      full: { hold: { kind: 'full', running: 3, atOnce: 3 } },
      'at another run': { hold: { kind: 'busy' } },
      'at another task’s': { hold: { kind: 'busy' }, held: 'Fix the total' },
      'at this task’s own': { hold: { kind: 'busy' }, held: 'Fix the total', own: true },
      'held by a Run': { hold: { kind: 'busy' }, uses: { agents: 0, commands: 1 } },
      'held by another task’s Run': { hold: { kind: 'busy' }, held: 'Fix the total', uses: { agents: 0, commands: 2 } },
      'held by an agent and a Run': { hold: { kind: 'busy' }, held: 'Fix the total', uses: { agents: 1, commands: 2 } },
      'held by nothing known': { hold: { kind: 'busy' }, held: 'Fix the total', uses: { agents: 0, commands: 0 } },
    },
  )
  cases<boolean>('worker away', (never) => awayWords('Studio', { kind: 'away', never }), { 'for a while': false, 'as ever': true })
})

describe('who leads for another', () => {
  const same = (a: { readonly model: string | null }, b: { readonly model: string | null }) =>
    a.model?.split('/').at(-1) === b.model?.split('/').at(-1)
  const kept: StandIn = {
    agentId: 'opencode',
    model: 'opencode-go/kimi',
    effort: 'high',
    accountId: 'acc_go',
    until: '2020-01-01T00:00:00.000Z',
    why: 'low',
  }
  type On = { readonly agentId: string; readonly model: string | null }
  const lead = { agentId: 'opencode', model: 'opencode-go/sol' as string | null, effort: 'medium' as string | null }
  cases<{ standsIn: StandIn; on: On; lead?: typeof lead }>('for task', (given) => forTask(given.standsIn, given.on, given.lead, same), {
    'a task with no lead': { standsIn: kept, on: { agentId: 'codex', model: 'sol' } },
    'a lead on no model': { standsIn: kept, on: { agentId: 'codex', model: 'sol' }, lead: { ...lead, model: null } },
    'on the task’s own model': { standsIn: kept, on: { agentId: 'codex', model: 'sol' }, lead },
    'for the task’s own model': { standsIn: { ...kept, model: 'opencode-go/sol' }, on: { agentId: 'claude-code', model: 'opus' }, lead },
    'for the task’s own, on none': {
      standsIn: { ...kept, model: 'opencode-go/sol', why: 'stall', attemptId: 'natt_1' },
      on: { agentId: 'claude-code', model: null },
      lead,
    },
    'for another model': { standsIn: kept, on: { agentId: 'claude-code', model: 'opus' }, lead },
    'for no model in particular': { standsIn: { ...kept, model: null }, on: { agentId: 'claude-code', model: 'opus' }, lead },
  })
})

describe('a model as people know it', () => {
  type Named = { readonly id: string; readonly name: string }
  const codex = { id: 'codex', name: 'Codex' }
  const claude = { id: 'claude-code', name: 'Claude Code' }
  const open = { id: 'opencode', name: 'OpenCode' }
  const of = (agent: Named, id: string, name: string) => ({ agent, model: { id, name } })
  cases<{ agent: Named; model: Named }>('model name', ({ agent, model }) => knownModelName(agent, model), {
    'a version alone': of(codex, 'gpt-6.2-sol', '6.2 Sol'),
    'a version with its family': of(codex, 'gpt-6.2-sol', 'GPT-6.2 Sol'),
    'a family of four letters': of(open, 'go/kimi-3', '3 Turbo'),
    'a family left out': of(claude, 'swift', 'Swift 2'),
    'a family said': of(claude, 'swift', 'claude Swift 2'),
    'a default': of(claude, 'default', 'Default (recommended)'),
    'another’s default': of(open, 'default', 'DEFAULT'),
    'a word that starts so': of(open, 'x', 'Defaulted'),
    'a provider before it': of(open, 'zen/glm-5', 'Zen/GLM-5'),
    'two providers before it': of(open, 'a/b/glm-5', 'Zen/Go/ GLM-5 '),
    'a provider before a version': of(open, 'zen/glm-5', 'Zen/5 Air'),
    'a version of an id that says no family': of(open, 'zen/5', '5 Air'),
    'an empty name': of(open, 'zen/5', ''),
  })
})
