import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { BUILT, BUILT_FIXED, DESCRIBED, played, type Script, script, type Turn } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { TestClock } from 'effect/testing'
import { SqlClient } from 'effect/sql'

import { Queries } from '../../../src/read/queries/queries'
import { askedIn, fixesCode } from '../../../src/workflow/changes/othersAtWork'
import { Sessions } from '../../../src/sessions/sessions'
import * as Runtime from '../../../src/runtime'
import { fakeConnectors, HOST, hosted, items, onTestClock, runtime, until } from '../../support/support'

import { runtimeWith, connect, ask, cards, tipOf, arrivals } from '../../support/changesSupport'

/*
 * Another agent at work on a pull request whose checks failed (DEV-206): a
 * bot pushed to it, or someone asked one on it, since they failed. Althar's
 * lead holds back from them for a while, the thread saying so, and fixes them
 * once that is over, the thread saying so again; a fix that lands meanwhile
 * leaves it nothing to do.
 */

/** Its lead does the task, committing it, and reports it with its pull request's description. */
const did: Turn = [
  { commit: 'change.txt', message: 'Change it' },
  { call: 'finish_step', input: { summary: 'Did the task.', built: BUILT, descriptions: [{ text: DESCRIBED }] } },
]
/** Told its checks failed, it commits a fix and pushes it itself. */
const fixes: Turn = [
  { commit: 'fixed-1.txt', message: 'Fix the failing check' },
  { call: 'push_to_pull_request' },
  { call: 'finish_step', input: { summary: 'Fixed the failing check, and pushed it.', built: BUILT_FIXED } },
  { say: 'Fixed the failing check, and pushed it.' },
]
/** Told they fail again, it commits another fix and pushes that. */
const fixesAgain: Turn = [
  { commit: 'fixed-2.txt', message: 'Fix the failing check again' },
  { call: 'push_to_pull_request' },
  { call: 'finish_step', input: { summary: 'Fixed the failing check again, and pushed it.', built: BUILT_FIXED } },
  { say: 'Fixed the failing check again, and pushed it.' },
]
/** What each of the lead's scripted turns was given, in order. */
const toldLead = (agent: Script) => agent.given.flatMap((one) => (one.role === 'lead' ? [one.prompt] : []))

const WAITING = 'Claude is at work on PR #1, so the lead waits up to 20 minutes before fixing the checks.'
const WENT_AHEAD = 'The checks on PR #1 still fail after 20 minutes waiting for Claude, so the lead is fixing them now.'
const AGAIN = 'Running a failed check on PR #1 again.'
/** A head of the pull request a bot pushed: one the task's folder can't fetch, so its lead isn't asked to bring it in (DEV-173). */
const FIXED_BY_BOT = 'claude-fix'

const failing = { name: 'test', state: 'failed' as const, log: 'FAIL limit.test.ts' }

const notices = (threadId: string) =>
  Effect.map(items(threadId), (all) => all.flatMap((item) => (item.kind === 'notice' ? [String(item.content.title)] : [])))

type State = 'running' | 'failed' | 'passed'

/**
 * A pull request whose first head's checks run, then fail as `state` says; on the first fix the lead pushes they are as
 * `fixChecks` says, passing unless a test says, and on any after they pass. A bot's head, once the test pushes one, has
 * the checks `botChecks` says.
 */
const pullRequest = (bare: string) => {
  const at: { state: 'running' | 'failed'; botHead: string | null; botChecks: State; fixChecks: State } = {
    state: 'running',
    botHead: null,
    botChecks: 'failed',
    fixChecks: 'passed',
  }
  const first: Array<string> = []
  const fixed: Array<string> = []
  const github: FakeService = makeFakeService({
    pushUrl: () => bare,
    headOf: () => at.botHead ?? tipOf(bare)(),
    checksFor: (_, sha) => {
      if (first.length === 0) first.push(sha)
      if (sha === FIXED_BY_BOT) return [{ ...failing, state: at.botChecks }]
      if (sha === first[0]) return [{ ...failing, state: at.state }]
      if (!fixed.includes(sha)) fixed.push(sha)
      return [{ ...failing, state: sha === fixed[0] ? at.fixChecks : 'passed' }]
    },
  })
  github.addRepository(['meridian', 'api'])
  return { github, at }
}

/**
 * Its task, once its checks failed and Althar ran them again, still running then as `at` holds them: what the test does
 * before they fail again is since they failed.
 */
