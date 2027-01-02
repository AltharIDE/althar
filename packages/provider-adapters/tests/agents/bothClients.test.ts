import { mkdtempSync, realpathSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterAll, assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import type { SessionEvent } from '../../src/connection/events'
import { adapterNode } from '../../src/processes/process'
import { locate } from '../../src/programs/installs'
import { type AgentId, agents } from '../../src/registry/registry'
import { signInStatus } from '../../src/signIn/signIn'
import { type Heard, type HeardCase, heardOf } from '../vectors/heardCases'
import { heardByRust, program } from '../vectors/rustClient'

/*
 * Each real agent there is here, signed in to nothing, started by the Rust client and the TypeScript one alike: what it
 * says of itself, what it offers as a session opens, and how it refuses a turn. Its home is a new one, and no variable of
 * the person's reaches it. An agent may still find a sign-in outside both, a keychain's or a computer's own, so one is given
 * a turn only where it says itself that it is signed out: no one's account is ever asked anything. By hand: `bun run
 * test:agents`, with ALTHAR_RUST_AGENT_CLIENT (`cargo build -p althar-agents --example heard`) and the agents on the PATH;
 * with no network, as `unshare -rn` gives, neither can it be.
 */

const home = realpathSync(mkdtempSync(join(tmpdir(), 'althar-both-')))
for (const name of Object.keys(process.env))
  if (!/^(PATH|TMPDIR|LANG|NODE|VITEST.*|ALTHAR_RUST_AGENT_CLIENT)$/.test(name)) delete process.env[name]
process.env.HOME = home
// An agent may unpack hundreds of megabytes there.
afterAll(() => rmSync(home, { recursive: true, force: true, maxRetries: 3 }))

/** What it offers, said whenever it has read it: in a turn or before one, and once or twice. */
const OFFERED = new Set(['CommandsSeen', 'OptionsChanged'])

/**
 * What was heard, without what is the run's own: its folders, its ids, its times, and when it says what it offers, which one
 * given no turn may be closed before it has.
 */
const plain = (heard: Heard, prompted: boolean) => {
  const offered = new Set<string>()
  const rest = (events: ReadonlyArray<SessionEvent>) =>
    events.filter((event) => {
      if (OFFERED.has(event._tag)) offered.add(JSON.stringify(event))
      return !OFFERED.has(event._tag)
    })
  const steps = heard.steps.map((step) => {
    const { events } = step as { readonly events?: ReadonlyArray<SessionEvent> }
    return events === undefined ? step : { ...(step as object), events: rest(events) }
  })
  return JSON.parse(
    JSON.stringify({ ...heard, steps, between: rest(heard.between), offered: prompted ? [...offered].toSorted() : [] })
      .replaceAll(home, '<home>')
      .replaceAll(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, '<id>')
      .replaceAll(/ses_[A-Za-z0-9]+/g, '<id>')
      .replaceAll(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, '<time>'),
  ) as unknown
}

describe.skipIf(program === undefined)('a real agent signed in to nothing, by the Rust client and the TypeScript one', () => {
  for (const id of Object.keys(agents) as ReadonlyArray<AgentId>) {
    // Althar's own is no program to start.
    if (id === 'copilot-direct') continue
    const agent = agents[id]
    const launch = agent.launch(adapterNode())
    // What a package carries is always here.
    const command = agent.source === 'bundled' ? launch.command : locate(launch.command, { bundled: null, kept: null })?.command
    const { mode, held = {} }: { readonly mode?: string; readonly held?: Readonly<Record<string, string>> } = agent.options
    it.live.skipIf(command === undefined)(`hear the same: ${agent.name}`, () =>
      Effect.gen(function* () {
        const signedOut = (yield* signInStatus(agent)) === 'signed_out'
        const one: HeardCase = {
          name: agent.name,
          agent: {},
          started: { command: command ?? launch.command, args: launch.args ?? [], env: launch.env ?? {} },
          permissions: agent.permissions,
          session: {
            cwd: home,
            mode: agent.modes.ask,
            ...(mode === undefined ? {} : { modeOptionId: mode }),
            ...(agent.sessionMeta === undefined ? {} : { meta: agent.sessionMeta('lead') }),
            held,
          },
          decide: { decision: 'reject' },
          steps: [
            { do: 'setOption', id: 'model', value: 'no-such-model' },
            // Every option it has is the answer.
            ...(mode === undefined || agent.modes.ask === null ? [] : [{ do: 'setOption', id: mode, value: agent.modes.ask } as const]),
            ...(signedOut ? [{ do: 'prompt', text: 'Say hi.' } as const, { do: 'prompt', text: 'Again.' } as const] : []),
          ],
        }
        const typescript = plain(yield* heardOf(one), signedOut)
        const rust = plain((yield* heardByRust(one)) as Heard, signedOut)
        assert.deepStrictEqual(rust, typescript)
      }),
    )
  }
})
