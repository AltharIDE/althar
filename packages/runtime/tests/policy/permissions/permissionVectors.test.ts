import {
  type ActorId,
  CommandEnvelope,
  type CommandId,
  type DeviceId,
  type ProjectId,
  type RuntimeInstanceId,
  type WorkspaceId,
} from '@althar/domain'
import type { FieldAnswer, PermissionRequest, Question, QuestionField } from '@althar/provider-adapters'
import { Commands } from '@althar/persistence-sqlite'
import { codexLikeMeanings } from '@althar/provider-adapters/testing'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect, Fiber, Layer, Queue } from 'effect'
import { SqlClient } from 'effect/sql'

import { type Judgment, PermissionJudge } from '../../../src/policy/permissions/judge'
import { type RequestContext, Permissions } from '../../../src/policy/permissions/permissions'
import { type Answered, Questions } from '../../../src/policy/permissions/questions'
import { Policies, type RulesChange } from '../../../src/policy/policies'
import { Instance } from '../../../src/store/instance/instance'
import { Live, type LiveEvent } from '../../../src/store/instance/live'
import { FollowUps } from '../../../src/store/records/followUps'
import type { DecisionSender } from '../../../src/store/records/envelope'
import {
  at,
  BASE,
  COORDINATOR,
  DEVICE,
  idOf,
  overStore,
  PERSON,
  placed,
  PROJECT,
  readRows,
  row,
  SESSION,
  SYSTEM,
  TASK,
  THREAD,
} from '../../support/storeVectors'
import { settle } from '../../support/support'

/*
 * What an agent asks leave for, and what it asks the person, step by step: each decided, judged, left to the person,
 * answered, set aside, answered later or withdrawn, with what the record keeps of it and what the clients hear, for the
 * Rust that does each to do the same (apps/runtime/crates/place/src/policy/{permissions,questions,tally}).
 */

const FILE = new URL('../../../../../apps/runtime/crates/place/tests/vectors/permissions.json', import.meta.url)

const COORDINATES = idOf('act', 3)
const INSTANCE = idOf('rt', 1)
/** A worktree that isn't there, so its branch is never read. */
const WORKTREE = '/althar/none/checkout'
const LEAD = { role: 'task', context: { worktree: WORKTREE, defaultBranch: 'main', taskBranch: 'althar/fix' } } as const

interface Asks {
  readonly do: 'ask'
  readonly name: string
  /** `null`: the coordinator's, of no task. */
  readonly task?: string | null
  readonly session?: string
  readonly rules?: RequestContext['rules']
  readonly sandbox?: { readonly outside: ReadonlyArray<string>; readonly unsandboxed: boolean }
  /** Where its shell is now. */
  readonly shell?: string
  readonly request: PermissionRequest
}

type Step =
  | Asks
  /** What an ask was answered in the end. */
  | { readonly do: 'told'; readonly name: string }
  /** Its turn is stopped, or it takes the ask back. */
  | { readonly do: 'let go'; readonly name: string }
  | {
      readonly do: 'answer'
      readonly of: string
      readonly decision: 'allow' | 'reject'
      readonly reason?: string
      readonly always?: 'exact' | 'prefix' | 'kind'
      readonly sender?: DecisionSender['kind']
      /** The command it comes as, where one comes again. */
      readonly command?: number
    }
  | { readonly do: 'set aside'; readonly of: string }
  /** As a call set aside in the moment its agent goes: written, and not noted yet. */
  | { readonly do: 'written aside' }
  | { readonly do: 'forget allowed'; readonly task?: string }
  | { readonly do: 'reached'; readonly of: string; readonly device: string }
  | { readonly do: 'set'; readonly change: RulesChange }
  | { readonly do: 'reconsider' }
  | { readonly do: 'allow everything'; readonly on: boolean; readonly task?: string }
  | { readonly do: 'withdraw all' }
  | { readonly do: 'question'; readonly name: string; readonly session?: string; readonly question: Question }
  | {
      readonly do: 'say'
      readonly of: string
      readonly answers: Readonly<Record<string, FieldAnswer>>
      readonly keep?: boolean
      readonly sender?: DecisionSender['kind']
    }
  | { readonly do: 'tell'; readonly of: string }
  | { readonly do: 'release' }

