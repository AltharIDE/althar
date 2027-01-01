import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { basename } from 'node:path'

import { type FakeAgentOptions, keptIn } from './fakeAgent'
import { fileHolds } from './fileHolds'
import { fileScript } from './fileScript'

/*
 * What an end-to-end test has the app's fake agents do, from the settings it starts the app with. One reading of them,
 * whether they live in the runtime's own process (apps/desktop's fakeAgents.ts) or are each a process the runtime starts
 * (fakeAgentMain.ts), which is told besides which agent it is, when the app was launched and where they keep what outlasts one.
 */

/** Which agent a process of its own is, by its id. */
const FAKE_ID = 'ALTHAR_FAKE_ID'
/** When the runtime that started it was launched, in milliseconds, which how long an agent is out of usage counts from. */
const FAKE_LAUNCHED = 'ALTHAR_FAKE_LAUNCHED'
/** What its modes are called, in `modeNames`' order, comma between: for one that stands for an agent a runtime with no hooks starts. */
const FAKE_MODES = 'ALTHAR_FAKE_MODES'
/** The folder the agents of this launch keep in what outlasts one of them (`keptIn`). */
const FAKE_KEPT = 'ALTHAR_FAKE_KEPT'

type Settings = Readonly<Record<string, string | undefined>>

/**
 * Agents out of usage: ALTHAR_FAKE_OUT lists them, each with the seconds
 * from launch until it is back (`claude-code:3600`), or without, out for good
 * and saying no reset time. One account alone is named by its folder's name,
 * or `usual` for the agent's usual folder: `codex@usual:3600`.
 */
const outIn = (listed: string | undefined, launched: number) =>
  new Map(
    (listed ?? '')
      .split(',')
      .filter((entry) => entry !== '')
      .map((entry) => {
        const [agentId = '', seconds] = entry.split(':')
        return [agentId, seconds === undefined ? {} : { until: launched + Number(seconds) * 1000 }] as const
      }),
  )

/**
 * The agents' connection, where ALTHAR_FAKE_CONNECTION names a file:
 * what it says as each prompt starts, `offline`, `server` or `waits`, ends
 * the prompt as the real agents' did when theirs was down (ADR-060); empty
 * or missing, it is up.
 */
const connectionIn = (file: string): Pick<FakeAgentOptions, 'connection' | 'closed'> => {
  const connection = () => {
    try {
      const said = readFileSync(file, 'utf8').trim()
      return said === 'offline' || said === 'server' || said === 'waits' || said === 'lost' ? said : undefined
    } catch {
      return undefined
    }
  }
  return {
    connection,
    closed: () => {
      if (connection() === 'lost') writeFileSync(`${file}.closed`, '')
    },
  }
}

/** What each fake agent is to do, by its id and its account's home, as `settings` say. */
export const fakeSettings = (settings: Settings, launched = Date.now()) => {
  const out = outIn(settings.ALTHAR_FAKE_OUT, launched)
  // How long each takes to start a session, in milliseconds: for what shows meanwhile.
  const slowStart = settings.ALTHAR_FAKE_SLOW_START
  // A test can make subsequent starts fail after it has prepared a task.
  const failStart = settings.ALTHAR_FAKE_FAIL_START
  // A spec releases each named marker by writing its file, after it has asserted the waiting state.
  const held = settings.ALTHAR_FAKE_AGENT_HELD
  // A spec gives the agents' next turns by writing them to this file, as a script (`fileScript`).
  const turns = settings.ALTHAR_FAKE_AGENT_SCRIPT
  const connection = settings.ALTHAR_FAKE_CONNECTION
  const shared: FakeAgentOptions = {
    ...(held === undefined ? {} : { holds: fileHolds(JSON.parse(held) as Readonly<Record<string, string>>) }),
    ...(turns === undefined ? {} : { script: fileScript(turns) }),
    ...(slowStart === undefined ? {} : { slowStart: Number(slowStart) }),
    ...(failStart === undefined
      ? {}
      : {
          beforeNewSession: async () => {
            if (existsSync(failStart)) throw new Error('Fake agent could not start')
          },
        }),
    ...(connection === undefined ? {} : connectionIn(connection)),
  }
  return (agentId: string, home: string | undefined): FakeAgentOptions => {
    const own = out.get(`${agentId}@${home === undefined ? 'usual' : basename(home)}`) ?? out.get(agentId)
    return { ...shared, ...(own === undefined ? {} : { outOfUsage: own }) }
  }
}

/** What a fake agent that is a process does, as its own environment says. */
export const fakeSettingsHere = (env: Settings): FakeAgentOptions => {
  const [launched, kept] = [env[FAKE_LAUNCHED], env[FAKE_KEPT]]
  const [ask, readOnly, bypass] = env[FAKE_MODES]?.split(',') ?? []
  return {
    ...fakeSettings(env, launched === undefined ? undefined : Number(launched))(env[FAKE_ID] ?? '', env.ALTHAR_FAKE_HOME),
    ...(kept === undefined ? {} : { keeps: keptIn(kept) }),
    ...(ask === undefined || readOnly === undefined || bypass === undefined ? {} : { modeNames: [ask, readOnly, bypass] }),
  }
}
