import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'

import { NotFound } from '../../../src/kit/errors/errors'
import { Queries } from '../../../src/read/queries/queries'
import { stuckOf } from '../../../src/read/queries/calls'
import { itemOf } from '../../../src/read/queries/items'
import { runtime } from '../../support/support'

/*
 * What a screen reads of a thread's items and calls as the store keeps them:
 * a repository's setup, how it ended or that it still runs, and makes do
 * with what an older or odd item lacks.
 */

const row = (kind: string, content: unknown) => ({
  id: 'i1',
  sequence: 1,
  kind,
  content: JSON.stringify(content),
  agentId: null,
  inputState: null,
  disposition: null,
  decision: null,
  createdAt: '2026-10-01T10:00:00.000Z',
})

const contentOf = (kind: string, content: unknown) => {
  const item = itemOf(row(kind, content))
  return item?.kind === kind ? (item.content as unknown as Record<string, unknown>) : undefined
}

describe('a step of the work, as its thread shows it', () => {
  const notice = (step: unknown) => contentOf('notice', { source: 'runtime', severity: 'info', title: 'New change · lanes', step })

  it('is told whole, so it is drawn as a row with its ways on: who split a change, what one waits for, a helper’s own thread', () => {
    const steps = [
      { kind: 'new_change', name: 'lanes', branch: 'althar/lanes', toward: 'althar/board', by: 'lead', waits: 'board' },
      { kind: 'shipped', name: 'lanes', branch: 'PR #12', toward: null },
      { kind: 'merged', name: 'lanes', branch: 'PR #12', toward: null },
      { kind: 'joined', name: 'lanes', branch: 'board', toward: null },
      { kind: 'dropped', name: 'spike', branch: 'althar/spike', toward: null },
      { kind: 'helper', name: 'Read it', branch: 'on the task’s change', toward: null, thread: 'thr_1' },
    ]
    for (const step of steps) assert.deepStrictEqual(notice(step)?.step, step)
  })

  it('leaves a line plain where it marks none, or one kept without what its row says', () => {
    for (const step of [undefined, {}, { kind: 'helper', name: 'Read it' }]) assert.notProperty(notice(step), 'step')
  })
})

describe('what a line of Althar’s is built on, as its thread shows it', () => {
  const said = { source: 'runtime', severity: 'warning', title: 'PR #12 left the merge queue: test failed.' }

  it('is told with it: its links, the ends of the logs, and the details folded under it', () => {
    const more = {
      links: [
        { label: 'PR #12', url: 'https://github.com/meridian/api/pull/12' },
        { label: 'test', url: 'https://github.com/meridian/api/runs/1', at: 32 },
      ],
      logs: [{ name: 'test', url: 'https://github.com/meridian/api/runs/1', log: '1 failed', missing: null }],
      details: '$ bun install\nerror: no lockfile',
    }
    assert.deepInclude(contentOf('notice', { ...said, ...more }), more)
  })

  it('names none of them where the line has none, or what was kept can’t be read as one', () => {
    for (const kept of [{}, { links: [], logs: [], details: '' }, { links: [{ label: 'PR #12' }], logs: [{}] }])
      assert.doesNotHaveAnyKeys(contentOf('notice', { ...said, ...kept }), ['links', 'logs', 'details'])
  })
})

describe('a repository’s setup, as its thread shows it', () => {
  it('says how it ended: when, its code, whether it ran out of time or was stopped, and its last line', () => {
    assert.deepStrictEqual(
      contentOf('setup', {
        repository: 'api',
        command: 'bun install',
        kept: true,
        startedAt: '2026-10-01T10:00:00.000Z',
        ended: { at: '2026-10-01T10:01:00.000Z', code: 1, timedOut: true, stopped: false, last: 'error: lockfile had changes' },
      }),
      {
        repository: 'api',
        command: 'bun install',
        kept: true,
        startedAt: '2026-10-01T10:00:00.000Z',
        ended: { at: '2026-10-01T10:01:00.000Z', code: 1, timedOut: true, stopped: false, last: 'error: lockfile had changes' },
      },
    )
  })

  it('says one still running has not ended, and makes do with an end that says little', () => {
    assert.deepInclude(contentOf('setup', { repository: 'web', command: 'make', startedAt: 't' }), { kept: false, ended: null })
    assert.deepInclude(contentOf('setup', { repository: 'web', command: 'make', startedAt: 't', ended: { at: 'u', code: 'odd' } }), {
      ended: { at: 'u', code: null, timedOut: false, stopped: false, last: null },
    })
    assert.deepInclude(contentOf('setup', {}), { repository: '', command: '', startedAt: '', ended: null })
  })
})