interface Case {
  readonly seed?: ReadonlyArray<string>
  /** What the project's rules are changed to before anything is asked. */
  readonly rules?: RulesChange
  /** What the coordinator says, in turn, and what the person changes while it judges. */
  readonly judgments?: ReadonlyArray<{ readonly judgment: Judgment; readonly meanwhile?: RulesChange }>
  readonly steps: ReadonlyArray<Step>
}

const OPTIONS: PermissionRequest['options'] = [
  { optionId: 'allow_once', name: 'Allow', kind: 'allow_once' },
  { optionId: 'decline', name: 'Deny', kind: 'reject_once' },
]

const runs = (command: string, more: Partial<PermissionRequest> = {}): PermissionRequest => ({
  sessionId: 'provider-session',
  toolCallId: 'call-1',
  title: command,
  kind: 'execute',
  paths: [],
  rawInput: { command },
  options: OPTIONS,
  ...more,
})

const ask = (name: string, request: PermissionRequest | string, more: Partial<Asks> = {}): Step => ({
  do: 'ask',
  name,
  request: typeof request === 'string' ? runs(request) : request,
  ...more,
})
const told = (name: string): Step => ({ do: 'told', name })
const allow = (of: string, more: Partial<Extract<Step, { do: 'answer' }>> = {}): Step => ({ do: 'answer', of, decision: 'allow', ...more })
const refuse = (of: string, more: Partial<Extract<Step, { do: 'answer' }>> = {}): Step => ({
  do: 'answer',
  of,
  decision: 'reject',
  ...more,
})

const judgment = (decision: Judgment['decision'], reason: string): Judgment => ({
  decision,
  reason,
  agentId: 'claude-code',
  model: 'large',
  accountId: idOf('acct', 1),
  sessionId: 'judge-1',
  cost: { amount: 0.02, currency: 'USD' },
  usage: { inputTokens: 1200, outputTokens: 40, totalTokens: 1240, cachedReadTokens: 900 },
  durationMs: 900,
})

const automated = (parts: unknown): ReadonlyArray<string> => [
  row('automation_definitions', {
    automation_id: idOf('auto', 1),
    project_id: PROJECT,
    number: 1,
    name: 'Nightly',
    prompt: 'Look',
    parts: JSON.stringify(parts),
    made_by_actor_id: PERSON,
    made_at: at(-30),
  }),
  row('automation_occurrences', {
    id: idOf('occ', 1),
    project_id: PROJECT,
    automation_id: idOf('auto', 1),
    definition: 1,
    cause: 'schedule',
    slot: at(-30),
    state: 'running',
    task_id: TASK,
    due_at: at(-30),
    fired_at: at(-30),
  }),
]

const NO_SESSION = idOf('sess', 9)
const COORDINATED = { permissions: 'coordinator', allowEverything: false, alwaysAsk: [] } as const
const ASKED = { permissions: 'ask', allowEverything: false, alwaysAsk: [] } as const
const OPEN = { allowEverything: true, alwaysAsk: ['deploy'] }

/** A field as the adapter makes one, its parts in the adapter's order, as its call keeps them. */
const field = (id: string, { header, wordsField, type, options, multiple }: Partial<QuestionField> = {}): QuestionField => ({
  id,
  question: `Which ${id}?`,
  ...(header === undefined ? {} : { header }),
  required: true,
  ...(wordsField === undefined ? {} : { wordsField }),
  type: type ?? 'choice',
  options: options ?? [
    { value: 'a', label: 'The first' },
    { value: 'b', label: 'The second' },
  ],
  multiple: multiple ?? false,
})
const words = (id: string, more: Partial<QuestionField> = {}) => field(id, { type: 'text', options: [], ...more })
const asks = (name: string, fields: ReadonlyArray<QuestionField>, more: Partial<Question> = {}, session?: string): Step => ({
  do: 'question',
  name,
  question: { sessionId: 'provider-session', toolCallId: 'call-q', message: 'Please answer.', fields, ...more },
  ...(session === undefined ? {} : { session }),
})

