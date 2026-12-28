import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'

import { agents, type AgentDefinition } from '@althar/provider-adapters'
import { codexLikeMeanings, FAKE_SCRIPT, fakeAgent, fileHolds, fileScript } from '@althar/provider-adapters/testing'
import { type AgentEntry, Agents } from '@althar/runtime'
import { Layer } from 'effect'

/*
 * The scripted fake agent under the registry's ids and names, in the
 * runtime's own process, for the end-to-end tests. What the person says
 * picks what it does: `hello`, `think`, `tool`, `updates`, and so on
 * (provider-adapters' FakeAgent). Loaded only when ALTHAR_FAKE_AGENTS is
 * set, in a build with the test hooks.
 */

/** Agents whose sign-in can't be checked, as where their status command isn't there: ALTHAR_FAKE_UNCHECKED lists them. */
const unchecked = new Set((process.env.ALTHAR_FAKE_UNCHECKED ?? '').split(',').filter((agentId) => agentId !== ''))

/** Agents whose sign-in reads as signed out, as where no one signed in: ALTHAR_FAKE_SIGNED_OUT lists them. */
const signedOut = new Set((process.env.ALTHAR_FAKE_SIGNED_OUT ?? '').split(',').filter((agentId) => agentId !== ''))

/**
 * The fake agents' connection, where ALTHAR_FAKE_CONNECTION names a file:
 * what it says as each prompt starts, `offline`, `server` or `waits`, ends
 * the prompt as the real agents' did when theirs was down (ADR-060); empty
 * or missing, it is up. Their service is at ALTHAR_FAKE_SERVICE where that
 * is set, a test's own server, so whether it answers is the test's; else
 * they have none, and only whether the computer is online counts.
 */
const connectionFile = process.env.ALTHAR_FAKE_CONNECTION
const connection =
  connectionFile === undefined
    ? undefined
    : () => {
        try {
          const said = readFileSync(connectionFile, 'utf8').trim()
          return said === 'offline' || said === 'server' || said === 'waits' || said === 'lost' ? said : undefined
        } catch {
          return undefined
        }
      }
const serviceUrl = process.env.ALTHAR_FAKE_SERVICE

// Its commands run in no sandbox, as a scripted agent starts none: what the real one's holds on a Mac still meets the rules.
const definition = ({ service, holds: _holds, ...real }: AgentDefinition): AgentDefinition => ({
  ...real,
  ...(service === undefined || serviceUrl === undefined ? {} : { service: { name: service.name, url: serviceUrl } }),
  modes: { ask: 'ask', readOnly: 'read-only', reader: 'read-only' },
  options: { mode: 'mode', model: 'model', effort: 'effort' },
  signIn: {
    status: () => {
      if (unchecked.has(real.id)) throw new Error(`${real.name}’s status command isn’t there`)
      return process.platform === 'win32' ? { command: 'cmd', args: ['/c', 'exit 0'] } : { command: 'true', args: [] }
    },
    read: () => !signedOut.has(real.id),
    paidBy: () => 'plan',
    login: real.signIn.login,
  },
  // Its usual folder is the test's, so nothing of the person's is read or linked.
  home: {
    variable: 'ALTHAR_FAKE_HOME',
    usual: () => join(process.env.ALTHAR_PROFILE ?? tmpdir(), 'fake-homes', real.id),
    shared: () => [],
  },
  permissions: codexLikeMeanings,
  permissionJudge: { sessionMeta: { fake: { tools: [] } } },
})

/**
 * Agents out of usage: ALTHAR_FAKE_OUT lists them, each with the seconds
 * from launch until it is back (`claude-code:3600`), or without, out for good
 * and saying no reset time. One account alone is named by its folder's name,
 * or `usual` for the agent's usual folder: `codex@usual:3600`.
 */
const out = new Map(
  (process.env.ALTHAR_FAKE_OUT ?? '')
    .split(',')
    .filter((entry) => entry !== '')
    .map((entry) => {
      const [agentId = '', seconds] = entry.split(':')
      return [agentId, seconds === undefined ? {} : { until: Date.now() + Number(seconds) * 1000 }] as const
    }),
)