describe('what is heard of a pull request, as its thread shows it', () => {
  const heard = { source: 'github', kind: 'comment', from: 'coderabbitai[bot]', where: 'PR #1', text: 'The retry has no limit.' }

  it('says which review bot spoke, and whether the project trusts it, so it can be trusted from there', () => {
    const bot = { login: 'coderabbitai[bot]', name: 'CodeRabbit', trusted: false }
    assert.deepInclude(contentOf('arrival', { ...heard, bot }), { bot })
    assert.deepInclude(contentOf('arrival', { ...heard, bot: { ...bot, trusted: true } }), { bot: { ...bot, trusted: true } })
  })

  it('names no bot where none spoke, or where the item doesn’t say which', () => {
    assert.notProperty(contentOf('arrival', heard), 'bot')
    assert.notProperty(contentOf('arrival', { ...heard, bot: { name: 'CodeRabbit' } }), 'bot')
  })

  it('names the checks that failed though none requires them, where there are any', () => {
    const checks = { ...heard, kind: 'checks', failing: [] }
    assert.deepInclude(contentOf('arrival', { ...checks, optional: ['Workers Builds'] }), { failing: [], optional: ['Workers Builds'] })
    assert.notProperty(contentOf('arrival', { ...checks, optional: [] }), 'optional')
  })
})

describe('a run’s card, as its thread shows it', () => {
  it('runs the project’s default where it names no runnable, and nowhere of a task where it names none', () => {
    assert.deepInclude(contentOf('run', { launchId: 'proc_1', where: 'main', command: 'bun dev' }), {
      launchId: 'proc_1',
      taskId: null,
      runnableId: null,
      url: null,
    })
  })
})

describe('a tool call, as its thread shows it', () => {
  it('reads its command, and says it at a glance where that is shorter', () => {
    assert.deepInclude(
      contentOf('tool_call', { title: 'Run tests', kind: 'execute', rawInput: { command: 'cd web && npm test 2>&1 | tail -5' } }),
      {
        command: 'cd web && npm test 2>&1 | tail -5',
        label: 'npm test',
        status: 'pending',
      },
    )
    assert.notProperty(contentOf('tool_call', { title: 'Run tests', kind: 'execute', rawInput: { command: 'npm test' } }), 'label')
    assert.deepInclude(contentOf('tool_call', { title: 'Think' }), { toolKind: 'other', command: null })
  })
})

describe('a question, as its thread shows it', () => {
  it('reads one whose call has gone as taken back with its task, and one answered with what was said', () => {
    assert.deepInclude(contentOf('question', { attentionId: 'att_1', message: 'Which?', fields: [] }), {
      state: 'withdrawn',
      withdrawn: 'task',
      toolCallId: null,
      answers: null,
    })
    const answered = itemOf({
      ...row('question', { attentionId: 'att_2', message: 'Which?', fields: [], toolCallId: 'ask-1' }),
      questionState: 'answered',
      questionPayload: JSON.stringify({ answers: { database: { values: ['redis'] } } }),
    })
    assert.deepInclude(answered?.kind === 'question' ? answered.content : undefined, {
      state: 'answered',
      toolCallId: 'ask-1',
      answers: { database: { values: ['redis'] } },
      withdrawn: null,
    })
  })
})

describe('a call for a step that needs the person', () => {
  it('keeps only the ways it was tried that it knows', () => {
    assert.deepInclude(stuckOf({ step: 'implement', why: 'stalled', tried: ['carried_on', 'restarted', 'redirected', 'shouted', 3] }), {
      tried: ['carried_on', 'restarted', 'redirected'],
    })
    assert.notProperty(stuckOf({ step: 'implement', why: 'stalled', tried: 'carried_on' }), 'tried')
  })
})

describe('a task a screen asks for that isn’t there', () => {
  it.live('is not found, as a summary, as a card, or by a file it changed', () =>
    Effect.gen(function* () {
      const queries = yield* Queries
      assert.instanceOf(yield* Effect.flip(queries.task('task_gone')), NotFound)
      assert.instanceOf(yield* Effect.flip(queries.card('task_gone')), NotFound)
      // Nor is a file it changed, with no worktree to read it in.
      assert.instanceOf(yield* Effect.flip(queries.fileDiff('task_gone', 'README.md')), NotFound)
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime())))),
  )
})
