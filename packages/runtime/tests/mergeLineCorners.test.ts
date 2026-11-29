import type { BranchUpdate, ChangeRequest, CheckState, MergeWays, Review } from '@althar/connectors'
import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { Ids, newId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../src/Connections'
import { Coordinator } from '../src/Coordinator'
import { Instance } from '../src/Instance'
import { MergeLine } from '../src/MergeLine'
import { Projects } from '../src/Projects'
import { timestamp } from '../src/records'
import * as Runtime from '../src/Runtime'
import { Sessions } from '../src/Sessions'
import type { ToolAccess } from '../src/ToolServer'
import { callTool, fakeConnectors, HOST, hosted, runtime } from './support'

/*
 * The merge line at its corners, where mergeLine.test.ts doesn't go: what the merge tool refuses before it keeps
 * anything, a pull request that changes on its host after the person asked (merged at someone else's head, closed,
 * moved to another branch, made a draft, objected to, emptied), auto-merge turned off under it, the host's queue holding
 * one whose checks aren't green, a host that refuses a merge or an update in each of its ways or answers otherwise than
 * the line expects, leave_queue where the host won't, and a lead with no pull request of its own, several, or one that
 * conflicts. As there, the line is swept by hand and each turn is put in the store, with no agent.
 */

/** What the host answers in place of the fake, where a test says: an update's outcome, a merge it says it didn't make, and the rest. */
interface Answers {
  update?: BranchUpdate
  notMade?: boolean
  left?: Partial<ChangeRequest>
  ways?: Partial<MergeWays>
}

/**
 * A fake host whose checks a test sets by commit, passed unless said, and whose pull requests a test can change as the
 * host reads them (`edit`), as someone on its site would: their state, branch, draft, head or auto-merge. `linked`, its
 * pull requests' links are on the connected host's address, as a task's link to its own is.
 */
const host = (
  options: { readonly product?: 'github' | 'gitlab' | 'bitbucket_dc'; readonly autoMerge?: boolean; readonly linked?: boolean } = {},
) => {
  const checks = new Map<string, CheckState>()
  const edits = new Map<number, Partial<ChangeRequest>>()
  const objections = new Map<number, Array<Review>>()
  const answers: Answers = {}
  const { linked, ...fake } = options
  const made = makeFakeService({
    ...fake,
    checksFor: (_number, sha) => [{ name: 'test', state: checks.get(sha) ?? 'passed' }],
    checksOn: (sha) => [{ name: 'post-merge', state: checks.get(sha) ?? 'passed' }],
  })
  made.addRepository(['meridian', 'api'])
  const service: FakeService = {
    ...made,
    change: (...args) =>
      Effect.map(made.change(...args), (change) => ({
        ...change,
        ...(linked === true ? { url: change.url.replace('https://github.com', HOST) } : {}),
        ...edits.get(change.number),
      })),
    activity: (repository, number, cursor) =>
      Effect.map(made.activity(repository, number, cursor), (read) => ({
        ...read,
        reviews: [...read.reviews, ...(objections.get(number) ?? [])],
      })),
    updateBranch: (...args) => (answers.update === undefined ? made.updateBranch(...args) : Effect.succeed(answers.update)),
    leaveQueue: (...args) => Effect.map(made.leaveQueue(...args), (left) => ({ ...left, ...answers.left })),
    mergeWays: (...args) => Effect.map(made.mergeWays(...args), (ways) => ({ ...ways, ...answers.ways })),
    ...(made.madeFrom === undefined
      ? {}
      : {
          madeFrom: (...args) => (answers.notMade === true ? Effect.succeed(false) : (made.madeFrom?.(...args) ?? Effect.succeed(false))),
        }),
  }
  const pull = (title: string) => made.addPullRequest({ path: ['meridian', 'api'], title, author: 'you' }).number
  const edit = (number: number, set: Partial<ChangeRequest>) => void edits.set(number, { ...edits.get(number), ...set })
  /** Someone asks for changes on it now, on the host's clock of the moment rather than the fake's own. */
  const object = (number: number, login: string) =>
    void objections.set(number, [
      ...(objections.get(number) ?? []),
      { ...made.reviewAs(number, login, 'changes_requested'), at: new Date(Date.now() + 60_000).toISOString() },
    ])
  // What it did is read from the fake itself: a copy of it holds what it had then.
  return { service, did: made, checks, pull, edit, object, answers }
}

/** The project, its coordinator's thread, and a session of its in the store, without an agent. */
const opened = (path: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path })
    const threadId = yield* (yield* Coordinator).thread(project.projectId)
    const sessionId = yield* newId(Ids.providerSession)
    yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId: project.projectId, threadId, agentId: 'codex', state: 'active', startedAt: yield* timestamp })}`
    const access: ToolAccess = { role: 'coordinator', projectId: project.projectId, threadId, sessionId, taskId: null }
    return access
  })

/** A turn of the thread's, as the host records one: the person's message from the window, or news. Gives its message's id. */
const turn = (access: ToolAccess, origin: 'person' | 'news', body = 'Merge them once they’re green') =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${yield* timestamp} WHERE thread_id = ${access.threadId} AND state = 'delivered'`
    const accepted = yield* (yield* Sessions).send({
      envelope: yield* Runtime.envelope('thread.send', {}),
      threadId: access.threadId,
      body,
      sender: origin === 'person' ? { kind: 'window' } : { kind: 'internal' },
      origin: origin === 'person' ? 'system' : 'news',
    })
    const turnId = yield* newId(Ids.turnDelivery)
    yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: access.projectId, threadId: access.threadId, providerSessionId: access.sessionId, controllerGeneration: 1, state: 'delivered', origin, requestedAt: yield* timestamp, deliveredAt: yield* timestamp })}`
    yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: access.projectId, deliveryId: turnId, userInputId: accepted.inputId, position: 1 })}`
    return accepted.inputId
  })

