import type { ProjectId } from '@althar/domain'
import type { PermissionRequest } from '@althar/provider-adapters'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { judgeEvidence, type JudgeInput, judgePrompt, judgmentIn } from '../../../src/policy/permissions/judge'
import { tallyOf } from '../../../src/policy/permissions/tally'
import { at, BASE, idOf, itemRow, overStore, PERSON, PROJECT, row, SESSION, TASK, THREAD, TURN } from '../../support/storeVectors'

/*
 * What the coordinator is told to judge a request, and what its answer decides; and how each kind of ask and refusal went:
 * for the Rust that does each to do the same (apps/runtime/crates/place/src/policy/permissions/judge.rs, policy/tally.rs).
 */

const FILE = new URL('../../../../../apps/runtime/crates/place/tests/vectors/judge.json', import.meta.url)
/** A worktree that isn't there. */
const WORKTREE = '/althar/none/checkout'

const runs = (command: string, more: Partial<PermissionRequest> = {}): PermissionRequest => ({
  sessionId: 'provider-session',
  toolCallId: 'call-1',
  title: command,
  kind: 'execute',
  rawInput: { command },
  paths: [],
  options: [{ optionId: 'allow_once', name: 'Allow', kind: 'allow_once' }],
  ...more,
})

describe.skipIf(process.platform === 'win32')('the coordinator judging', () => {
  const { vector, kept } = vectors(FILE)
  afterAll(kept)

  const input = (more: Partial<JudgeInput> = {}): JudgeInput => ({
    projectId: PROJECT as ProjectId,
    threadId: THREAD,
    taskId: TASK,
    request: runs('npm test'),
    rules: { mode: 'coordinator', ask: [], never: [], allow: [], commands: [] },
    folder: { worktree: WORKTREE, defaultBranch: 'main' },
    ...more,
  })
  const PROMPTS: Readonly<Record<string, { readonly seed?: ReadonlyArray<string>; readonly judged: JudgeInput }>> = {
    'a bare task': { judged: input() },
    'a task that says more': {
      seed: [
        `UPDATE tasks SET description = '‹Say é 😀 ×900›', request = 'Fix it' WHERE id = '${TASK}'`,
        itemRow(1, 'user_message', { text: 'Too old to be shown' }, { user_input_id: idOf('uin', 1) }),
        ...Array.from({ length: 7 }, (_, n) => itemRow(n + 2, n % 2 === 0 ? 'agent_message' : 'step_result', { text: `Said ${n}` })),
        itemRow(20, 'tool_call', { title: 'Never shown' }, { tool_call_id: 'call-1' }),
        itemRow(21, 'user_message', { text: '‹long ×900›' }, { user_input_id: idOf('uin', 21) }),
      ],
      judged: input({
        rules: {
          mode: 'coordinator',
          ask: ['deploy'],
          never: ['force-push'],
          commands: [
            { pattern: 'rm*', decision: 'ask' },
            { pattern: 'bun run check', match: 'exact', decision: 'allow' },
          ],
          allow: ['outside'],
        },
        folder: {
          worktree: WORKTREE,
          worktrees: [WORKTREE, '/althar/none/api'],
          taskBranch: 'althar/fix',
          currentBranch: 'althar/fix',
          defaultBranch: 'main',
          defaultBranches: ['main', 'trunk'],
        },
      }),
    },
    'no such task': { judged: input({ taskId: idOf('task', 9) }) },
    'of no task': { judged: input({ taskId: null }) },
    'a request too large to assess': { judged: input({ request: runs('npm test', { rawInput: { command: '‹x×24001›' } }) }) },
  }
  for (const [name, { seed = [], judged }] of Object.entries(PROMPTS))
    it.effect(`is told ${name}`, () =>
      Effect.gen(function* () {
        const of = { seed: [...BASE, ...seed], judged }
        const placed = { ...judged, request: longWords(judged.request) }
        const output = yield* overStore(longWords(of), () =>
          Effect.map(judgeEvidence(placed), (evidence) =>
            evidence === undefined ? { none: true } : { prompt: judgePrompt(placed, evidence) ?? null },
          ),
        )
        vector(`prompt: ${name}`, of, output)
      }),
    )

  const ANSWERS: Readonly<Record<string, string>> = {
    allowed: '{"decision":"allow","reason":" It is the task’s. "}',
    'refused in a fence': 'Here:\n```json\n{"decision":"deny","reason":"No."}\n```',
    'with braces in its words': '{"decision":"ask","reason":"What {is} that?","more":1}',
    'no reason': '{"decision":"allow","reason":"  "}',
    'too long a reason': '{"decision":"allow","reason":"‹word ×201›"}',
    'as long a reason as there may be': '{"decision":"allow","reason":"‹x×1000›"}',
    'two answers': '{"decision":"allow","reason":"a"} {"decision":"deny","reason":"b"}',
    'another decision': '{"decision":"yes","reason":"a"}',
    'a list': '["allow","a"]',
    'a list with an answer in it': '[{"decision":"allow","reason":"a"}]',
    'no reason said': '{"decision":"allow"}',
    nothing: '',
    'the end before the start': '} {',
    'said twice': '{"decision":"deny","decision":"allow","reason":"a"}',
  }
  for (const [name, text] of Object.entries(ANSWERS))
    it.effect(`answers ${name}`, () =>
      Effect.gen(function* () {
        const invalid = { decision: 'ask', reason: 'The coordinator returned an invalid answer. Please decide this request.' }
        const output = yield* judgmentIn(longWords(text)).pipe(Effect.orElseSucceed(() => invalid))
        vector(`answer: ${name}`, text, output)
      }),
    )
})

