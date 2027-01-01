import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { MADE, under } from '../../scenarios/finishing'
import { accepted, compare, reference, report, run, type Scenario, underTest, within } from '../../src/index'

/*
 * Each runtime with the person's real agents, signed in to nothing: which it finds, what it reads of each, what they say
 * they offer, and how a lead on one is refused for want of a sign-in. Claude Code comes with the packages and may find a
 * sign-in of the computer's own, so nothing is asked of it. Those to lead are named, as they are on the PATH:
 * ALTHAR_AGENTS=codex,grok. Run it with no network, as `unshare -rn` gives, and no one's account can be asked anything.
 */

const led = (process.env.ALTHAR_AGENTS ?? 'codex').split(',')

/** All but the disk, where each agent keeps logs, locks and dates of its own. */
const compared = ['answers', 'feed', 'agents', 'database'] as const

const scenarios: ReadonlyArray<Scenario> = [
  {
    name: 'the agents found, and what each offers',
    seed: 'opened',
    realAgents: true,
    compared,
    steps: [
      { call: 'Status', with: { recheck: true } },
      { call: 'GetModels', with: {} },
      { call: 'GetModels', with: {} },
      { call: 'GetPlanUsage', with: { refresh: true } },
      { call: 'Status', with: {} },
    ],
  },
  ...led.map((agentId): Scenario => ({
    name: `a task led by ${agentId}, which has no sign-in`,
    seed: 'opened',
    realAgents: true,
    compared,
    folders: MADE,
    steps: [
      ...under([]).slice(0, 2),
      {
        call: 'StartTask',
        with: {
          projectId: '$project.id',
          title: 'Say hi',
          steps: [{ key: 'implement', agentId, model: null, skipped: false }],
          chat: true,
        },
        keep: 'task',
      },
      { call: 'Send', with: { threadId: '$task.threadId', body: 'Say hi.', disposition: 'after_current' } },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      { call: 'GetHome', with: {} },
      { call: 'Status', with: {} },
      { app: 'told' },
    ],
  })),
]

/**
 * What the record alone has otherwise of a start that is refused. The Rust runtime says which process it is once it runs, and the
 * TypeScript one once its session is open, so a refused one has no number there; and the TypeScript one keeps why with where in its
 * own code it was, the same words otherwise. What the person is told is compared in the answers.
 */
const asRecorded = ({ at }: { readonly at: string }) =>
  /^database › processes › \S+ › (pid|process_group_id|os_started_at|environment_digest)$/.test(at) ||
  /^database › record_events › \d+ › payload\.reason$/.test(at)

describe('the real agents, by both runtimes', () => {
  for (const scenario of scenarios)
    it.live(scenario.name, () =>
      Effect.gen(function* () {
        const one = yield* run(scenario, reference())
        const other = yield* run(scenario, underTest())
        const differences = within(scenario, compare(scenario.name, one, other, accepted(), true))
        assert.strictEqual(
          report(
            scenario.name,
            one,
            other,
            differences.filter((difference) => !asRecorded(difference)),
          ),
          '',
        )
      }),
    )
})