const CASES: Readonly<Record<string, Case>> = {
  'let through and refused by the rules': {
    rules: {
      ...ASKED,
      never: ['deploy'],
      commands: [
        { pattern: 'bun run check', match: 'exact', decision: 'allow' },
        { pattern: 'rm -rf*', decision: 'never' },
      ],
    },
    steps: [
      ask('checks', 'bun run check'),
      told('checks'),
      ask('removes', 'rm -rf build'),
      told('removes'),
      ask('deploys', 'vercel deploy --prod'),
      told('deploys'),
      ask('merges', 'gh pr merge 4'),
      told('merges'),
      ask('reads', runs('Read notes.md', { kind: 'read', rawInput: { path: `${WORKTREE}/notes.md` }, paths: [`${WORKTREE}/notes.md`] })),
      told('reads'),
    ],
  },
  'allowed by the person': {
    rules: ASKED,
    steps: [ask('one', 'npm test'), allow('one', { sender: 'window' }), told('one'), allow('one')],
  },
  'refused by the person, with a reason and without': {
    rules: ASKED,
    steps: [
      ask('one', 'npm test'),
      refuse('one', { reason: 'Use bun.', sender: 'paired_device' }),
      told('one'),
      ask('two', 'npm run build'),
      refuse('two', { sender: 'command_line' }),
      told('two'),
      ask('three', 'npm run start'),
      refuse('three', { reason: '', sender: 'socket' }),
      told('three'),
    ],
  },
  'answered twice by one command': {
    rules: ASKED,
    steps: [ask('one', 'npm test'), allow('one', { command: 1 }), told('one'), allow('one', { command: 1 })],
  },
  'allowed always, by each scope offered': {
    rules: ASKED,
    steps: [
      ask('exact', 'npm test -- --watch=false'),
      allow('exact', { always: 'exact' }),
      told('exact'),
      ask('again', 'npm test -- --watch=false'),
      told('again'),
      ask('prefix', 'npm run build'),
      ask('beside', 'npm run build --if-present'),
      allow('prefix', { always: 'prefix' }),
      told('prefix'),
      told('beside'),
      ask('kind', runs('Fetch https://example.com', { kind: 'fetch', rawInput: { url: 'https://example.com' } })),
      allow('kind', { always: 'kind' }),
    ],
  },
  'refused always': {
    rules: ASKED,
    steps: [
      ask('one', 'npm publish'),
      ask('beside', 'npm publish --tag next'),
      refuse('one', { always: 'exact', reason: 'Never here.' }),
      told('one'),
      refuse('beside', { always: 'prefix' }),
      told('beside'),
      ask('again', 'npm publish'),
      told('again'),
    ],
  },
  'an always that wasn’t offered': {
    rules: ASKED,
    steps: [
      ask('one', runs('Think', { kind: 'other', rawInput: {} })),
      allow('one', { always: 'prefix' }),
      allow('one', { always: 'exact' }),
      allow('one'),
      told('one'),
    ],
  },
  'what can’t be undone, held for the person': {
    rules: OPEN,
    steps: [
      ask('push', 'git push --force origin main'),
      refuse('push'),
      told('push'),
      ask('deploy', 'vercel deploy --prod'),
      allow('deploy', { always: 'kind' }),
      allow('deploy'),
      told('deploy'),
    ],
  },
  'set aside, then allowed, so it goes through once': {
    rules: ASKED,
    steps: [
      ask('one', 'npm test'),
      { do: 'reached', of: 'one', device: 'Phone' },
      { do: 'reached', of: 'one', device: 'Tablet' },
      { do: 'set aside', of: 'one' },
      told('one'),
      { do: 'set aside', of: 'one' },
      allow('one'),
      ask('again', 'npm test'),
      told('again'),
      ask('thrice', 'npm test'),
      refuse('thrice'),
      told('thrice'),
    ],
  },
  'set aside in the moment its agent goes, so it is left to the person': {
    rules: ASKED,
    steps: [
      ask('one', 'npm test'),
      { do: 'written aside' },
      { do: 'let go', name: 'one' },
      allow('one'),
      ask('again', 'npm test'),
      told('again'),
    ],
  },
  'set aside in the moment its session ends': {
    rules: ASKED,
    steps: [
      ask('one', 'npm test'),
      { do: 'written aside' },
      { do: 'withdraw all' },
      refuse('one'),
      ask('again', 'npm test'),
      refuse('again'),
      told('again'),
    ],
  },
  'allowed after it was set aside, then its conversation undone': {
    rules: ASKED,
    steps: [
      ask('one', 'npm test'),
      { do: 'set aside', of: 'one' },
      told('one'),
      allow('one'),
      ask('two', 'npm run build'),
      { do: 'set aside', of: 'two' },
      told('two'),
      { do: 'forget allowed' },
      allow('two'),
      ask('again', 'npm test'),
      refuse('again'),
      told('again'),
    ],
  },
  'allowed after it was set aside, then another task’s conversation undone': {
    rules: ASKED,
    steps: [
      ask('one', 'npm test'),
      { do: 'set aside', of: 'one' },
      told('one'),
      allow('one'),
      { do: 'forget allowed', task: idOf('task', 9) },
      ask('again', 'npm test'),
      told('again'),
    ],
  },
  'set aside, then refused': {
    rules: ASKED,
    steps: [
      ask('one', 'npm test'),
      { do: 'set aside', of: 'one' },
      told('one'),
      refuse('one', { reason: 'Not now.' }),
      ask('again', 'npm test'),
      refuse('again'),
      told('again'),
    ],
  },
  'set aside and allowed always': {
    rules: ASKED,
    steps: [
      ask('one', 'npm test'),
      { do: 'set aside', of: 'one' },
      told('one'),
      allow('one', { always: 'exact' }),
      ask('again', 'npm test'),
      told('again'),
    ],
  },
  'no such request': {
    steps: [
      allow('none'),
      { do: 'set aside', of: 'none' },
      { do: 'reached', of: 'none', device: 'Phone' },
      { do: 'say', of: 'none', answers: {} },
      { do: 'tell', of: 'none' },
      { do: 'allow everything', on: true, task: idOf('task', 9) },
    ],
  },
  'the rules changed while it waits': {
    rules: ASKED,
    steps: [
      ask('one', 'npm test'),
      ask('two', 'vercel deploy --prod'),
      ask('three', 'npm run build'),
      { do: 'reconsider' },
      {
        do: 'set',
        change: {
          commands: [{ pattern: 'npm test', match: 'exact', decision: 'allow' }],
          never: ['deploy'],
        },
      },
      { do: 'reconsider' },
      told('one'),
      told('two'),
      { do: 'set', change: { allowEverything: true } },
      { do: 'reconsider' },
      told('three'),
    ],
  },
  'everything allowed on its task, and taken back': {
    rules: { ...ASKED, never: ['deploy'] },
    steps: [
      ask('one', 'npm test'),
      { do: 'allow everything', on: true },
      told('one'),
      ask('two', 'npm run build'),
      told('two'),
      ask('deploy', 'vercel deploy --prod'),
      told('deploy'),
      { do: 'allow everything', on: false },
      ask('three', 'npm test'),
      { do: 'let go', name: 'three' },
    ],
  },
  'its turn stopped, and its session gone': {
    rules: ASKED,
    steps: [
      ask('one', 'npm test'),
      ask('two', 'npm run build'),
      { do: 'let go', name: 'one' },
      allow('one'),
      { do: 'set aside', of: 'one' },
      { do: 'withdraw all' },
      allow('two'),
    ],
  },
  'judged by the coordinator': {
    rules: COORDINATED,
    judgments: [
      { judgment: judgment('allow', 'The task needs its tests run.\nOnce.') },
      { judgment: judgment('deny', 'It isn’t the task’s.') },
      { judgment: judgment('ask', 'It isn’t clear.') },
      {
        judgment: {
          ...judgment('ask', 'The coordinator is unavailable. Please decide this request.'),
          usage: null,
          cost: null,
          model: null,
        },
      },
    ],
    steps: [
      ask('allowed', runs(`npm test ${'‹word ×40›'}`)),
      told('allowed'),
      ask('refused', 'npm run other'),
      told('refused'),
      ask('asked', 'npm run build'),
      allow('asked', { always: 'exact' }),
      told('asked'),
      ask('left', 'npm run start'),
      refuse('left'),
      told('left'),
      ask('again', 'npm run build'),
      told('again'),
    ],
  },
  'the rules changed while it was judged': {
    rules: COORDINATED,
    judgments: [
      { judgment: judgment('allow', 'Fine.'), meanwhile: { alwaysAsk: ['deploy'] } },
      { judgment: judgment('allow', 'Fine.'), meanwhile: { never: ['deploy'], alwaysAsk: [] } },
      { judgment: judgment('deny', 'No.'), meanwhile: { allowEverything: true } },
      { judgment: judgment('deny', 'Not reached.') },
    ],
    steps: [
      ask('still', 'npm test'),
      allow('still'),
      told('still'),
      ask('moved', 'npm run build'),
      refuse('moved'),
      told('moved'),
      ask('open', 'npm run start'),
      told('open'),
    ],
  },
  'inside a sandbox': {
    rules: ASKED,
    steps: [
      ask('held', 'for f in *; do cat $f; done', { sandbox: { outside: ['gh'], unsandboxed: true } }),
      told('held'),
      ask('crosses', runs('npm install', { rawInput: { command: 'npm install', dangerouslyDisableSandbox: true } }), {
        sandbox: { outside: ['gh'], unsandboxed: true },
      }),
      allow('crosses'),
      told('crosses'),
      { do: 'set', change: { commands: [{ pattern: 'curl*', decision: 'never' }] } },
      ask('never', 'curl https://example.com', { sandbox: { outside: [], unsandboxed: false } }),
      told('never'),
      ask('reader', 'ls | wc -l', { rules: { role: 'reader' }, sandbox: { outside: [], unsandboxed: false }, task: null }),
      told('reader'),
    ],
  },
  'a role that only reads': {
    steps: [
      ask('reads', 'git log --oneline', { rules: { role: 'reader' } }),
      told('reads'),
      ask('writes', 'npm install', { rules: { role: 'reader', cwd: WORKTREE } }),
      told('writes'),
      ask('fetches', 'gh pr view 4', { rules: { role: 'reader', offline: true } }),
      told('fetches'),
      ask('looks', runs('Fetch https://example.com', { kind: 'fetch', rawInput: { url: 'https://example.com' } }), {
        rules: { role: 'reader', web: true, trusted: true, contained: true, reads: { allowed: ['/althar/none'], denied: [] } },
        task: null,
      }),
      told('looks'),
    ],
  },
  'where its shell is now': {
    rules: { ...ASKED, allowEverything: true },
    steps: [
      ask('elsewhere', 'rm -rf build', { shell: '/althar/other' }),
      { do: 'let go', name: 'elsewhere' },
      ask('home', 'rm -rf build', { shell: WORKTREE }),
      told('home'),
      ask('edit', runs('Edit a.ts', { kind: 'edit', rawInput: {}, paths: [`${WORKTREE}/a.ts`] }), { shell: '/althar/other' }),
      told('edit'),
    ],
  },
  'an automation’s run': {
    seed: automated({ allowEverything: true }),
    rules: ASKED,
    steps: [ask('one', 'npm test'), told('one'), ask('push', 'git push origin main'), told('push')],
  },
  'an automation’s run that allows nothing by itself': {
    seed: automated({ allowEverything: false }),
    rules: { allowEverything: true },
    steps: [ask('one', 'npm test'), { do: 'allow everything', on: true }, told('one'), ask('push', 'git push origin main'), told('push')],
  },
  'from a session Althar has no record of': {
    rules: ASKED,
    steps: [ask('one', 'npm test', { session: NO_SESSION }), told('one')],
  },
  'a session not at work': {
    seed: [`UPDATE provider_sessions SET state = 'ready' WHERE id = '${SESSION}'`],
    rules: ASKED,
    steps: [ask('one', 'npm test'), told('one'), asks('two', [field('Database')]), { do: 'let go', name: 'two' }],
  },
  'two asked at once': {
    rules: ASKED,
    steps: [ask('one', 'npm test'), ask('two', 'npm run build'), allow('one'), told('one'), allow('two'), told('two')],
  },
  'a call with a long input, and one to a server': {
    rules: ASKED,
    steps: [
      ask(
        'long',
        runs('Write', { kind: 'other', rawInput: { command: 'npm test', content: '‹many words ×900›', file_path: `${WORKTREE}/a.ts` } }),
      ),
      allow('long'),
      told('long'),
      ask(
        'server',
        runs('linear: create_issue', { kind: 'other', rawInput: { title: 'x' }, mcp: { server: 'linear', tool: 'create_issue' } }),
      ),
      allow('server'),
      told('server'),
    ],
  },
  'a question, picked and in words': {
    steps: [
      asks('one', [field('Database', { header: 'Database', wordsField: 'Database_other' }), words('name')], {
        said: 'I looked at the schema.\n\nTwo stores would do. The first is what the project has.\n\nWhich one?',
      }),
      { do: 'say', of: 'one', answers: {} },
      { do: 'say', of: 'one', answers: { Database: { values: ['c'] }, name: { values: [], words: 'shop' } } },
      { do: 'say', of: 'one', answers: { Database: { values: ['a', 'b'] }, name: { values: [], words: '  ' } } },
      { do: 'say', of: 'one', answers: { Database: { values: ['b', 'a'] }, name: { values: [], words: ' shop ' } }, sender: 'window' },
      told('one'),
      { do: 'say', of: 'one', answers: { Database: { values: ['a'] }, name: { values: [], words: 'x' } } },
    ],
  },
  'a question by words alone, a number, yes or no, several': {
    steps: [
      asks('one', [
        field('Database', { wordsField: 'Database_other' }),
        words('count', { type: 'number' }),
        field('several', { multiple: true }),
      ]),
      {
        do: 'say',
        of: 'one',
        answers: { Database: { values: [], words: 'Neither' }, count: { values: [], words: 'four' }, several: { values: ['a'] } },
      },
      {
        do: 'say',
        of: 'one',
        answers: { Database: { values: [], words: 'Neither' }, count: { values: [], words: ' 4 ' }, several: { values: ['b', 'x', 'a'] } },
      },
      told('one'),
      asks('none', []),
      told('none'),
    ],
  },
  'a question kept until there is a place': {
    steps: [
      asks('one', [field('Database')]),
      { do: 'say', of: 'one', answers: { Database: { values: ['a'] } }, keep: true, sender: 'paired_device' },
      { do: 'tell', of: 'one' },
      told('one'),
      { do: 'tell', of: 'one' },
    ],
  },
  'a question whose session has gone': {
    steps: [
      asks('one', [field('Database', { header: 'Database' }), words('name')]),
      asks('two', [field('Database')]),
      ask('beside', 'npm test'),
      { do: 'release' },
      { do: 'say', of: 'one', answers: { Database: { values: ['a'] }, name: { values: [], words: 'shop' } } },
      { do: 'say', of: 'two', answers: { Database: { values: ['b'] } }, keep: true },
      { do: 'tell', of: 'two' },
      allow('beside'),
      told('beside'),
      { do: 'release' },
    ],
  },
  'a question taken back': {
    steps: [
      asks('one', [field('Database')]),
      { do: 'let go', name: 'one' },
      { do: 'say', of: 'one', answers: { Database: { values: ['a'] } } },
      asks('late', [field('Database')]),
      { do: 'say', of: 'late', answers: { Database: { values: ['a'] } }, keep: true },
      { do: 'let go', name: 'late' },
      { do: 'tell', of: 'late' },
    ],
  },
  'a question from a session Althar has no record of': {
    steps: [asks('one', [field('Database')], {}, NO_SESSION), told('one')],
  },
}

