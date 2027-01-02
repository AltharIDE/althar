import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

import { Ids, newId, type ProjectId } from '@althar/domain'
import { Database, Ledger } from '@althar/persistence-sqlite'
import { vectors } from '@althar/testing/vectors'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { backgroundLayer } from '../../../packages/runtime/src/kit/background/background'
import { redact } from '../../../packages/runtime/src/store/artifacts/diagnostics'
import { RuntimeConfig, WebCrypto } from '../../../packages/runtime/src/store/instance/config'
import { Instance } from '../../../packages/runtime/src/store/instance/instance'
import { type End, FollowUps, kindOf } from '../../../packages/runtime/src/store/records/followUps'
import { timestamp } from '../../../packages/runtime/src/store/records/records'
import { settle } from '../../../packages/runtime/tests/support/support'
import { folder } from './folders'

/*
 * What an end's work item keeps and how it reads again, for the Rust to do the same (`ALTHAR_WRITE_VECTORS=1` writes
 * them): what one runtime owes is given again by the other after a switch.
 */

const store = join(import.meta.dirname, '../crates/store/tests/vectors')
const source = join(import.meta.dirname, '../../../packages/runtime/src')

const launch = FollowUps.layer.pipe(
  Layer.provideMerge(Instance.layer),
  Layer.provideMerge(Ledger.layer),
  Layer.provideMerge(Database.layer({ filename: ':memory:' })),
  Layer.provideMerge(WebCrypto),
  Layer.provideMerge(Layer.succeed(RuntimeConfig, { worktreeRoot: folder('follow'), appVersion: 'test', deviceName: 'Host' })),
  Layer.provideMerge(backgroundLayer),
)

const project = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const id: ProjectId = yield* newId(Ids.project)
  const by = (yield* Instance).personId
  yield* sql`INSERT INTO projects ${sql.insert({ id, name: 'A', slug: 'a', createdByActorId: by, createdAt: yield* timestamp })}`
  return id
})

/** One of each end, and each with what it may leave out, its fields in the order its maker writes them. */
const ENDS: Readonly<Record<string, End>> = {
  'a turn’s end': { _tag: 'TurnEnded', threadId: 'thr_1', turnId: 'turn_1', state: 'completed' },
  'a turn’s end, with all it says': {
    _tag: 'TurnEnded',
    threadId: 'thr_1',
    turnId: 'turn_1',
    state: 'interrupted',
    compacting: true,
    errorClass: 'rate_limit',
    failure: 'Too many requests: “wait”, it said.\n',
    stopReason: 'max_tokens',
    stoppedBy: 'agent',
    refused: 'It won’t.',
  },
  'a session’s end': { _tag: 'SessionEnded', threadId: 'thr_1', sessionId: 'sess_1', state: 'superseded' },
  'a session’s end, let go at rest': { _tag: 'SessionEnded', threadId: 'thr_1', sessionId: 'sess_1', state: 'completed', reason: 'idle' },
  'a session’s end, stopped by Althar as it stalled': {
    _tag: 'SessionEnded',
    threadId: 'thr_1',
    sessionId: 'sess_1',
    state: 'completed',
    reason: 'stopped',
    stoppedBy: 'stall',
  },
  'a call taken back': { _tag: 'AttentionClosed', threadId: 'thr_1', attentionId: 'attn_1', outcome: 'withdrawn' },
  'a call set aside, allowed': {
    _tag: 'AttentionClosed',
    threadId: 'thr_1',
    attentionId: 'attn_1',
    outcome: 'answered',
    setAside: { title: 'Push to main', decision: 'allow' },
  },
  'a call set aside, declined': {
    _tag: 'AttentionClosed',
    threadId: 'thr_1',
    attentionId: 'attn_1',
    outcome: 'answered',
    setAside: { title: 'Push to main', decision: 'reject' },
  },
  'the person’s words': { _tag: 'PersonSaid', threadId: 'thr_1', inputId: 'input_1' },
  'a turn’s start': { _tag: 'TurnStarted', threadId: 'thr_1', turnId: 'turn_1', byPerson: false, personsWord: true },
  'a pull request closed': { _tag: 'ChangeClosed', threadId: 'thr_1', taskId: 'task_1', linkId: 'link_1' },
  'an aside made a task': { _tag: 'AsideMade', threadId: 'thr_1', commandId: 'cmd_1', attentionId: null },
  'an aside made a task, its call answered': { _tag: 'AsideMade', threadId: 'thr_1', commandId: 'cmd_1', attentionId: 'attn_1' },
  'what became of a lead’s draft': {
    _tag: 'DraftTold',
    threadId: 'thr_1',
    about: 'issueChanges',
    draftId: 'ich_1',
    commandId: 'cmd_1',
    words: 'The person discarded “it”.',
  },
}

