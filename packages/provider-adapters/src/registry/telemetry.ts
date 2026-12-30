import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import type { StartingAt } from '../servers/ownTools'
import type { AgentDefinition, LaunchSpec } from './registry'

/*
 * What an agent sends its maker about how it is used: its telemetry,
 * analytics, error reports and surveys (docs/decisions/agents.md, "Agents'
 * telemetry"). It is off in every process of an agent's Althar starts, and
 * sent only where the person turns it on in Settings. Each agent says in its
 * strategy how its own is turned off, from its documentation or source, or
 * that Althar knows no way. What the model is sent is not telemetry, and
 * nothing here changes it.
 */

/** How an agent's telemetry is turned off, as its entry says it. */
export type Telemetry =
  | {
      readonly kind: 'switched'
      /** What turns it off, for a person who reads the registry. */
      readonly how: string
      /** The first of its versions that heeds that, where an older one the person may still have doesn't: that one is named as `no_known_way` is. */
      readonly since?: string
      /** One of its launches, with it turned off. */
      readonly off: (spec: LaunchSpec) => LaunchSpec
      /** Its own variables a person opts out by: passed on where Althar was started with one, as an agent's environment is a list. */
      readonly optOuts: ReadonlyArray<string>
      /** Opt-outs of the person's the agent would read itself, from a settings file some of its sessions don't load. */
      readonly kept?: (at: Pick<StartingAt, 'env' | 'homeDir'>) => Readonly<Record<string, string>>
    }
  /** It sends none of its own, on what evidence: there is nothing to turn off. */
  | { readonly kind: 'none_sent'; readonly how: string }
  /** Althar knows no way to turn it off from its launch: Settings names it, rather than imply it is off. */
  | { readonly kind: 'no_known_way'; readonly how: string }

/** The variable any program may read as the person asking not to be tracked (consoledonottrack.com). */
export const DO_NOT_TRACK = 'DO_NOT_TRACK'

/** Whether a variable that opts out says so, rather than being set to no. */
const saysYes = (value: string | undefined): boolean => !['', '0', 'false', 'no', 'off'].includes((value ?? '').trim().toLowerCase())

/** Whether the person asked, where Althar was started, not to be tracked: nothing in Settings turns telemetry on over it. */
export const asksNotToBeTracked = (env: Readonly<Record<string, string | undefined>> = process.env): boolean => saysYes(env[DO_NOT_TRACK])

/** Telemetry turned off by variables of the agent's own, over whatever its launch or the person's shell says; `also`, other opt-outs it reads. */
export const offByEnvironment = (
  env: Readonly<Record<string, string>>,
  more: {
    readonly since?: string
    readonly also?: ReadonlyArray<string>
    readonly kept?: Extract<Telemetry, { kind: 'switched' }>['kept']
  } = {},
): Telemetry => ({
  kind: 'switched',
  how: `${Object.entries(env)
    .map(([name, value]) => `${name}=${value}`)
    .join(', ')}`,
  ...(more.since === undefined ? {} : { since: more.since }),
  off: (spec) => ({ ...spec, env: { ...spec.env, ...env } }),
  optOuts: [...Object.keys(env), ...(more.also ?? [])],
  ...(more.kept === undefined ? {} : { kept: more.kept }),
})

/**
 * Codex's, by its config (`[analytics] enabled = false`), which its metrics
 * follow too: it has no variable for it. Its own command takes the key as
 * `-c`; its adapter takes it in `CODEX_CONFIG`, beside what that carries, and
 * Althar's patch of codex-acp passes it to the app-server it starts, whose
 * events read the process's config and not a session's.
 */
export const codexTelemetry: Telemetry = {
  kind: 'switched',
  how: 'analytics.enabled = false, as -c or in CODEX_CONFIG',
  off: (spec) =>
    spec.command === 'codex'
      ? { ...spec, args: ['-c', 'analytics.enabled=false', ...spec.args] }
      : {
          ...spec,
          env: {
            ...spec.env,
            CODEX_CONFIG: JSON.stringify({
              ...(JSON.parse(spec.env?.CODEX_CONFIG ?? '{}') as Readonly<Record<string, unknown>>),
              'analytics.enabled': false,
            }),
          },
        },
  optOuts: [],
}

/** Claude Code's variables for it that Althar doesn't set, as each turns off more than telemetry: the person's own are passed on. */
const CLAUDE_WIDER = ['CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC', 'DISABLE_FEEDBACK_COMMAND', 'DISABLE_BUG_COMMAND']
const CLAUDE_OFF = { DISABLE_TELEMETRY: '1', DISABLE_ERROR_REPORTING: '1', CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY: '1' }