/** `‹words×n›` for the words n times, as `placed` says them. */
const longWords = <A>(value: A): A =>
  JSON.parse(JSON.stringify(value).replace(/‹([^×›]*)×(\d+)›/g, (_, one: string, times: string) => one.repeat(Number(times)))) as A

describe('how each kind of ask went', () => {
  const { vector, kept } = vectors(new URL('./tally.json', FILE))
  afterAll(kept)

  const request = (n: number, call = `call-${n}`) =>
    row('permission_requests', {
      id: idOf('perm', n),
      project_id: PROJECT,
      provider_session_id: SESSION,
      tool_call_id: call,
      tool_kind: 'execute',
      title: 'x',
      action_digest: 'x',
      state: 'decided',
      received_at: at(),
    })
  const card = (n: number, counted: unknown, when = at()) =>
    row('attention_requests', {
      id: idOf('attn', n),
      project_id: PROJECT,
      permission_request_id: idOf('perm', n),
      kind: 'permission',
      addressee_actor_id: PERSON,
      payload: JSON.stringify(counted === undefined ? {} : { counted }),
      state: 'answered',
      created_at: when,
    })
  const decision = (n: number, outcome: string, kind: string | null, when = at()) =>
    row('decisions', {
      id: idOf('dec', n),
      project_id: PROJECT,
      permission_request_id: idOf('perm', n),
      outcome,
      scope: 'once',
      kind,
      decided_by_actor_id: PERSON,
      sender_kind: 'internal',
      decided_at: when,
    })
  const called = (n: number, call: string, status: string) =>
    itemRow(
      n,
      'tool_call',
      { toolCallId: call, title: 'x', status },
      { tool_call_id: call, delivery_id: TURN, provider_session_id: SESSION },
    )
  const TALLIES: Readonly<Record<string, ReadonlyArray<string>>> = {
    nothing: [],
    'asked, allowed and refused': [
      ...[1, 2, 3].flatMap((n) => [request(n), card(n, 'deploy'), decision(n, n === 1 ? 'reject' : 'allow', 'deploy')]),
      request(4),
      card(4, 'outside'),
      request(5),
      decision(5, 'reject', 'force-push'),
      request(6),
      decision(6, 'allow', 'force-push'),
      request(7),
      decision(7, 'reject', null),
      request(8),
      card(8, undefined),
      request(9),
      card(9, 'a kind to come'),
    ],
    'too long ago': [request(1), card(1, 'deploy', at(-15 * 24 * 3600)), request(2), decision(2, 'reject', 'deploy', at(-15 * 24 * 3600))],
    'worked around': [
      request(1),
      decision(1, 'reject', 'credentials'),
      called(1, 'call-1', 'failed'),
      called(2, 'call-2', 'completed'),
      row('tool_call_stops', { item_id: idOf('item', 3), project_id: PROJECT, kind: 'outside', created_at: at() }),
      called(3, 'call-3', 'failed'),
      called(4, 'call-4', 'failed'),
      row('tool_call_stops', { item_id: idOf('item', 1), project_id: PROJECT, kind: 'outside', created_at: at() }),
    ],
  }
  for (const [name, seed] of Object.entries(TALLIES))
    it.effect(name, () =>
      Effect.gen(function* () {
        const input = { seed: [...BASE, ...seed] }
        vector(name, input, yield* overStore(input, () => tallyOf(PROJECT)))
      }),
    )
})
