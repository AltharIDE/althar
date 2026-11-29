import type { CheckState } from '@althar/connectors'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { Errands } from '../src/Errands'
import { watchReleaseErrands } from '../src/errandWatch'
import { github, link, PATH, project, turn, withHost } from './errandSupport'
import { callTool } from './support'

/*
 * The release steps an errand keeps (a tag, an approval, a publish) wait on
 * what their host says: checks on a commit, a run waiting at a gate, a draft
 * release. The sweep wakes the coordinator's thread for a step only once all
 * its waits are met, once, and one step it can't read holds up no other.
 */

const WHERE = PATH.join('/')

describe('a release errand’s step, watched', () => {
  it.live('wakes its thread only once each of its waits is met, and only once', () => {
    let checks: CheckState = 'running'
    const { host, repository, working } = github({ checksOn: () => [{ name: 'post-merge', state: checks }] })
    return Effect.gen(function* () {
      const { projectId, coordinator } = yield* project(working)
      const head = 'c0ffee'.padEnd(40, '0')
      const keep = (body: string, step: Record<string, unknown>) =>
        Effect.gen(function* () {
          const message = yield* turn(coordinator, body)
          const kept = yield* callTool(coordinator, 'keep_errand', { message, steps: [step] })
          assert.match(kept, /^errand_[0-9a-f]+$/, kept)
          return kept
        })
      const tag = yield* keep('Tag v0.8.0 once main’s checks pass', {
        key: 'tag',
        tool: 'push_tag',
        target: `${WHERE} tag v0.8.0`,
        request: { tag: 'v0.8.0', commit: head },
        waits: [
          { kind: 'checks', target: head },
          { kind: 'required-check-missing', target: head },
          { kind: 'post-merge', target: head },
        ],
      })
      const approve = yield* keep('Approve the release run of v0.8.0', {
        key: 'approve',
        tool: 'approve_release_run',
        target: `${WHERE} tag v0.8.0 approval`,
        request: { tag: 'v0.8.0', gate: 'release', workflow: 'release' },
        waits: [{ kind: 'run', target: 'v0.8.0' }],
      })
      const publish = yield* keep('Publish v0.8.0 once it is drafted', {
        key: 'publish',
        tool: 'publish_release',
        target: `${WHERE} release v0.8.0`,
        request: { tag: 'v0.8.0' },
        waits: [{ kind: 'draft', target: 'v0.8.0' }],
      })
      const drafted = yield* keep('Publish v0.7.9 once it is drafted', {
        key: 'publish',
        tool: 'publish_release',
        target: `${WHERE} release v0.7.9`,
        request: { tag: 'v0.7.9' },
        waits: [{ kind: 'draft', target: 'v0.7.9' }],
      })
      const errands = yield* Errands
      const woken: Array<{ threadId: string; said: string }> = []
      const sweep = watchReleaseErrands(projectId, errands, new Set(), (threadId, said) => void woken.push({ threadId, said }))
      const wokenFor = (errand: string) => woken.filter((one) => one.said.includes(errand))

      // Checks still running, no run at a gate, no draft: nothing is woken.
      yield* sweep
      assert.deepStrictEqual(woken, [])
      // A run with no gate waits on nothing to approve, and a release published already isn't a draft.
      host.startRun(PATH, { ref: 'v0.8.0', name: 'release' })
      host.draftRelease(PATH, 'v0.8.0')
      yield* host.publishRelease(repository, 'v0.8.0', {})
      yield* sweep
      assert.deepStrictEqual(woken, [])

      checks = 'passed'
      host.draftRelease(PATH, 'v0.7.9')
      host.startRun(PATH, { ref: 'v0.8.0', name: 'release', gates: [{ name: 'release' }] })
      yield* sweep
      assert.lengthOf(wokenFor(tag), 1)
      assert.lengthOf(wokenFor(approve), 1)
      assert.lengthOf(wokenFor(publish), 0)
      assert.lengthOf(wokenFor(drafted), 1)
      assert.strictEqual(wokenFor(tag)[0]?.threadId, coordinator.threadId)
      const said = wokenFor(tag)[0]?.said ?? ''
      assert.include(said, `Errand ${tag}, step tag: its waits are met. Take it now: push_tag with `)
      assert.include(said, `"repository":"${WHERE}","errand":"${tag}","step":"tag"`)
      // Swept again, a step already woken isn't woken twice.
      yield* sweep
      assert.lengthOf(woken, 3)
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('waits on a task’s merge until its pull request lands, and leaves a wait it doesn’t know or a step it can’t read', () => {
    const head = 'c0ffee'.padEnd(40, '1')
    const { host, repository, working } = github({ checksOn: (sha) => (sha === head ? [{ name: 'test', state: 'passed' }] : undefined) })
    return Effect.gen(function* () {
      const { sql, projectId, coordinator, taskId, slug } = yield* project(working)
      const merged = yield* callTool(coordinator, 'keep_errand', {
        message: yield* turn(coordinator, 'Tag the release task’s merge v0.9.0'),
        steps: [
          {
            key: 'tag',
            tool: 'push_tag',
            taskId: slug,
            target: `${WHERE} tag v0.9.0`,
            request: { tag: 'v0.9.0', commit: `task:${slug}` },
            waits: [{ kind: 'task_merged', target: slug }],
          },
        ],
      })
      assert.match(merged, /^errand_[0-9a-f]+$/, merged)
      const other = yield* callTool(coordinator, 'keep_errand', {
        message: yield* turn(coordinator, 'Tag main v0.9.1 once its checks pass'),
        steps: [
          {
            key: 'tag',
            tool: 'push_tag',
            target: `${WHERE} tag v0.9.1`,
            request: { tag: 'v0.9.1', commit: head },
            waits: [{ kind: 'checks', target: head }],
          },
        ],
      })
      assert.match(other, /^errand_[0-9a-f]+$/, other)
      const errands = yield* Errands
      const woken: Array<string> = []
      const sweep = watchReleaseErrands(projectId, errands, new Set(), (_threadId, said) => void woken.push(said))
      const wokenFor = (errand: string) => woken.filter((said) => said.includes(errand))

      // A step on a repository the project hasn't can't be read: it is left, and the sweep goes on to the next.
      yield* sql`UPDATE errand_steps SET target = 'elsewhere/else tag v0.9.0' WHERE errand_id = ${merged}`
      yield* sweep
      assert.lengthOf(wokenFor(merged), 0)
      assert.lengthOf(wokenFor(other), 1)
      yield* sql`UPDATE errand_steps SET target = ${`${WHERE} tag v0.9.0`} WHERE errand_id = ${merged}`

      // No pull request yet, then one still open: the tag waits.
      yield* sweep
      const pull = host.addPullRequest({ path: PATH, title: 'Release 0.9.0', author: 'you' })
      const url = yield* link(sql, { projectId, taskId }, pull, { listening: true })
      yield* sweep
      assert.lengthOf(wokenFor(merged), 0)

      // A wait of a kind the sweep doesn't read is never taken for met, merged or not.
      yield* host.merge(repository, pull)
      yield* sql`UPDATE errand_steps SET waits = '[{"kind":"someday","target":"v0.9.0"}]' WHERE errand_id = ${merged}`
      yield* sweep
      assert.lengthOf(wokenFor(merged), 0)

      // Landed: the tag is taken now.
      yield* sql`UPDATE errand_steps SET waits = ${JSON.stringify([{ kind: 'task_merged', target: slug }])} WHERE errand_id = ${merged}`
      yield* sweep
      assert.lengthOf(wokenFor(merged), 1)
      assert.include(wokenFor(merged)[0] ?? '', 'Take it now: push_tag with ')
      assert.isNotEmpty(url)

      // A step that waits on the task's lead too is taken only once the task's news says the lead is done.
      const after = yield* callTool(coordinator, 'keep_errand', {
        message: yield* turn(coordinator, 'Once the lead is done and main is green, tag it v0.9.2'),
        steps: [
          {
            key: 'tag',
            tool: 'push_tag',
            taskId: slug,
            target: `${WHERE} tag v0.9.2`,
            request: { tag: 'v0.9.2', commit: head },
            waits: [
              { kind: 'lead_done', target: slug },
              { kind: 'checks', target: head },
            ],
          },
        ],
      })
      assert.match(after, /^errand_[0-9a-f]+$/, after)
      yield* sweep
      assert.lengthOf(wokenFor(after), 0)
      yield* watchReleaseErrands(projectId, errands, new Set([`${after}/tag`]), (_threadId, said) => void woken.push(said))
      assert.lengthOf(wokenFor(after), 1)
    }).pipe(Effect.provide(withHost(host)))
  })
})