/**
 * Claude Code's: its telemetry, its error reports and its surveys, each by
 * its variable. Not `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`, which stops
 * more than those. The coordinator and a review's lead load no settings
 * file, so an opt-out in the person's own (`env` in `settings.json`) is read
 * for them here, and nothing else of that file: one set to no is left out, so
 * it never undoes the opt-out of the shell Althar was started from.
 */
export const claudeTelemetry: Telemetry = offByEnvironment(CLAUDE_OFF, {
  also: CLAUDE_WIDER,
  kept: ({ env, homeDir }) => {
    try {
      const settings = JSON.parse(readFileSync(join(env.CLAUDE_CONFIG_DIR || join(homeDir, '.claude'), 'settings.json'), 'utf8')) as {
        env?: Readonly<Record<string, unknown>>
      } | null
      return Object.fromEntries(
        [DO_NOT_TRACK, ...Object.keys(CLAUDE_OFF), ...CLAUDE_WIDER].flatMap((name) => {
          const value = settings?.env?.[name]
          return typeof value === 'string' && saysYes(value) ? [[name, value] as const] : []
        }),
      )
    } catch {
      return {}
    }
  },
})

/**
 * Whether Althar can turn it off in the version here: not where it knows no way, nor in one from before the agent heeded
 * it, nor where that agent didn't say its version (null). Settings names those it can't.
 */
export const canTurnOff = (telemetry: Telemetry, version: string | null): boolean => {
  if (telemetry.kind !== 'switched') return telemetry.kind === 'none_sent'
  if (telemetry.since === undefined) return true
  if (version === null) return false
  const [here, first] = [version, telemetry.since].map((one) => one.split('.').map(Number)) as [Array<number>, Array<number>]
  const at = first.findIndex((part, index) => (here[index] ?? 0) !== part)
  return at < 0 || (here[at] ?? 0) > (first[at] ?? 0)
}

/** Turned off, by its strategy; for an agent with no known way, asked not to track, which it may not heed. */
export const withoutTelemetry = (telemetry: Telemetry, spec: LaunchSpec): LaunchSpec =>
  telemetry.kind === 'switched'
    ? telemetry.off(spec)
    : telemetry.kind === 'none_sent'
      ? spec
      : { ...spec, env: { ...spec.env, [DO_NOT_TRACK]: '1' } }

/**
 * The agent, with its telemetry off in every process its entry starts: its
 * sessions, and its status, sign-in, sign-out, usage, listings and version.
 * `sends` is asked at each start, so the person's switch counts from an
 * agent's next one. Its own opt-outs are inherited either way.
 */
export const quietly = <Id extends string>(definition: AgentDefinition<Id>, sends: () => boolean = () => false): AgentDefinition<Id> => {
  if (definition.native !== undefined) return definition
  const { telemetry } = definition.strategy
  const optOuts = telemetry.kind === 'switched' ? telemetry.optOuts : []
  const quiet =
    <A extends ReadonlyArray<unknown>>(make: (...args: A) => LaunchSpec) =>
    (...args: A): LaunchSpec => {
      const spec = make(...args)
      const inheriting = optOuts.length === 0 ? spec : { ...spec, inheritEnv: [...(spec.inheritEnv ?? []), ...optOuts] }
      return sends() ? inheriting : withoutTelemetry(telemetry, inheriting)
    }
  const { signIn } = definition
  return {
    ...definition,
    launch: quiet(definition.launch),
    signIn: {
      ...signIn,
      ...(signIn.status === undefined ? {} : { status: quiet(signIn.status) }),
      ...(signIn.statusFallback === undefined ? {} : { statusFallback: quiet(signIn.statusFallback) }),
      ...(signIn.credentials === undefined ? {} : { credentials: quiet(signIn.credentials) }),
      ...(signIn.inApp === undefined || signIn.inApp.kind === 'copilot-device'
        ? {}
        : { inApp: { ...signIn.inApp, run: quiet(signIn.inApp.run) } }),
      ...(signIn.logout === undefined ? {} : { logout: { ...signIn.logout, run: quiet(signIn.logout.run) } }),
    },
    ...(definition.version === undefined ? {} : { version: quiet(definition.version) }),
    ...(definition.usage === undefined ? {} : { usage: { ...definition.usage, run: quiet(definition.usage.run) } }),
    ...(definition.usageLimits === undefined ? {} : { usageLimits: quiet(definition.usageLimits) }),
  }
}