const READS = {
  requests: `SELECT id, provider_session_id, tool_call_id, tool_kind, title, raw_input, options, action_digest, state, revision
    FROM permission_requests ORDER BY rowid`,
  attention: `SELECT id, project_id, task_id, permission_request_id, thread_id, provider_session_id, kind, addressee_actor_id, payload,
    action_digest, state, answered_at, revision FROM attention_requests ORDER BY rowid`,
  decisions: 'SELECT * FROM decisions ORDER BY rowid',
  events:
    'SELECT project_id, aggregate_type, aggregate_id, aggregate_revision, type, payload, actor_id FROM record_events ORDER BY sequence',
  sessions: 'SELECT id, state, revision FROM provider_sessions ORDER BY id',
  items: 'SELECT id, thread_id, kind, content, subject_id, revision FROM thread_items ORDER BY rowid',
  tasks: 'SELECT id, allow_everything, revision FROM tasks ORDER BY id',
  policies: 'SELECT id, revision, rules, created_by_actor_id FROM policies ORDER BY rowid',
  owed: 'SELECT kind, payload, state FROM work_items ORDER BY rowid',
  feed: 'SELECT aggregate_type, aggregate_id, aggregate_revision FROM change_log ORDER BY cursor',
}

/** The rules' JSON as what it says: the order of a revision's fields says nothing. */
const rulesRead = (rows: Record<string, unknown>) => ({
  ...rows,
  policies: (rows['policies'] as ReadonlyArray<ReadonlyArray<unknown>>).map(([id, revision, rules, by]) => [
    id,
    revision,
    JSON.parse(rules as string),
    by,
  ]),
})