/** What a work item might keep that isn't quite what one of this release does, by its kind. */
const KEPT: ReadonlyArray<readonly [name: string, kind: string, payload: unknown]> = [
  ...Object.entries(ENDS).map(([name, { _tag, ...kept }]) => [name, kindOf(_tag), kept] as const),
  ['a key it doesn’t know', 'person_said', { threadId: 'a', more: 1, inputId: 'b' }],
  ['a key missing', 'person_said', { threadId: 'a' }],
  ['a key of another type', 'person_said', { threadId: 'a', inputId: 1 }],
  ['no object', 'person_said', ['a', 'b']],
  ['compacting that isn’t', 'turn_ended', { threadId: 'a', turnId: 'b', state: 'c', compacting: false }],
  ['a null where a key is left out', 'turn_ended', { threadId: 'a', turnId: 'b', state: 'c', failure: null }],
  ['a call set aside with a null', 'call_closed', { threadId: 'a', attentionId: 'b', outcome: 'answered', setAside: null }],
  ['a call closed another way', 'call_closed', { threadId: 'a', attentionId: 'b', outcome: 'expired' }],
  ['a turn stopped by nobody known', 'turn_ended', { threadId: 'a', turnId: 'b', state: 'interrupted', stoppedBy: 'the moon' }],
  ['a session stopped for no reason known', 'session_ended', { threadId: 'a', sessionId: 'b', state: 'completed', reason: 'boredom' }],
  [
    'a session stopped by nobody known',
    'session_ended',
    { threadId: 'a', sessionId: 'b', state: 'completed', reason: 'stopped', stoppedBy: 'agent' },
  ],
  ['a start that says neither', 'turn_started', { threadId: 'a', turnId: 'b' }],
  ['a start with a null', 'turn_started', { threadId: 'a', turnId: 'b', byPerson: null }],
  ['a draft of another kind', 'draft_told', { threadId: 'a', about: 'review', draftId: 'b', commandId: 'c', words: 'd' }],
  ['an aside with no word of its call', 'aside_made', { threadId: 'a', commandId: 'b' }],
]

