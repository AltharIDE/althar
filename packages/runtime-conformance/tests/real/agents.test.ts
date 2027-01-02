import { mkdtempSync, realpathSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type AgentId, agents, signInStatus } from '@althar/provider-adapters'
import { afterAll, assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { MADE, under } from '../../scenarios/finishing'
import { accepted, compare, reference, report, run, type Scenario, underTest, within } from '../../src/index'

/*
 * Each runtime with the person's real agents, signed in to nothing: which it finds, what it reads of each, what they say
 * they offer, and how a lead on one is refused for want of a sign-in. Claude Code comes with the packages and may find a
 * sign-in of the computer's own, so nothing is asked of it. Those to lead are named, as they are on the PATH:
 * ALTHAR_AGENTS=codex,grok, and one is led only where its own
 * status says it is signed out: it may find a sign-in outside a home, a keychain's or a computer's own. Run it with no network, as `unshare -rn` gives, and no one's account can be asked anything.
 */

const led = (process.env.ALTHAR_AGENTS ?? 'codex').split(',')

// Each is asked where it stands as it will be led: in a home of its own, with no variable of the person's.
const home = realpathSync(mkdtempSync(join(tmpdir(), 'althar-real-')))
for (const name of Object.keys(process.env)) if (!/^(PATH|TMPDIR|LANG|NODE|VITEST.*|ALTHAR_.*)$/.test(name)) delete process.env[name]
process.env.HOME = home
afterAll(() => rmSync(home, { recursive: true, force: true, maxRetries: 3 }))

const isAgent = (id: string): id is AgentId => Object.hasOwn(agents, id)

/** All but the disk, where each agent keeps logs, locks and dates of its own. */
const compared = ['answers', 'feed', 'agents', 'database'] as const

const offers: Scenario = {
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
}

const leads = (agentId: string): Scenario => ({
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
})

/**
 * Why no task is led by it here: it doesn't say it is signed out, or another the runtimes may turn to for a word, as for a
 * title, says it is signed in. None where one may be.
 */
const notLed = (agentId: string) =>
  Effect.gen(function* () {
    if (!isAgent(agentId)) return `there is no agent ${agentId}`
    const its = yield* signInStatus(agents[agentId])
    if (its !== 'signed_out') return `${agentId} doesn’t say it is signed out (${its})`
    for (const id of Object.keys(agents).filter(isAgent)) {
      if (id === 'copilot-direct') continue
      const other = yield* signInStatus(agents[id])
      // Claude Code comes with the packages, so it is always there to turn to: it must say so itself.
      if (other === 'signed_in' || (id === 'claude-code' && other !== 'signed_out')) return `${id} may be signed in here (${other})`
    }
    return null
  })

/**
 * What the record alone has otherwise of a start that is refused. The Rust runtime says which process it is once it runs, and the
 * TypeScript one once its session is open, so a refused one has no number there; and the TypeScript one keeps why with where in its
 * own code it was, the same words otherwise. What the person is told is compared in the answers.
 */
const asRecorded = ({ at }: { readonly at: string }) =>
  /^database › processes › \S+ › (pid|process_group_id|os_started_at|environment_digest)$/.test(at) ||
  /^database › record_events › \d+ › payload\.reason$/.test(at)

const same = (scenario: Scenario) =>
  Effect.gen(function* () {
    const one = yield* run(scenario, reference())
    const other = yield* run(scenario, underTest())
    const differences = within(scenario, compare(scenario.name, one, other, accepted(), true))
    const told = differences.filter((difference) => !asRecorded(difference))
    assert.strictEqual(report(scenario.name, one, other, told), '')
  })

describe('the real agents, by both runtimes', () => {
  it.live(offers.name, () => same(offers))
  for (const agentId of led)
    it.live(leads(agentId).name, (test) =>
      Effect.gen(function* () {
        const why = yield* notLed(agentId)
        if (why !== null) return test.skip(why)
        yield* same(leads(agentId))
      }),
    )
})