/** A refusal by its name; what it is about is what the step named. */
const refused = (error: unknown) => ({ refused: (error as { readonly _tag: string })._tag })

describe.skipIf(process.platform === 'win32')('what an agent asks', () => {
  const { vector, kept } = vectors(FILE)
  afterAll(kept)

  for (const [name, one] of Object.entries(CASES))
    it.effect(name, () =>
      Effect.gen(function* () {
        const input = {
          ...one,
          seed: [
            ...BASE,
            row('runtime_instances', { id: INSTANCE, device_id: DEVICE, pid: 1, app_version: 'test', started_at: at() }),
            // Its session is at work, as one that asks is.
            `UPDATE provider_sessions SET state = 'active' WHERE id = '${SESSION}'`,
            row('actors', { id: COORDINATES, kind: 'agent', agent_id: 'claude-code', display_name: 'Coordinator', created_at: at(-60) }),
            ...(one.seed ?? []),
          ],
          reads: READS,
        }
        const judgments = [...(one.judgments ?? [])]
        const judge = Layer.effect(
          PermissionJudge,
          Effect.gen(function* () {
            const policies = yield* Policies
            return PermissionJudge.of({
              judge: () =>
                Effect.gen(function* () {
                  const next = judgments.shift()
                  if (next === undefined) return yield* Effect.die('No judgment is left')
                  if (next.meanwhile !== undefined) yield* Effect.orDie(policies.set(PROJECT, next.meanwhile, PERSON as ActorId))
                  return next.judgment
                }),
            })
          }),
        )
        const layer = Layer.mergeAll(Permissions.layer, Questions.layer).pipe(
          Layer.provideMerge(judge),
          Layer.provideMerge(Policies.layer),
          Layer.provideMerge(FollowUps.layer),
          Layer.provideMerge(Live.layer),
          Layer.provideMerge(Commands.layer),
          Layer.provideMerge(
            Layer.succeed(Instance, {
              workspaceId: idOf('ws', 1) as WorkspaceId,
              id: INSTANCE as RuntimeInstanceId,
              deviceId: DEVICE as DeviceId,
              personId: PERSON as ActorId,
              systemId: SYSTEM as ActorId,
              coordinatorId: COORDINATES as ActorId,
              afterCrash: false,
            }),
          ),
        )
        const output = yield* overStore(placed(input), () => play(placed(one)).pipe(Effect.provide(layer)))
        vector(name, input, output)
      }),
    )
})