/** Each merge errand, by its pull request's number. */
const errandsOf = (access: ToolAccess) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ id: string; state: string; number: number }>`
      SELECT e.id, e.state, json_extract(s.request, '$.number') AS number FROM errands e JOIN errand_steps s ON s.errand_id = e.id
      WHERE e.project_id = ${access.projectId} AND s.tool = 'merge_pull_request' ORDER BY e.created_at, e.rowid`
    return new Map(rows.map((row) => [row.number, row]))
  })

/** What Althar's news woke the thread with, all of it in one. */
const news = (access: ToolAccess) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return (yield* sql<{ body: string }>`
      SELECT body FROM user_inputs WHERE thread_id = ${access.threadId} AND input_origin = 'news' ORDER BY sequence`)
      .map((row) => row.body)
      .join('\n')
  })

/** Where the line last said a step stands, as a task's card reads it. */
const stands = (access: ToolAccess, errandId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ state: string }>`
      SELECT json_extract(payload, '$.state') AS state FROM observations
      WHERE project_id = ${access.projectId} AND subject_type = 'merge_line' AND subject_id = ${`${errandId}/merge`} AND kind = 'stands'
      ORDER BY rowid DESC LIMIT 1`
    return row?.state
  })

/** The merge line's cards in the thread: what each says of each pull request. */
const cards = (access: ToolAccess) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return (yield* sql<{
      content: string
    }>`SELECT content FROM thread_items WHERE thread_id = ${access.threadId} AND kind = 'merge_line' ORDER BY sequence`).map(
      (row) => JSON.parse(row.content) as { rows: ReadonlyArray<{ number: number; state: string; reason?: string }> },
    )
  })

const merge = (access: ToolAccess, args: Record<string, unknown>) => callTool(access, 'merge_pull_request', args)