/** How long each fake agent takes to start a session, in milliseconds, where ALTHAR_FAKE_SLOW_START says: for what shows meanwhile. */
const slowStart = process.env.ALTHAR_FAKE_SLOW_START === undefined ? undefined : Number(process.env.ALTHAR_FAKE_SLOW_START)
// A test can make subsequent starts fail after it has prepared a task.
const failStart = process.env.ALTHAR_FAKE_FAIL_START

/** A spec releases each named marker by writing its file, after it has asserted the waiting state. */
const held = process.env.ALTHAR_FAKE_AGENT_HELD
const heldMarkers = held === undefined ? undefined : fileHolds(JSON.parse(held) as Readonly<Record<string, string>>)

/** A spec gives the agents' next turns by writing them to this file, as a script (`fileScript`). */
const turnsFile = process.env.ALTHAR_FAKE_AGENT_SCRIPT
const turns = turnsFile === undefined ? undefined : fileScript(turnsFile)

/**
 * The fake agents as processes, for a harness that serves their script on the socket ALTHAR_FAKE_SCRIPT names, each
 * started as a real agent is, its environment put together so (`Agents.fromRegistry`). ALTHAR_FAKE_AGENT is their
 * program (provider-adapters' fakeAgentMain.ts, bundled), and what they commit is dated as the harness dates it.
 */
const program = process.env.ALTHAR_FAKE_AGENT
const apart =
  program === undefined || process.env[FAKE_SCRIPT] === undefined
    ? undefined
    : Agents.fromRegistry(
        undefined,
        undefined,
        undefined,
        [agents['claude-code'], agents.codex].map((real) => ({
          ...definition(real),
          launch: (node: string) => ({
            command: node,
            args: [program],
            inheritEnv: [FAKE_SCRIPT, 'GIT_AUTHOR_DATE', 'GIT_COMMITTER_DATE'],
          }),
        })),
      )

/**
 * Every other agent the registry has, as it is, where ALTHAR_FAKE_EVERY_AGENT
 * is set: for what the window shows with all of them. None is started; where
 * its command isn't on this computer, it shows as not there, to download or
 * install.
 */
const others = (): ReadonlyArray<AgentEntry> =>
  process.env.ALTHAR_FAKE_EVERY_AGENT !== '1'
    ? []
    : Object.values(agents)
        .filter((real) => real.id !== 'claude-code' && real.id !== 'codex')
        .map((real) => ({
          definition: real,
          transport: (cwd: string) => ({ _tag: 'Process' as const, spec: { command: 'althar-e2e-not-started', args: [] }, cwd }),
        }))

export const fakeAgents = Layer.succeed(
  Agents,
  apart ??
    Agents.from([
      ...[agents['claude-code'], agents.codex].map((real) => {
        const limited = out.get(real.id)
        return {
          definition: definition(real),
          transport: (_cwd: string, env: Readonly<Record<string, string>> = {}) => {
            const home = env.ALTHAR_FAKE_HOME
            const own = out.get(`${real.id}@${home === undefined ? 'usual' : basename(home)}`) ?? limited
            return {
              _tag: 'InProcess' as const,
              agent: fakeAgent({
                ...(heldMarkers === undefined ? {} : { holds: heldMarkers }),
                ...(turns === undefined ? {} : { script: turns }),
                ...(own === undefined ? {} : { outOfUsage: own }),
                ...(slowStart === undefined ? {} : { slowStart }),
                ...(failStart === undefined
                  ? {}
                  : {
                      beforeNewSession: async () => {
                        if (existsSync(failStart)) throw new Error('Fake agent could not start')
                      },
                    }),
                ...(connection === undefined ? {} : { connection }),
                ...(connectionFile === undefined
                  ? {}
                  : {
                      closed: () => {
                        if (connection?.() === 'lost') writeFileSync(`${connectionFile}.closed`, '')
                      },
                    }),
              }),
            }
          },
        }
      }),
      ...others(),
    ]),
)