const WRITTEN_ASIDE = "UPDATE attention_requests SET payload = json_set(payload, '$.setAside', json('true'))"

/** What an answer came to, but for the telling it owes, which its work item says: nobody tells it here, so it stays owed. */
const toTell = (followUps: FollowUps['Service']) => (answered: Answered) =>
  Effect.gen(function* () {
    if (answered.told) return answered
    const { owed, ...told } = answered
    if (owed !== undefined) yield* followUps.drop(owed)
    return told
  })

/** Plays a case's steps, and says what each came to, what the clients heard, and what the store then holds. */
const play = ({ rules, steps }: Case) =>
  Effect.gen(function* () {
    const permissions = yield* Permissions
    const questions = yield* Questions
    const policies = yield* Policies
    const told = toTell(yield* FollowUps)
    const sql = yield* SqlClient.SqlClient
    const listening = yield* (yield* Live).listen
    const by = PERSON as ActorId
    if (rules !== undefined) yield* policies.set(PROJECT, rules, by)
    const asked = new Map<string, Fiber.Fiber<unknown>>()
    const calls = new Map<string, string>()
    const heard: Array<LiveEvent> = []
    let commands = 100
    const command = (type: string, payload: unknown, n = ++commands) =>
      new CommandEnvelope({
        commandId: idOf('cmd', n) as CommandId,
        commandType: type,
        schemaVersion: 1,
        actorId: by,
        deviceId: DEVICE as DeviceId,
        issuedAt: at() as never,
        payload,
      })
    /** Asks, and carries on once it is answered or the person is asked. */
    const start = <A>(name: string, deciding: Effect.Effect<A>) =>
      Effect.gen(function* () {
        // What was said before it is no word of it: a call that reached a device is said to need the person again.
        heard.push(...(yield* Queue.clear(listening)))
        const fiber = yield* Effect.forkChild(deciding, { startImmediately: true })
        asked.set(name, fiber)
        const needed = Effect.gen(function* () {
          while (true) {
            const event = yield* Queue.take(listening)
            heard.push(event)
            if (event._tag !== 'AttentionNeeded') continue
            calls.set(name, event.attentionId)
            // It is said just before the ask is waited on, so the ask is given time to get there.
            for (let turns = 0; turns < 20; turns++) yield* Effect.yieldNow
            return 'waits'
          }
        })
        return yield* Effect.raceFirst(needed, Fiber.await(fiber).pipe(Effect.as('answered')))
      })
    const call = (of: string) => calls.get(of) ?? idOf('attn', 9)
    const doing = (step: Step): Effect.Effect<unknown, unknown> => {
      switch (step.do) {
        case 'ask': {
          const { shell } = step
          const context: RequestContext = {
            projectId: PROJECT as ProjectId,
            threadId: step.task === null ? COORDINATOR : THREAD,
            taskId: step.task === undefined ? TASK : step.task,
            sessionId: step.session ?? SESSION,
            meanings: codexLikeMeanings,
            rules: step.rules ?? LEAD,
            ...(step.sandbox === undefined ? {} : { sandbox: step.sandbox }),
            ...(shell === undefined ? {} : { shell: () => shell }),
          }
          return start(step.name, permissions.decide(context, step.request))
        }
        case 'question':
          return start(
            step.name,
            questions.ask(
              { projectId: PROJECT as ProjectId, threadId: THREAD, taskId: TASK, sessionId: step.session ?? SESSION },
              step.question,
            ),
          )
        case 'told':
          return Fiber.join(asked.get(step.name)!)
        case 'let go':
          return Fiber.interrupt(asked.get(step.name)!)
        case 'answer':
          return permissions.answer({
            envelope: command('attention.answer', { attentionId: call(step.of), decision: step.decision }, step.command),
            ...(step.sender === undefined ? {} : { sender: { kind: step.sender } as DecisionSender }),
            attentionId: call(step.of),
            decision: step.decision,
            ...(step.reason === undefined ? {} : { reason: step.reason }),
            ...(step.always === undefined ? {} : { always: step.always }),
          })
        case 'set aside':
          return permissions.setAside(call(step.of))
        case 'written aside':
          return Effect.asVoid(sql.unsafe(WRITTEN_ASIDE))
        case 'forget allowed':
          return permissions.forgetAllowed({ taskId: step.task ?? TASK, threadId: THREAD })
        case 'reached':
          return permissions.reached(call(step.of), step.device, at(5))
        case 'set':
          return Effect.asVoid(policies.set(PROJECT, step.change, by))
        case 'reconsider':
          return permissions.reconsider(PROJECT)
        case 'allow everything':
          return permissions.allowEverything({
            envelope: command('task.set_allow_everything', { taskId: step.task ?? TASK, allowEverything: step.on }),
            taskId: step.task ?? TASK,
            on: step.on,
          })
        case 'withdraw all':
          return permissions.withdrawAll(SESSION)
        case 'say':
          return questions
            .answer({
              envelope: command('question.answer', { attentionId: call(step.of), answers: step.answers }),
              ...(step.sender === undefined ? {} : { sender: { kind: step.sender } as DecisionSender }),
              attentionId: call(step.of),
              answers: step.answers,
              ...(step.keep === undefined ? {} : { keep: step.keep }),
            })
            .pipe(Effect.flatMap(told))
        case 'tell':
          return Effect.flatMap(questions.tell(call(step.of)), told)
        case 'release':
          return questions.release(SESSION)
      }
    }
    const after: Array<unknown> = []
    for (const step of steps)
      after.push(yield* Effect.match(doing(step), { onSuccess: (done) => (done === undefined ? 'done' : done), onFailure: refused }))
    // What is owed no more is marked done by work of its own.
    yield* settle()
    heard.push(...(yield* Queue.clear(listening)))
    return { after, heard, ...rulesRead(yield* readRows(READS)) }
  }).pipe(Effect.scoped)
