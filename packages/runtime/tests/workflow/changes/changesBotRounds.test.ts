import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { setPlansAndReviews } from '../../../src/policy/plansAndReviews'
import { Policies } from '../../../src/policy/policies'
import { Sessions } from '../../../src/sessions/sessions'
import { Instance } from '../../../src/store/instance/instance'
import { HOST, hosted, turns, until } from '../../support/support'

import { arrivals, ask, cards, connect, git, pushByHand, runtimeWith, tipOf } from '../../support/changesSupport'

/*
 * The rounds a trusted review bot takes (code-hosts § Review and triage bots): its findings take a round from the budget a
 * project's review has, out of them the new ones wait for the person, a finding the lead already took doesn't wake it
 * again, and every trusted bot's findings since the last push go to the lead in one turn.
 */

const BOTS = ['coderabbitai[bot]', 'copilot-pull-request-reviewer[bot]']
const PLAN = 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]'

/** A task whose pull request is open and whose lead is idle, on a fake host; what its lead was told by bots, counted by turn. */
const started = (github: FakeService, working: string) =>
  Effect.gen(function* () {
    yield* connect('github', HOST)
    const projectId = yield* ask(working, PLAN, { trustedBots: BOTS, ...pushByHand })
    const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0].change != null)
    const taskId = ready?.taskId ?? ''
    const threadId = ready?.threadId ?? ''
    const sessions = yield* Sessions
    const changes = yield* Changes
    yield* until(sessions.busy(threadId), (busy) => !busy)
    const botTurns = Effect.map(turns(threadId), (rows) =>
      rows.filter((row) => row.prompt?.includes('a review bot this project trusts') === true),
    )
    const botsHeld = Effect.map(cards(projectId), (all) => all.find((card) => card.taskId === taskId)?.botsHeld ?? null)
    /** The hold the card shows, once it does: the card is rebuilt after a turn ends, a beat behind the lead going idle. */
    const holdId = until(
      Effect.map(cards(projectId), (all) => all.find((card) => card.taskId === taskId)?.botHold ?? ''),
      (hold) => hold !== '',
    )
    const look = Effect.gen(function* () {
      yield* changes.refresh(taskId)
      yield* changes.refresh(taskId)
    })
    /** One look, then the lead idle again. */
    const settle = Effect.gen(function* () {
      yield* look
      yield* until(sessions.busy(threadId), (busy) => !busy)
    })
    const found = (bot: string, text: string, line = 1) => github.commentAs(1, bot, text, { bot: true, path: 'src/limit.ts', line })
    const sql = yield* SqlClient.SqlClient
    const roundsTaken = Effect.map(
      sql<{ n: number }>`SELECT count(*) AS n FROM observations WHERE subject_type = 'external_link' AND kind = 'bot_round'`,
      (rows) => rows[0]?.n ?? 0,
    )
    /** What the lead was told by bots, as messages: one turn can take several. */
    const botMessages = Effect.map(
      sql<{ n: number }>`SELECT count(*) AS n FROM observations WHERE subject_type = 'external_link' AND kind = 'bot_finding'`,
      (rows) => rows[0]?.n ?? 0,
    )
    /** A look, then what is read: asked again until it says what's waited for, as a look is skipped while another is under way. */
    const lookedAt = <A, R>(read: Effect.Effect<A, unknown, R>) => Effect.andThen(look, read)
    /** A push, and Althar has read it: a bot's comment that follows is on this head, not on one read a moment before. */
    const pushed = (push: () => string) =>
      Effect.gen(function* () {
        const tip = push()
        yield* until(
          lookedAt(
            Effect.map(
              sql<{
                head: string | null
              }>`SELECT json_extract(snapshot, '$.headSha') AS head FROM external_links WHERE task_id = ${taskId}`,
              (rows) => rows[0]?.head ?? null,
            ),
          ),
          (head) => head === tip,
        )
      })
    const idle = until(sessions.busy(threadId), (busy) => !busy)
    /** Its lead's agent stopped, as when it ended or the app restarted: the next message starts it again. */
    const stopped = Effect.andThen(sessions.stop(threadId), until(sessions.running(threadId), Option.isNone))
    return {
      projectId,
      stopped,
      changes,
      taskId,
      threadId,
      botTurns,
      botMessages,
      roundsTaken,
      pushed,
      botsHeld,
      holdId,
      look,
      lookedAt,
      settle,
      idle,
      found,
    }
  })

