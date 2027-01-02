import { chmodSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { makeFakeService } from '@althar/connectors/testing'
import { Ids, newId } from '@althar/domain'
import { identify } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { Coordinator } from '../../../src/coordinator/coordinator'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Changes } from '../../../src/workflow/changes/changes'
import { timestamp } from '../../../src/store/records/records'
import { ask, cards, connect, git, runtimeWith, tipOf } from '../../support/changesSupport'
import { callTool, HOST, hosted, settle, until } from '../../support/support'

/*
 * A merge an agent asks for, on the person's word, of a pull request that lacks what its task's lead committed: it never goes
 * without it unsaid. What can go up goes, and what would merge is read again; what can't is said, and nothing merges.
 */

/** A turn of the coordinator's the person's message began, in a session of its in the store, without an agent. */
const asked = (projectId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const threadId = yield* (yield* Coordinator).thread(projectId)
    const sessionId = yield* newId(Ids.providerSession)
    yield* (yield* Sessions).stop(threadId)
    yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId, threadId, agentId: 'codex', state: 'active', startedAt: yield* timestamp })}`
    yield* sql`UPDATE provider_sessions SET state = 'completed', ended_at = ${yield* timestamp} WHERE thread_id = ${threadId} AND id <> ${sessionId}`
    const { inputId } = yield* (yield* Sessions).send({
      envelope: yield* Runtime.envelope('thread.send', {}),
      threadId,
      body: 'Merge it',
      sender: { kind: 'window' },
    })
    const turnId = yield* newId(Ids.turnDelivery)
    const at = yield* timestamp
    yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId, threadId, providerSessionId: sessionId, controllerGeneration: 1, state: 'delivered', origin: 'person', requestedAt: at, deliveredAt: at })}`
    yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId, deliveryId: turnId, userInputId: inputId, position: 1 })}`
    const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId, taskId: null }
    return { access, message: inputId }
  })

describe('a merge an agent asks for of a pull request that lacks what its lead committed', () => {
  for (const [how, title] of [
    ['goes', 'sends it, and merges nothing nobody saw'],
    ['stuck', 'says it isn’t on it yet each time it is asked where it can’t be sent, and merges nothing'],
    ['persons', 'says the person pushes it where the project leaves that to them, and merges nothing'],
  ] as const)
    it.live(title, () => {
      const { working, bare } = hosted()
      const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare) })
      github.addRepository(['meridian', 'api'])
      identify(working, 'Fake', 'fake@althar.test')
      return Effect.gen(function* () {
        yield* connect('github', HOST)
        const projectId = yield* ask(working, 'Add a retry. [coordinator:plan] [lead:finish] [lead:edit] [review:pass]')
        const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
        const sql = yield* SqlClient.SqlClient
        yield* (yield* Changes).markReady(ready?.taskId ?? '')
        yield* (yield* Sessions).stop(ready?.threadId ?? '')
        yield* settle()
        const [folder] = yield* sql<{ path: string }>`
          SELECT path FROM folders WHERE task_id = ${ready?.taskId ?? ''} AND access = 'write' AND state = 'ready'`
        const path = folder?.path ?? ''
        const head = tipOf(bare)()
        // Committed just after its last turn, so it is the lead's, and nothing has sent it.
        writeFileSync(join(path, 'late.ts'), 'export const late = true\n')
        git(path, 'add', '-A')
        git(path, 'commit', '-q', '-m', 'Cap the retries')
        if (how === 'persons') yield* sql`UPDATE policies SET rules = json_set(rules, '$.pushCommits', json('false'))`
        if (how === 'stuck') {
          const hook = join(bare, 'hooks', 'pre-receive')
          writeFileSync(hook, '#!/bin/sh\necho "Not now" >&2\nexit 1\n')
          chmodSync(hook, 0o755)
        }
        const { access, message } = yield* asked(projectId)
        const merge = callTool(access, 'merge_pull_request', { pull_request: '#1', head, message })
        const waits = {
          goes: 'Althar pushed them now, so it wasn’t merged.',
          stuck: 'aren’t on PR #1 yet: they go up before it merges, with its lead’s push_to_pull_request.',
          persons: 'aren’t on PR #1 yet, and this project leaves pushing to the person: they push them before it merges.',
        }[how]
        assert.include(yield* merge, waits)
        // Its card says why they wait by now, which is the person's to go on past, never an agent's.
        if (how !== 'goes') assert.include(yield* merge, waits)
        assert.deepStrictEqual(github.merged, [])
        assert.strictEqual(tipOf(bare)() === git(path, 'rev-parse', 'HEAD'), how === 'goes')
      }).pipe(Effect.provide(runtimeWith({ github })))
    })
})