/** Takes an errand's step in a turn news started, as the thread does once woken. */
const takeStep = (access: ToolAccess, errand: string) =>
  Effect.gen(function* () {
    yield* turn(access, 'news', 'Althar’s merge line')
    return yield* merge(access, { errand, step: 'merge' })
  })
const sweep = (access: ToolAccess) => Effect.flatMap(MergeLine, (line) => line.tick(access.projectId))

/** The runtime, the coordinator's agent signed out so a wake waits as news, and the line swept only by hand. */
const layer = (service: FakeService) =>
  runtime(
    ':memory:',
    {},
    { connectors: fakeConnectors({ github: service }), signedOut: ['claude-code'], mergeLineEvery: Duration.infinity },
  )

describe('the merge tool at its edges', () => {
  it.live('refuses an ask with no message, no pull request, or an errand with no such merge; one merged already is said so', () => {
    const { service, did, checks, pull, edit } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const access = yield* opened(working)
      const waiting = pull('Retry refunds')
      const merged = pull('Cap retries')
      const loose = pull('Log retries')
      checks.set(`head-${waiting}`, 'running')
      assert.match(yield* merge(access, { pull_request: `#${waiting}`, head: `head-${waiting}` }), /Name the person’s message/)
      const message = yield* turn(access, 'person')
      // The coordinator has no pull request of its own to fall back on.
      assert.match(yield* merge(access, { head: `head-${waiting}`, message }), /Say which pull request/)
      assert.match(yield* merge(access, { errand: 'errand_none', step: 'merge' }), /That errand has no merge waiting/)
      assert.match(yield* merge(access, { pull_request: `#${waiting}`, head: `head-${waiting}`, message }), /checks are running/)
      const errand = (yield* errandsOf(access)).get(waiting)?.id ?? ''
      yield* sweep(access)
      assert.strictEqual(yield* stands(access, errand), 'checks')
      assert.match(yield* merge(access, { errand, step: 'tag' }), /The waiting merge step is "merge"/)
      did.mergeByHand(merged)
      assert.match(yield* merge(access, { pull_request: `#${merged}`, head: `head-${merged}`, message }), /PR #2 is merged already/)
      assert.match(yield* callTool(access, 'leave_queue', { pull_request: `#${loose}` }), /PR #3 is in no queue, train or line/)
      // A pull request with no commits: no head to name, and any head named has moved on from it.
      edit(loose, { headSha: null })
      assert.match(yield* merge(access, { pull_request: `#${loose}`, message }), /PR #3 is at no commit now/)
      assert.match(
        yield* merge(access, { pull_request: `#${loose}`, head: `head-${loose}`, message }),
        /moved on to no commit since head-3/,
      )
      // A sweep of every project reads this one's line too: green now, it is brought up to date with main, which #2 moved,
      // its reviews unread as the host didn't answer for them.
      checks.set(`head-${waiting}`, 'passed')
      did.failNext('activity', 'unreachable')
      yield* Effect.flatMap(MergeLine, (line) => line.tick())
      assert.deepStrictEqual(did.updated, [waiting])
      yield* sweep(access)
      assert.include(yield* news(access), `errand "${errand}"`)
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('says each its place in a line of four: 2nd, 3rd and 4th behind the merge in flight', () => {
    const { service, did, pull } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const access = yield* opened(working)
      did.landLater()
      const numbers = [pull('One'), pull('Two'), pull('Three'), pull('Four')]
      const message = yield* turn(access, 'person')
      const said: Array<string> = []
      for (const number of numbers) said.push(yield* merge(access, { pull_request: `#${number}`, head: `head-${number}`, message }))
      assert.match(said[0] ?? '', /lands it later/)
      assert.match(said[1] ?? '', /2nd in line for main, behind #1/)
      assert.match(said[2] ?? '', /3rd in line for main, behind #1, #2/)
      assert.match(said[3] ?? '', /4th in line for main, behind #1, #2, #3/)
    }).pipe(Effect.provide(layer(service)))
  })
})

describe('a pull request that changed on its host after the person asked', () => {
  it.live('ends merged at someone else’s head, closed, or moved to another branch; is objected to as a draft or for changes', () => {
    const { service, did, checks, pull, edit, object } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const access = yield* opened(working)
      const titles = ['Merged by hand', 'Closed', 'Into release', 'Back to a draft', 'Changes asked', 'Emptied']
      const numbers = titles.map((title) => pull(title))
      for (const number of numbers) checks.set(`head-${number}`, 'running')
      const message = yield* turn(access, 'person')
      for (const number of numbers) yield* merge(access, { pull_request: `#${number}`, head: `head-${number}`, message })
      const [byHand = 0, closed = 0, retargeted = 0, drafted = 0, objected = 0, emptied = 0] = numbers
      did.mergeByHand(byHand)
      edit(byHand, { headSha: 'theirs-1' })
      did.close(closed)
      edit(retargeted, { target: 'release' })
      edit(drafted, { draft: true })
      object(objected, 'ana')
      edit(emptied, { headSha: null })
      yield* sweep(access)
      const heard = yield* news(access)
      assert.include(heard, 'PR #1 was merged on GitHub at theirs-1, a head someone else pushed, not the one the person saw.')
      assert.include(heard, 'PR #2 was closed on GitHub, so it isn’t merged.')
      assert.include(heard, 'PR #3 goes into release now, not main, which the person asked for.')
      assert.include(heard, 'PR #4 went back to a draft after the person asked.')
      assert.include(heard, 'ana asked for changes on PR #5 after the person asked.')
      // The last has nothing to merge: it waits, said on its task's card as empty, with no step to take.
      const errands = yield* errandsOf(access)
      assert.strictEqual(yield* stands(access, errands.get(emptied)?.id ?? ''), 'empty')
      assert.notInclude(heard, `errand "${errands.get(emptied)?.id ?? ''}"`)
      assert.deepStrictEqual(did.merged, [])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('auto-merge on where the host has no server to name, until someone turns it off: its errand ends', () => {
    const { service, did, pull, edit } = host({ autoMerge: true })
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const access = yield* opened(working)
      const number = pull('Retry refunds')
      const message = yield* turn(access, 'person')
      assert.match(
        yield* merge(access, { pull_request: `#${number}`, head: `head-${number}`, message }),
        /Auto-merge is on for PR #1 at head-1, by squash: GitHub merges it into main once its checks pass/,
      )
      assert.deepStrictEqual(did.merged.at(-1)?.how, 'auto')
      yield* sweep(access)
      const errand = (yield* errandsOf(access)).get(number)?.id ?? ''
      assert.strictEqual(yield* stands(access, errand), 'automerge')
      edit(number, { autoMerge: false })
      yield* sweep(access)
      assert.include(yield* news(access), 'Auto-merge was turned off for PR #1 on GitHub.')
    }).pipe(Effect.provide(layer(service)))
  })
})

describe('the host’s own queue, with checks that aren’t green', () => {
  it.live('keeps one whose checks failed out of the queue, and one whose checks run waiting for them', () => {
    const { service, did, checks, pull } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const access = yield* opened(working)
      did.mergeQueue()
      const red = pull('Breaks the build')
      const running = pull('Still testing')
      checks.set(`head-${red}`, 'failed')
      checks.set(`head-${running}`, 'running')
      const message = yield* turn(access, 'person')
      assert.match(yield* merge(access, { pull_request: `#${red}`, head: `head-${red}`, message }), /checks failed at head-1/)
      assert.match(yield* merge(access, { pull_request: `#${running}`, head: `head-${running}`, message }), /PR #2’s checks are running/)
      assert.deepStrictEqual(did.merged, [])
      // Its checks cancelled rather than failed, the card says they must run; the running one, green now, goes in the queue.
      checks.set(`head-${red}`, 'cancelled')
      checks.set(`head-${running}`, 'passed')
      yield* sweep(access)
      const rows = (yield* cards(access)).at(-1)?.rows ?? []
      assert.deepInclude(rows[0], { state: 'sent_back', reason: 'Checks were cancelled. They must run and pass before it merges.' })
      assert.deepInclude(rows[1], { state: 'queued' })
      const errand = (yield* errandsOf(access)).get(running)?.id ?? ''
      assert.include(yield* news(access), `errand "${errand}"`)
      assert.match(yield* takeStep(access, errand), /PR #2 is in main’s merge queue at head-2/)
    }).pipe(Effect.provide(layer(service)))
  })
})

describe('a host that refuses', () => {
  it.live('a merge: the queue it says to use by its own button, a head that moved on, and no answer at all', () => {
    const { service, did, pull } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const access = yield* opened(working)
      const queued = pull('Queue only')
      const moved = pull('Moved on')
      const silent = pull('No answer')
      const message = yield* turn(access, 'person')
      const ask = (number: number) => merge(access, { pull_request: `#${number}`, head: `head-${number}`, message })
      did.failNext('merge', 'rejected', undefined, 405, { message: 'Changes must be made through the merge queue' })
      assert.match(
        yield* ask(queued),
        /main merges only through its merge queue: the person adds it with Merge when ready on .*pull\/1.*out of Althar’s line/,
      )
      did.failNext('merge', 'rejected', undefined, 422, { message: 'Head branch was modified' })
      assert.match(yield* ask(moved), /PR #2 moved on while GitHub merged it, so it wasn’t merged/)
      // Asked now, it waits for no one still open ahead of it, only for a merge in flight.
      did.failNext('merge', 'unreachable', undefined, 502)
      assert.match(
        yield* merge(access, { pull_request: `#${silent}`, head: `head-${silent}`, message, now: true }),
        /GitHub didn’t answer: .*It is read back before another try/,
      )
      assert.deepStrictEqual(did.merged, [])
    }).pipe(Effect.provide(layer(service)))
  })

  for (const [product, button] of [
    ['gitlab', 'Set to auto-merge'],
    ['bitbucket_dc', 'Add to merge queue'],
  ] as const)
    it.live(`a merge on ${product}, which names its own button for the queue`, () => {
      const { service, did, pull } = host({ product })
      const { working } = hosted(['meridian', 'api'])
      return Effect.gen(function* () {
        const access = yield* opened(working)
        const number = pull('Queue only')
        const message = yield* turn(access, 'person')
        did.failNext('merge', 'forbidden', undefined, 403, { message: 'Merging is only through the merge train' })
        assert.include(yield* merge(access, { pull_request: `#${number}`, head: `head-${number}`, message }), `with ${button} on`)
        assert.strictEqual((yield* errandsOf(access)).get(number)?.state, 'paused')
      }).pipe(Effect.provide(layer(service)))
    })

  it.live('an update: refused in no words, and one whose head the host expected moved, which is asked again', () => {
    const { service, did, pull } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const access = yield* opened(working)
      const refusedOne = pull('Refused')
      const raced = pull('Raced')
      did.writeTo('main')
      const message = yield* turn(access, 'person')
      for (const number of [refusedOne, raced]) yield* merge(access, { pull_request: `#${number}`, head: `head-${number}`, message })
      // One at a time, each holds the slot for its update; the one it can't bring up to date steps out of line.
      did.failNext('updateBranch', 'rejected', undefined, 422, { message: '' })
      yield* sweep(access)
      did.failNext('updateBranch', 'rejected', undefined, 422, { message: 'expected head sha didn’t match current head' })
      yield* sweep(access)
      // The race is said nowhere and noted as nothing: the next sweep brings it up to date.
      assert.deepStrictEqual(did.updated, [])
      yield* sweep(access)
      assert.deepStrictEqual(did.updated, [raced])
      const heard = yield* news(access)
      assert.include(heard, 'and Althar can’t merge it in: GitHub refused to update its branch. Its task’s lead merges it in')
      assert.notInclude(heard, 'expected head')
      const errands = yield* errandsOf(access)
      assert.strictEqual(yield* stands(access, errands.get(refusedOne)?.id ?? ''), 'stuck')
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('an update that conflicts steps out of line, naming the files, for its lead to settle', () => {
    const { service, did, pull } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const access = yield* opened(working)
      const number = pull('Clashes')
      did.writeTo('main')
      did.fallBehind(number, ['src/retry.ts'])
      const message = yield* turn(access, 'person')
      assert.match(yield* merge(access, { pull_request: `#${number}`, head: `head-${number}`, message }), /behind main/)
      yield* sweep(access)
      yield* sweep(access)
      assert.match(yield* news(access), /PR #1 conflicts with main at other-1 \(src\/retry\.ts\): its task’s lead settles it.*message_lead/)
      const errand = (yield* errandsOf(access)).get(number)?.id ?? ''
      assert.strictEqual(yield* stands(access, errand), 'conflict')
      assert.deepStrictEqual(did.updated, [])
    }).pipe(Effect.provide(layer(service)))
  })
})

describe('the host answering otherwise than the line expects', () => {
  it.live('an update it says is current, or whose head moved, is read again; one it says it didn’t make is someone else’s', () => {
    const { service, did, pull, answers } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const access = yield* opened(working)
      const number = pull('Retry refunds')
      did.writeTo('main')
      const message = yield* turn(access, 'person')
      assert.match(yield* merge(access, { pull_request: `#${number}`, head: `head-${number}`, message }), /behind main at other-1/)
      answers.update = { outcome: 'current' }
      yield* sweep(access)
      answers.update = { outcome: 'moved', head: `head-${number}` }
      yield* sweep(access)
      assert.deepStrictEqual(did.updated, [])
      // Brought up to date at last, but GitHub says the head after isn't the merge it made: it isn't taken for Althar's.
      delete answers.update
      answers.notMade = true
      yield* sweep(access)
      assert.deepStrictEqual(did.updated, [number])
      yield* sweep(access)
      assert.include(yield* news(access), 'Someone else pushed to PR #1 (it is at head-1+other now), so it isn’t merged unseen.')
      assert.deepStrictEqual(did.merged, [])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('a merge the host puts in a queue it didn’t say it had is in flight until a read shows it landed', () => {
    const { service, did, pull, answers } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const access = yield* opened(working)
      did.mergeQueue()
      answers.ways = { queue: null }
      const number = pull('Retry refunds')
      const message = yield* turn(access, 'person')
      assert.match(
        yield* merge(access, { pull_request: `#${number}`, head: `head-${number}`, message }),
        /GitHub put PR #1 in main’s merge queue at head-1: it merges once the queue’s checks pass/,
      )
      // The host can't be read: the line waits for it, and the errand is left as it was.
      did.failNext('change', 'unreachable')
      yield* sweep(access)
      assert.strictEqual((yield* errandsOf(access)).get(number)?.state, 'open')
      did.mergeByHand(number)
      yield* sweep(access)
      const errand = (yield* errandsOf(access)).get(number)?.id ?? ''
      assert.match(yield* takeStep(access, errand), /is merged into main/)
      // Long after it landed, main is no longer watched for going red.
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE observations SET observed_at = '2020-01-01T00:00:00.000Z' WHERE kind = 'landed'`
      did.writeTo('main')
      yield* sweep(access)
      assert.notInclude(yield* news(access), 'Main is red')
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('leave_queue where the host won’t turn its auto-merge off, or still has it set to merge, says the person does', () => {
    const { service, did, checks, pull, edit, answers } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const access = yield* opened(working)
      const number = pull('Retry refunds')
      checks.set(`head-${number}`, 'running')
      const message = yield* turn(access, 'person')
      assert.match(yield* merge(access, { pull_request: `#${number}`, head: `head-${number}`, message }), /checks are running/)
      // Someone set it to merge on the host's site too.
      edit(number, { autoMerge: true })
      did.failNext('leaveQueue', 'unreachable')
      assert.match(
        yield* callTool(access, 'leave_queue', { pull_request: `#${number}` }),
        /Took PR #1 out of Althar’s line for main.*GitHub didn’t take PR #1 out: the person takes it out on /,
      )
      answers.left = { autoMerge: true }
      assert.match(
        yield* callTool(access, 'leave_queue', { pull_request: `#${number}` }),
        /^GitHub still has PR #1 set to merge. The person takes it out on /,
      )
      // Out of the line, its card says it is on hold.
      yield* sweep(access)
      assert.deepInclude((yield* cards(access)).at(-1)?.rows[0], { state: 'sent_back', reason: 'On hold. It goes back in when you say.' })
    }).pipe(Effect.provide(layer(service)))
  })
})

describe('a lead merging its own task’s pull request', () => {
  /** A task with as many pull requests as given, and its lead's last session in the store, ended. */
  const leadWith = (coordinator: ToolAccess, numbers: ReadonlyArray<number>) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Retry refunds' }),
        projectId: coordinator.projectId,
        title: 'Retry refunds',
      })
      const [row] = yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${task.taskId}`
      const at = yield* timestamp
      for (const number of numbers) {
        const url = `${HOST}/meridian/api/pull/${number}`
        yield* sql`INSERT INTO external_links ${sql.insert({ id: yield* newId(Ids.externalLink), projectId: coordinator.projectId, taskId: task.taskId, product: 'github', kind: 'change', externalId: String(number), ref: String(number), key: String(number), url, snapshot: JSON.stringify({ number, state: 'open' }), listening: 1, createdAt: at, updatedAt: at })}`
      }
      const sessionId = yield* newId(Ids.providerSession)
      yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId: coordinator.projectId, threadId: task.threadId, agentId: 'missing', state: 'completed', startedAt: at, endedAt: at })}`
      const lead: ToolAccess = { role: 'lead', projectId: coordinator.projectId, threadId: task.threadId, sessionId, taskId: task.taskId }
      return { lead, slug: row?.slug ?? '' }
    })

  it.live('with none yet keeps it for when there is one; with several, names which', () => {
    const { service, did, pull } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const coordinator = yield* opened(working)
      const first = pull('Retry refunds')
      const second = pull('Cap retries')
      const none = yield* leadWith(coordinator, [])
      const asked = yield* turn(none.lead, 'person', 'Merge it')
      assert.include(
        yield* merge(none.lead, { head: 'head-1', message: asked }),
        `Your task has no pull request yet. To merge it once it has one, keep_errand with a merge_pull_request step: target task:${none.slug}`,
      )
      const several = yield* leadWith(coordinator, [first, second])
      const again = yield* turn(several.lead, 'person', 'Merge it')
      assert.match(yield* merge(several.lead, { head: 'head-1', message: again }), /Your task has 2 pull requests: say which/)
      assert.deepStrictEqual(did.merged, [])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('one that conflicts is the lead’s own to merge its branch into, never passed on', () => {
    const { service, did, pull, edit } = host({ linked: true })
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const coordinator = yield* opened(working)
      const number = pull('Retry refunds')
      const { lead } = yield* leadWith(coordinator, [number])
      edit(number, { conflicts: true })
      const message = yield* turn(lead, 'person', 'Merge it')
      assert.match(yield* merge(lead, { head: `head-${number}`, message }), /PR #1 conflicts with main/)
      yield* sweep(coordinator)
      const heard = yield* news(lead)
      assert.include(heard, 'and merge main into your branch yourself, never by a rebase')
      assert.notInclude(heard, 'message_lead')
      assert.deepStrictEqual(yield* news(coordinator), '')
      assert.deepStrictEqual(did.merged, [])
    }).pipe(Effect.provide(layer(service)))
  })
})