/** The lead's push the host reads: the branch's tip moves in the bare repository, as a push to a real host moves it. */
const pushTo = (bare: string) => {
  git(bare, 'config', 'user.name', 'Fake')
  git(bare, 'config', 'user.email', 'fake@althar.test')
  const tip = git(bare, 'rev-parse', 'althar/add-a-retry')
  const next = git(bare, 'commit-tree', `${tip}^{tree}`, '-p', tip, '-m', `fix ${Math.random()}`)
  git(bare, 'update-ref', 'refs/heads/althar/add-a-retry', next)
  return next
}

const withFake = <R>(body: (github: FakeService, working: string, push: () => string) => Effect.Effect<void, unknown, R>) => {
  const { working, bare } = hosted()
  const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare) })
  github.addRepository(['meridian', 'api'])
  git(working, 'config', 'user.name', 'Fake')
  git(working, 'config', 'user.email', 'fake@althar.test')
  return { github, run: body(github, working, () => pushTo(bare)) }
}

describe('the rounds a trusted review bot takes', () => {
  it.live('wakes the lead the budget’s number of times, then holds the rest in one Needs you line the person answers', () => {
    const { github, run } = withFake((fake, working, push) =>
      Effect.gen(function* () {
        const run = yield* started(fake, working)
        // A bot that finds something new after every push: three rounds, the budget's default.
        for (const round of [1, 2, 3]) {
          yield* run.pushed(push)
          run.found(BOTS[0] ?? '', `New finding ${round}.`, round)
          yield* run.settle
          yield* until(run.botTurns, (rows) => rows.length === round)
        }
        assert.isNull(yield* run.botsHeld)
        // The fourth is held: the lead isn't woken, and Needs you says so in one line.
        yield* run.pushed(push)
        run.found(BOTS[0] ?? '', 'New finding 4.', 4)
        const line = 'CodeRabbit has found more after 3 rounds. Let the lead take another, or leave them.'
        yield* until(run.lookedAt(run.botsHeld), (held) => held === line)
        run.found(BOTS[0] ?? '', 'New finding 5.', 5)
        yield* run.look
        assert.lengthOf(yield* run.botTurns, 3)
        yield* until(run.botsHeld, (held) => held === line)
        // The line is said once in the thread, however much more it finds.
        const sql = yield* SqlClient.SqlClient
        const said = yield* sql<{ n: number }>`
          SELECT count(*) AS n FROM thread_items WHERE thread_id = ${run.threadId} AND json_extract(content, '$.title') LIKE '%has found more after%'`
        assert.strictEqual(said[0]?.n, 1)
        // A message from the person is never counted or held.
        github.commentAs(1, 'lee', 'Please rename the retry.')
        yield* run.look
        yield* until(turns(run.threadId), (rows) => rows.some((row) => row.prompt?.includes('Please rename the retry.') === true))
        yield* run.idle
        assert.lengthOf(yield* run.botTurns, 3)
        // Let the lead take another: one turn with everything held, and the line is gone.
        const hold = yield* run.holdId
        // An answer to a hold that isn't the one shown is refused, whatever it would have done.
        const refusedAnswer = yield* Effect.flip(run.changes.answerBotHold(run.taskId, `${hold}x`, 'leave'))
        assert.isDefined(refusedAnswer)
        yield* until(run.botsHeld, (held) => held === line)
        yield* run.changes.answerBotHold(run.taskId, hold, 'again')
        const again = yield* until(run.botTurns, (rows) => rows.length === 4)
        const prompt = again[3]?.prompt ?? ''
        assert.include(prompt, 'New finding 4.')
        assert.include(prompt, 'New finding 5.')
        yield* until(run.botsHeld, (held) => held === null)
        // One more round was granted, not the rounds over: the next new finding is held again.
        yield* run.idle
        yield* run.pushed(push)
        run.found(BOTS[0] ?? '', 'New finding 6.', 6)
        yield* until(run.lookedAt(run.botsHeld), (held) => held === line.replace('3 rounds', '4 rounds'))
        assert.lengthOf(yield* run.botTurns, 4)
        // Leave them: nothing is sent, the line goes, and saying it again doesn't bring it back.
        yield* run.changes.answerBotHold(run.taskId, yield* run.holdId, 'leave')
        yield* until(run.botsHeld, (held) => held === null)
        run.found(BOTS[0] ?? '', 'New finding 6.', 6)
        yield* run.look
        assert.isNull(yield* run.botsHeld)
        assert.lengthOf(yield* run.botTurns, 4)
      }),
    )
    return run.pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('doesn’t wake the lead for a finding it already took, however the bot reposts it', () => {
    const { github, run } = withFake((fake, working, push) =>
      Effect.gen(function* () {
        const run = yield* started(fake, working)
        const bot = BOTS[0] ?? ''
        run.found(bot, 'Cap the retries.', 14)
        yield* run.settle
        yield* until(run.botTurns, (rows) => rows.length === 1)
        // The lead set it aside. The bot deletes it and posts it again, word for word, with another id and only its spacing changed.
        run.found(bot, 'Cap  the retries.\n', 14)
        yield* run.look
        // The thread keeps it, folded.
        const threadId = run.threadId
        const heard = yield* until(arrivals(threadId), (all) => all.filter((arrival) => arrival['from'] === bot).length === 2)
        const [first, repeat] = heard.filter((arrival) => arrival['from'] === bot)
        assert.isUndefined((first?.['bot'] as { delivery?: string } | undefined)?.delivery)
        assert.strictEqual((repeat?.['bot'] as { delivery?: string } | undefined)?.delivery, 'repeat')
        assert.lengthOf(yield* run.botTurns, 1)
        // The same words a few lines down, as the file shifted, are the same finding; other words are a new one.
        run.found(bot, 'Cap the retries.', 18)
        yield* run.look
        assert.lengthOf(yield* run.botTurns, 1)
        run.found(bot, 'Cap the retries at five.', 18)
        yield* run.settle
        yield* until(run.botTurns, (rows) => rows.length === 2)
      }),
    )
    return run.pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('tells the lead what two trusted bots found since the last push in one turn', () => {
    const { github, run } = withFake((fake, working, push) =>
      Effect.gen(function* () {
        const run = yield* started(fake, working)
        run.found(BOTS[0] ?? '', 'The retry has no cap.', 3)
        run.found(BOTS[1] ?? '', 'The delay is never reset.', 9)
        yield* run.settle
        const told = yield* until(run.botTurns, (rows) => rows.length >= 1)
        assert.lengthOf(told, 1)
        const prompt = told[0]?.prompt ?? ''
        assert.include(prompt, 'From CodeRabbit')
        assert.include(prompt, 'From Copilot')
        assert.include(prompt, 'The retry has no cap.')
        assert.include(prompt, 'The delay is never reset.')
        // The two took one round between them: two more rounds are left before the budget.
        for (const round of [2, 3]) {
          yield* run.pushed(push)
          run.found(BOTS[round % 2] ?? '', `More ${round}.`, round)
          yield* run.settle
          yield* until(run.botTurns, (rows) => rows.length === round)
        }
        yield* run.pushed(push)
        run.found(BOTS[0] ?? '', 'More 4.', 4)
        yield* until(run.lookedAt(run.botsHeld), (held) => held !== null)
      }),
    )
    return run.pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('spends one round on a push when its two bots comment a look apart', () => {
    const { github, run } = withFake((fake, working, push) =>
      Effect.gen(function* () {
        const run = yield* started(fake, working)
        for (const round of [1, 2, 3]) {
          yield* run.pushed(push)
          run.found(BOTS[0] ?? '', `Round ${round}, first.`, round)
          yield* until(run.lookedAt(run.roundsTaken), (n) => n === round)
          yield* run.idle
          // The second bot comments on the same push, after Althar looked and told the lead.
          run.found(BOTS[1] ?? '', `Round ${round}, second.`, round + 10)
          // Both told the lead, in all, and the two together took one round of the push.
          yield* until(run.lookedAt(run.botMessages), (n) => n === round * 2)
          yield* run.idle
          assert.strictEqual(yield* run.roundsTaken, round)
        }
        // Three pushes took three rounds, not six: the fourth push still has none held until its own findings are the fourth round's.
        assert.isNull(yield* run.botsHeld)
        yield* run.pushed(push)
        run.found(BOTS[0] ?? '', 'Round 4.', 4)
        yield* until(run.lookedAt(run.botsHeld), (held) => held !== null)
      }),
    )
    return run.pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('keeps what waits where the lead couldn’t take it, and sends it once on the next answer', () => {
    const { github, run } = withFake((fake, working, push) =>
      Effect.gen(function* () {
        const run = yield* started(fake, working)
        for (const round of [1, 2, 3]) {
          yield* run.pushed(push)
          run.found(BOTS[0] ?? '', `New finding ${round}.`, round)
          yield* run.settle
          yield* until(run.botTurns, (rows) => rows.length === round)
        }
        yield* run.pushed(push)
        run.found(BOTS[0] ?? '', 'New finding 4.', 4)
        yield* until(run.lookedAt(run.botsHeld), (held) => held !== null)
        const hold = yield* run.holdId
        // Its lead can't take a message now: the answer is refused, and nothing is recorded as sent.
        const sql = yield* SqlClient.SqlClient
        yield* sql`UPDATE tasks SET state = 'abandoned' WHERE id = ${run.taskId}`
        yield* Effect.flip(run.changes.answerBotHold(run.taskId, hold, 'again'))
        assert.strictEqual(yield* run.roundsTaken, 3)
        assert.lengthOf(yield* run.botTurns, 3)
        yield* sql`UPDATE tasks SET state = 'open' WHERE id = ${run.taskId}`
        assert.strictEqual(yield* run.holdId, hold)
        // The same answer again: one batch to the lead, one round charged.
        yield* run.changes.answerBotHold(run.taskId, hold, 'again')
        const sent = yield* until(run.botTurns, (rows) => rows.length === 4)
        assert.include(sent[3]?.prompt ?? '', 'New finding 4.')
        yield* until(run.botsHeld, (held) => held === null)
        assert.strictEqual(yield* run.roundsTaken, 4)
        // And answered, it can't be answered twice.
        yield* run.idle
        yield* Effect.flip(run.changes.answerBotHold(run.taskId, hold, 'again'))
        assert.lengthOf(yield* run.botTurns, 4)
      }),
    )
    return run.pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('sends the same message when its lead queued it but couldn’t start, and counts the round once it has it', () => {
    const { github, run } = withFake((fake, working, push) =>
      Effect.gen(function* () {
        const run = yield* started(fake, working)
        for (const round of [1, 2, 3]) {
          yield* run.pushed(push)
          run.found(BOTS[0] ?? '', `New finding ${round}.`, round)
          yield* run.settle
          yield* until(run.botTurns, (rows) => rows.length === round)
        }
        yield* run.pushed(push)
        run.found(BOTS[0] ?? '', 'New finding 4.', 4)
        yield* until(run.lookedAt(run.botsHeld), (held) => held !== null)
        const hold = yield* run.holdId
        const sql = yield* SqlClient.SqlClient
        const queued = Effect.map(
          sql<{ n: number }>`SELECT count(*) AS n FROM user_inputs WHERE thread_id = ${run.threadId} AND body LIKE '%New finding 4.%'`,
          (rows) => rows[0]?.n ?? 0,
        )
        // Its lead can't start: the message is queued, the answer fails, and nothing is counted.
        yield* run.stopped
        yield* sql`UPDATE provider_sessions SET agent_id = 'missing' WHERE thread_id = ${run.threadId}`
        assert.isTrue(Exit.isFailure(yield* Effect.exit(run.changes.answerBotHold(run.taskId, hold, 'again'))))
        assert.strictEqual(yield* queued, 1)
        assert.strictEqual(yield* run.roundsTaken, 3)
        // It can start again: the answer is the same message, never a second copy beside it.
        yield* sql`UPDATE provider_sessions SET agent_id = 'claude-code' WHERE thread_id = ${run.threadId}`
        yield* run.changes.answerBotHold(run.taskId, hold, 'again')
        yield* until(run.botTurns, (rows) => rows.length === 4)
        assert.strictEqual(yield* queued, 1)
        assert.strictEqual(yield* run.roundsTaken, 4)
      }),
    )
    return run.pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('holds what a lead couldn’t be told, uncharged, rather than losing it, and tells it once when it can', () => {
    const { github, run } = withFake((fake, working, push) =>
      Effect.gen(function* () {
        const run = yield* started(fake, working)
        const sql = yield* SqlClient.SqlClient
        yield* run.pushed(push)
        // Its lead can't start, with a round still to spare: what the bot found waits, uncharged.
        yield* run.stopped
        yield* sql`UPDATE provider_sessions SET agent_id = 'missing' WHERE thread_id = ${run.threadId}`
        run.found(BOTS[0] ?? '', 'Cap the retries.', 3)
        yield* until(run.lookedAt(run.botsHeld), (held) => held !== null)
        assert.strictEqual(yield* run.roundsTaken, 0)
        // Said again, word for word, it is the same finding: held, never lost nor sent twice.
        run.found(BOTS[0] ?? '', 'Cap the retries.', 3)
        yield* run.look
        yield* sql`UPDATE provider_sessions SET agent_id = 'claude-code' WHERE thread_id = ${run.threadId}`
        yield* run.changes.answerBotHold(run.taskId, yield* run.holdId, 'again')
        const [sent] = yield* until(run.botTurns, (rows) => rows.length === 1)
        assert.include(sent?.prompt ?? '', 'Cap the retries.')
        yield* until(run.botsHeld, (held) => held === null)
        assert.strictEqual(yield* run.roundsTaken, 1)
        const [queued] = yield* sql<{ n: number }>`
          SELECT count(*) AS n FROM user_inputs WHERE thread_id = ${run.threadId} AND body LIKE '%Cap the retries.%'`
        assert.strictEqual(queued?.n, 1)
      }),
    )
    return run.pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('sends nothing of a bot the project stopped trusting while its findings waited', () => {
    const { github, run } = withFake((fake, working, push) =>
      Effect.gen(function* () {
        const run = yield* started(fake, working)
        for (const round of [1, 2, 3]) {
          yield* run.pushed(push)
          run.found(BOTS[0] ?? '', `New finding ${round}.`, round)
          yield* run.settle
          yield* until(run.botTurns, (rows) => rows.length === round)
        }
        yield* run.pushed(push)
        run.found(BOTS[0] ?? '', 'New finding 4.', 4)
        yield* until(run.lookedAt(run.botsHeld), (held) => held !== null)
        const hold = yield* run.holdId
        // The person turns the bot off in Project Settings: what it left is no hold now, and the old answer is refused.
        const instance = yield* Instance
        yield* (yield* Policies).set(run.projectId, { trustedBots: [BOTS[1] ?? ''] }, instance.personId)
        yield* until(run.botsHeld, (held) => held === null)
        yield* Effect.flip(run.changes.answerBotHold(run.taskId, hold, 'again'))
        yield* run.look
        assert.lengthOf(yield* run.botTurns, 3)
      }),
    )
    return run.pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('shows what waits for the person while its lead has stopped', () => {
    const { github, run } = withFake((fake, working, push) =>
      Effect.gen(function* () {
        const run = yield* started(fake, working)
        for (const round of [1, 2, 3]) {
          yield* run.pushed(push)
          run.found(BOTS[0] ?? '', `New finding ${round}.`, round)
          yield* run.settle
          yield* until(run.botTurns, (rows) => rows.length === round)
        }
        yield* run.pushed(push)
        run.found(BOTS[0] ?? '', 'New finding 4.', 4)
        yield* until(run.lookedAt(run.botsHeld), (held) => held !== null)
        // Its lead stops, as after a failed run: the hold is on its card still, to answer from Needs you.
        const sql = yield* SqlClient.SqlClient
        yield* sql`UPDATE runs SET state = 'failed' WHERE task_id = ${run.taskId}`
        const stopped = yield* until(cards(run.projectId), (all) => all.find((card) => card.taskId === run.taskId)?.phase === 'stopped')
        assert.isNotNull(stopped.find((card) => card.taskId === run.taskId)?.botsHeld ?? null)
      }),
    )
    return run.pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('keeps gathering what waits for the person, whatever the budget says now', () => {
    const { github, run } = withFake((fake, working, push) =>
      Effect.gen(function* () {
        const run = yield* started(fake, working)
        for (const round of [1, 2, 3]) {
          yield* run.pushed(push)
          run.found(BOTS[0] ?? '', `New finding ${round}.`, round)
          yield* run.settle
          yield* until(run.botTurns, (rows) => rows.length === round)
        }
        yield* run.pushed(push)
        run.found(BOTS[0] ?? '', 'New finding 4.', 4)
        yield* until(run.lookedAt(run.botsHeld), (held) => held !== null)
        // The project's review now allows a fourth round: what waits still waits for the person's answer.
        yield* setPlansAndReviews({ rounds: 5 })
        yield* run.pushed(push)
        run.found(BOTS[0] ?? '', 'New finding 5.', 5)
        yield* run.look
        assert.lengthOf(yield* run.botTurns, 3)
        assert.strictEqual(yield* run.roundsTaken, 3)
        // The card is drawn again on each push and is a beat without its line while it is: waited for, not read once.
        yield* until(run.botsHeld, (held) => held !== null)
      }),
    )
    return run.pipe(Effect.provide(runtimeWith({ github })))
  })
})