const failedOnce = (projectId: string, at: { state: 'running' | 'failed' }) =>
  Effect.gen(function* () {
    const [running] = yield* until(cards(projectId), (all) => all[0]?.step === 'checks_running')
    const threadId = running?.threadId ?? ''
    at.state = 'failed'
    yield* until(notices(threadId), (said) => said.includes(AGAIN))
    at.state = 'running'
    return threadId
  })

/** Someone asks a bot on the pull request, as the person would, Claude unless `body` says; heard in the thread before what follows. */
const askClaude = (github: FakeService, threadId: string, body = '@claude the test fails, can you fix it?') =>
  Effect.gen(function* () {
    github.commentAs(1, 'dana', body)
    yield* until(arrivals(threadId), (all) => all.some((one) => one.kind === 'comment' && one.from === 'dana' && one.text === body))
  })

/** How often Althar sent a lead word that its checks failed, taken up by it or waiting for its next turn. */
const checksTold = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const [told] = yield* sql<{ count: number }>`SELECT count(*) AS count FROM observations WHERE kind = 'checks_sent'`
  return told?.count ?? 0
})

/** What the person says to the lead in the task's thread. */
const say = (threadId: string, body: string) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', { threadId, body }), threadId, body })
  })

describe('checks that fail while another agent is at work on the pull request', () => {
  it('reads who words ask as their host writes a mention: an agent Althar knows, or a bot that spoke', () => {
    const GITHUB_HOSTING = makeFakeService().hosting
    const coderabbit = { id: '1', login: 'coderabbitai[bot]', name: null, bot: true }
    const fixer = { id: '2', login: 'fixer-bot', name: 'Fixer', bot: true }
    const person = { id: '3', login: 'dana', name: 'Dana', bot: false }
    assert.deepStrictEqual(askedIn(GITHUB_HOSTING, '@claude fix the lint, please', []), { login: 'claude[bot]', name: 'Claude' })
    assert.deepStrictEqual(askedIn(GITHUB_HOSTING, 'Over to @copilot.', []), { login: 'Copilot', name: 'Copilot' })
    assert.deepStrictEqual(askedIn(GITHUB_HOSTING, '@coderabbitai review', [coderabbit]), {
      login: 'coderabbitai[bot]',
      name: 'CodeRabbit',
    })
    assert.deepStrictEqual(askedIn(GITHUB_HOSTING, '@fixer-bot go', [fixer]), { login: 'fixer-bot', name: 'Fixer' })
    // A person mentioned asks no agent, nor words that only quote a mention or name it in code.
    assert.isNull(askedIn(GITHUB_HOSTING, '@dana could you look?', [person]))
    assert.isNull(askedIn(GITHUB_HOSTING, '> @claude fix it\n\nNo need, I did.', []))
    assert.isNull(askedIn(GITHUB_HOSTING, 'Comment `@claude` to ask it.', []))
  })

  it('has a bot asked fix code where its host names it a coding agent, or it pushed to the pull request: never a reviewer', () => {
    const GITHUB_HOSTING = makeFakeService().hosting
    const claude = askedIn(GITHUB_HOSTING, '@claude fix the lint, please', [])
    const coderabbit = askedIn(GITHUB_HOSTING, '@coderabbitai review', [])
    const fixer = { login: 'fixer[bot]', name: 'fixer' }
    assert.isTrue(claude !== null && fixesCode(GITHUB_HOSTING, claude, []))
    assert.isTrue(coderabbit !== null && !fixesCode(GITHUB_HOSTING, coderabbit, []))
    assert.isFalse(fixesCode(GITHUB_HOSTING, fixer, []))
    assert.isTrue(fixesCode(GITHUB_HOSTING, fixer, ['Fixer[bot]']))
  })

  it.live('holds its lead back for a bot someone asked since they failed, and leaves it out once the bot’s fix passes', () => {
    const { working, bare } = hosted()
    const { github, at } = pullRequest(bare)
    const agent = script({ lead: [did] })
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const threadId = yield* failedOnce(projectId, at)
      yield* askClaude(github, threadId)
      at.state = 'failed'
      yield* until(notices(threadId), (said) => said.includes(WAITING))
      // Under way, as the checks are being fixed: not the person's, nor its lead's to start on.
      const [waiting] = yield* until(cards(projectId), (all) => all[0]?.change?.checks?.outcome === 'failed')
      assert.deepStrictEqual([waiting?.phase, waiting?.step], ['running', 'checks'])
      // Claude pushes its fix, and its checks pass: nothing is left for the lead to do.
      github.madeAs(FIXED_BY_BOT, 'claude[bot]', { bot: true })
      at.botChecks = 'passed'
      at.botHead = FIXED_BY_BOT
      yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0].change?.checks?.outcome === 'passed')
      played(agent)
      assert.lengthOf(toldLead(agent), 1)
      assert.lengthOf(
        (yield* notices(threadId)).filter((title) => title === WAITING),
        1,
      )
      assert.notInclude(yield* notices(threadId), WENT_AHEAD)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('holds its lead back where a bot pushed to the pull request since they failed, and its commit fails too', () => {
    const { working, bare } = hosted()
    const { github, at } = pullRequest(bare)
    const agent = script({ lead: [did] })
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const threadId = yield* failedOnce(projectId, at)
      // Claude pushes a commit of its own to it, asked by nobody on it: its checks fail as well.
      github.madeAs(FIXED_BY_BOT, 'claude[bot]', { bot: true })
      at.botHead = FIXED_BY_BOT
      yield* until(notices(threadId), (said) => said.includes(WAITING))
      const [waiting] = yield* cards(projectId)
      assert.deepStrictEqual([waiting?.phase, waiting?.change?.checks?.outcome], ['running', 'failed'])
      played(agent)
      assert.lengthOf(toldLead(agent), 1)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('tells its lead at once where nobody asked a bot since they failed, nor did one push to it', () => {
    const { working, bare } = hosted()
    const { github, at } = pullRequest(bare)
    const agent = script({ lead: [did, fixes] })
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [running] = yield* until(cards(projectId), (all) => all[0]?.step === 'checks_running')
      const threadId = running?.threadId ?? ''
      // Claude was asked while they ran, before they failed: that is no agent at work on a failure.
      yield* askClaude(github, threadId)
      at.state = 'failed'
      yield* until(notices(threadId), (said) => said.includes(AGAIN))
      at.state = 'running'
      // A bot's words mentioning a bot, after: a bot's tip asks nothing.
      github.commentAs(1, 'coderabbitai[bot]', 'Tips: comment `@coderabbitai help` or @coderabbitai review to ask me.', { bot: true })
      yield* until(arrivals(threadId), (all) => all.some((one) => one.kind === 'comment' && one.from === 'coderabbitai[bot]'))
      at.state = 'failed'
      yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0].change?.checks?.outcome === 'passed')
      played(agent)
      const [, failed] = toldLead(agent)
      assert.include(failed, 'Checks failed on PR #1')
      assert.notInclude(yield* notices(threadId), WAITING)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.effect('has its lead fix them once it waited, the thread saying so, where they still fail', () => {
    const { working, bare } = hosted()
    const { github, at } = pullRequest(bare)
    const agent = script({ lead: [did, fixes] })
    // A minute's wait, on the test's clock: every listening turn of a longer one would run as the clock moves through it.
    const wait = Duration.minutes(1)
    const waitingAMinute = 'Claude is at work on PR #1, so the lead waits up to a minute before fixing the checks.'
    return onTestClock(
      Effect.gen(function* () {
        yield* connect('github', HOST)
        const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
        const threadId = yield* failedOnce(projectId, at)
        yield* askClaude(github, threadId)
        at.state = 'failed'
        yield* until(notices(threadId), (said) => said.includes(waitingAMinute))
        assert.lengthOf(toldLead(agent), 1)
        // Claude pushed nothing that passes in all that time: the lead fixes them, and the thread says so.
        yield* TestClock.adjust(wait)
        yield* until(notices(threadId), (said) =>
          said.includes('The checks on PR #1 still fail after a minute waiting for Claude, so the lead is fixing them now.'),
        )
        yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0].change?.checks?.outcome === 'passed')
        played(agent)
        const [, failed] = toldLead(agent)
        assert.include(failed, 'Checks failed on PR #1')
        // What asked Claude, the lead reads with that turn: it was told it, not started for it.
        assert.include(failed, '@claude the test fails, can you fix it?')
      }).pipe(
        Effect.provide(
          Queries.layer.pipe(
            Layer.provideMerge(
              runtime(
                ':memory:',
                { script: agent },
                { connectors: fakeConnectors({ github }), listenEvery: Duration.millis(100), othersWait: wait },
              ),
            ),
          ),
        ),
      ),
    )
  })

  it.live('holds nothing for a review bot asked since they failed: its lead fixes them at once, and reads what asked it', () => {
    const { working, bare } = hosted()
    const { github, at } = pullRequest(bare)
    const agent = script({ lead: [did, fixes] })
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const threadId = yield* failedOnce(projectId, at)
      yield* askClaude(github, threadId, '@coderabbitai review')
      at.state = 'failed'
      yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0].change?.checks?.outcome === 'passed')
      played(agent)
      const [, failed] = toldLead(agent)
      assert.include(failed, 'Checks failed on PR #1')
      assert.include(failed, '@coderabbitai review')
      assert.notInclude((yield* notices(threadId)).join('\n'), 'is at work on PR #1')
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('holds its lead back for a bot asked that pushed to the pull request before, though its host names it no coding agent', () => {
    const { working, bare } = hosted()
    const { github, at } = pullRequest(bare)
    const agent = script({ lead: [did] })
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [running] = yield* until(cards(projectId), (all) => all[0]?.step === 'checks_running')
      const threadId = running?.threadId ?? ''
      // A bot of the team's own pushes to it, and its checks fail there; Althar runs them again.
      github.madeAs(FIXED_BY_BOT, 'fixer[bot]', { bot: true })
      at.botHead = FIXED_BY_BOT
      yield* until(notices(threadId), (said) => said.includes(AGAIN))
      at.botChecks = 'running'
      yield* askClaude(github, threadId, '@fixer the test fails, can you fix it?')
      at.botChecks = 'failed'
      yield* until(notices(threadId), (said) =>
        said.includes('fixer is at work on PR #1, so the lead waits up to 20 minutes before fixing the checks.'),
      )
      played(agent)
      assert.lengthOf(toldLead(agent), 1)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('tells its lead of its own fix failing where a bot was asked only once it had been told them', () => {
    const { working, bare } = hosted()
    const { github, at } = pullRequest(bare)
    const agent = script({ lead: [did, fixes, fixesAgain] })
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      at.fixChecks = 'running'
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const threadId = yield* failedOnce(projectId, at)
      at.state = 'failed'
      // Told at once, as nobody asked a bot: its lead pushes a fix, whose checks run a while.
      yield* until(
        Effect.sync(() => toldLead(agent)),
        (all) => all.length === 2,
      )
      // Claude asked while the lead is on them: what it reads with its next turn.
      yield* askClaude(github, threadId)
      at.fixChecks = 'failed'
      const [, , again] = yield* until(
        Effect.sync(() => toldLead(agent)),
        (all) => all.length === 3,
      )
      assert.include(again, 'Checks failed on PR #1')
      assert.include(again, '@claude the test fails, can you fix it?')
      assert.notInclude(yield* notices(threadId), WAITING)
      yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0].change?.checks?.outcome === 'passed')
      played(agent)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('has its lead take them as soon as the person speaks to it while it holds back', () => {
    const { working, bare } = hosted()
    const { github, at } = pullRequest(bare)
    // What the person said and that the checks failed come to it together, or one turn after the other, as the session
    // takes them: its first turn after commits a fix, and a second, where there is one, has nothing left to do. The fix is
    // done only once Althar told it: held for their push before, it is told nothing it has already mended.
    let goOn = () => {}
    const told = new Promise<void>((resolve) => (goOn = resolve))
    const [commits, ...pushes] = fixes
    const once: Turn = [commits as Turn[number], { call: 'push_to_pull_request', input: () => told.then(() => ({})) }, ...pushes.slice(1)]
    const agent = script({ lead: [did, once, [{ say: 'Fixed them already.' }]] })
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const threadId = yield* failedOnce(projectId, at)
      yield* askClaude(github, threadId)
      at.state = 'failed'
      yield* until(notices(threadId), (said) => said.includes(WAITING))
      // The person tells the lead to take them: it is told they failed, with no wait left, and fixes them. Its fix, made in
      // a turn the person started, waits for their push (ADR-072).
      yield* say(threadId, 'Go ahead and fix the checks yourself.')
      yield* until(checksTold, (count) => count === 1)
      goOn()
      yield* until(
        Effect.sync(() => toldLead(agent).slice(1).join('\n')),
        (said) => said.includes('Checks failed on PR #1'),
      )
      yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0].change?.unpushed === 1)
      const [, spoken, ...after] = toldLead(agent)
      assert.include(spoken, 'Go ahead and fix the checks yourself.')
      assert.include([spoken, ...after].join('\n'), 'Checks failed on PR #1')
      assert.notInclude(yield* notices(threadId), WENT_AHEAD)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })
})