describe('what follows a change', () => {
  it.effect('is kept as each end is', () =>
    Effect.gen(function* () {
      const { vector, kept } = vectors(join(store, 'followUps.json'))
      const sql = yield* SqlClient.SqlClient
      const followUps = yield* FollowUps
      const projectId = yield* project
      for (const [name, end] of Object.entries(ENDS)) {
        yield* followUps.drop(yield* sql.withTransaction(followUps.owe(projectId, end)))
        const [row] =
          yield* sql`SELECT kind, subject_type, subject_id, payload, state, attempts FROM work_items ORDER BY rowid DESC LIMIT 1`
        vector(name, end, row)
      }
      kept()
    }).pipe(Effect.scoped, Effect.provide(launch)),
  )

  it.effect('is read as an earlier launch kept it', () =>
    Effect.gen(function* () {
      const { vector, kept } = vectors(join(store, 'followUpsRead.json'))
      const sql = yield* SqlClient.SqlClient
      const followUps = yield* FollowUps
      const projectId = yield* project
      const heard: Array<End> = []
      const every = Object.values(ENDS).map((end) => end._tag)
      yield* followUps.after('Test.reads', every, (end) => Effect.sync(() => void heard.push(end)))
      const at = yield* timestamp
      const earlier = `rt_${'1'.repeat(32)}`
      yield* sql`INSERT INTO runtime_instances (id, device_id, pid, app_version, started_at) VALUES (${earlier}, ${(yield* Instance).deviceId}, 1, 'test', ${at})`
      for (const [place, [, kind, payload]] of KEPT.entries())
        yield* sql`INSERT INTO work_items ${sql.insert({
          id: `work_${String(place).padStart(32, '0')}`,
          projectId,
          kind,
          subjectType: 'thread',
          subjectId: String(place),
          payload: JSON.stringify(payload),
          state: 'claimed',
          claimedByInstanceId: earlier,
          leaseExpiresAt: at,
          attempts: 1,
          availableAt: at,
          createdAt: at,
          updatedAt: at,
        })}`
      yield* followUps.resume
      yield* settle()
      const states = yield* sql<{ state: string }>`SELECT state FROM work_items ORDER BY rowid`
      for (const [place, [name, kind, payload]] of KEPT.entries()) {
        const read = states[place]?.state === 'done' ? heard.shift() : undefined
        const { _tag, ...said } = read ?? { _tag: undefined }
        vector(name, { kind, payload: JSON.stringify(payload) }, read === undefined ? null : JSON.stringify(said))
      }
      assert.isEmpty(heard)
      kept()
    }).pipe(Effect.scoped, Effect.provide(launch)),
  )

  it('is followed by the reactions the source names', () => {
    const { vector, kept } = vectors(join(store, 'followedBy.json'))
    const by = new Map<string, Array<string>>()
    for (const file of readdirSync(source, { recursive: true, encoding: 'utf8' })) {
      if (!file.endsWith('.ts') || file.endsWith('followUps.ts')) continue
      const text = readFileSync(join(source, file), 'utf8')
      for (const [, name = '', tags = ''] of text.matchAll(/\.after\(\s*'([\w.]+)',\s*\[([^\]]*)\]/g))
        for (const [, tag = ''] of tags.matchAll(/'(\w+)'/g)) by.set(tag, [...(by.get(tag) ?? []), name])
    }
    for (const tag of new Set(Object.values(ENDS).map((end) => end._tag))) vector(kindOf(tag), tag, (by.get(tag) ?? []).toSorted())
    kept()
  })
})

/** Texts with something to take out, in words: none has the shape of a real one of any host's. */
const SAID: Readonly<Record<string, string>> = {
  nothing: 'fatal: not a git repository',
  'a header': 'Authorization: Bearer only-words-here, then more',
  'a bearer alone': 'sent bearer  only.words/here= and Basic words',
  'a name and its value': 'token=words password: "two words" and passwd : \'more\'; api_key=a,b apikey = x',
  'names that only look like it': 'path=/a/b tokens:1 secretary=yes author=me authorization2=x my-authorization=y',
  'a name in quotes, as JSON has it': '{"access_token":"words","name":"kept","client_secret" : "w"}',
  'a url with a user': 'cloning https://someone:words@host.test/a/b.git and http://a:b@c',
  'a url with a key': 'GET https://host.test/v1?key=words&page=2&access_token=more#top',
  'a url with neither': 'https://host.test:443/a?page=2',
  'a value cut by a comma': 'secret=one,two;three four',
  'an empty quoted value': 'token="" next',
  'an unclosed quote': 'token="never closed',
  'a value on the next line': 'password:\n  words',
  'other spaces': 'token\u00a0=\ufeffwords token\u0085=words',
  'letters beyond ASCII': 'étoken=words токен=words ſecret=words',
  'pairs one after another': 'a=b=c token==words x:token:words',
  'a long run of letters': `${'a'.repeat(300)}:1 ${'b.'.repeat(100)}token=1`,
  'a provider’s token': 'used sk-only-words-here-and-more and ghp_only_words_in_here, xsk-only-words-here',
}

describe('what looks like a credential', () => {
  it('is taken out', () => {
    const { vector, kept } = vectors(join(store, 'redact.json'))
    for (const [name, text] of Object.entries(SAID)) vector(name, text, redact(text))
    kept()
  })
})
