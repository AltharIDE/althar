import { execFile } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { posix, resolve } from 'node:path'

import { type LaunchSpec, TELEMETRY_VARIABLES, usualDirs } from '@althar/provider-adapters'
import type { OnDevice } from '@althar/runtime'
import { Effect, Exit } from 'effect'

import { start } from './editors'

/*
 * The device outside a Flatpak (docs/architecture/02): a Flatpak's workspace is a
 * fresh empty one, so the person's own agents and editors are not in it. The
 * app's manifest lets it talk to org.freedesktop.Flatpak, and through
 * `flatpak-spawn --host` they are found and run where they are installed —
 * the commands the person would run themselves. What reaches the device is
 * built here: the sandbox's own environment stays out (no ssh agent, no
 * signed-in tools, as ADR-011 wants), while the account's home, Althar's
 * settings and the few names every process needs (the device's home, PATH,
 * runtime directory) cross. Document-portal paths are told apart: inside the
 * sandbox a project is at /run/flatpak/doc/…, on the device at
 * /run/user/<uid>/doc/….
 */

/** Where a granted project is in the sandbox: the document portal, under a path that exists only here. */
const PORTAL = '/run/flatpak/doc'

/** A path as the device sees it: the portal's sandbox path becomes the one that exists there; everything else is the same on both sides. */
export const portalPath = (path: string, uid: number): string =>
  path === PORTAL ? `/run/user/${uid}/doc` : path.startsWith(`${PORTAL}/`) ? `/run/user/${uid}/doc${path.slice(PORTAL.length)}` : path

/** What the device's session says: the names every process needs, and only those. */
const FROM_THE_DEVICE = ['HOME', 'PATH', 'TMPDIR', 'LANG', 'LANGUAGE', 'TZ', 'USER', 'LOGNAME', 'XDG_RUNTIME_DIR'] as const

/** Where the person's replay server (ADEMark) points agents: they cross whenever set, even when the sandbox has the same value, as the device's session doesn't. */
const BASE_URLS = ['ANTHROPIC_BASE_URL', 'OPENAI_BASE_URL'] as const

/** What an executor set for the agent itself — an account's home, Althar's settings: these cross where they differ from the sandbox's own. */
const FROM_THE_EXECUTOR = [
  'CODEX_HOME',
  'CODEX_CONFIG',
  'CLAUDE_CONFIG_DIR',
  // Claude Code's launch: Node's fetch takes the proxy its sandbox names.
  'NODE_USE_ENV_PROXY',
  // Claude Code writes no auto memory into the person's own folder.
  'CLAUDE_CODE_DISABLE_AUTO_MEMORY',
  // Each agent's own helpers in the background off, as its launch sets (ADR-087): Claude Code's, OpenCode's, Grok's, Vibe's.
  'CLAUDE_CODE_DISABLE_BACKGROUND_TASKS',
  'OPENCODE_EXPERIMENTAL_BACKGROUND_SUBAGENTS',
  'XDG_DATA_HOME',
  'XDG_CONFIG_HOME',
  'OPENCODE_CONFIG_DIR',
  'OPENCODE_CONFIG_CONTENT',
  'GH_CONFIG_DIR',
  'GLAB_CONFIG_DIR',
  'GIT_CONFIG_COUNT',
  'GIT_CONFIG_KEY_0',
  'GIT_CONFIG_VALUE_0',
  'GIT_CONFIG_KEY_1',
  'GIT_CONFIG_VALUE_1',
  'GIT_CONFIG_KEY_2',
  'GIT_CONFIG_VALUE_2',
  'GIT_TERMINAL_PROMPT',
  // The agents after the first three: each one's workspace, and what its launch sets to keep it asking, off its own and the repository's settings, and not updating itself.
  'COPILOT_HOME',
  'COPILOT_AUTO_UPDATE',
  'COPILOT_DISABLE_LOGIN_SHELL_ENV',
  'GH_HOST',
  'COPILOT_GH_HOST',
  'JUNIE_HOME',
  'JUNIE_SKIP_UPDATE_CHECK',
  'JUNIE_CONFIG_DEFAULT_LOCATIONS',
  'JUNIE_MCP_DEFAULT_LOCATIONS',
  'GROK_HOME',
  'GROK_DISABLE_AUTOUPDATER',
  'GROK_SUBAGENTS',
  'GROK_CLAUDE_MCPS_ENABLED',
  'GROK_CURSOR_MCPS_ENABLED',
  'GROK_CLAUDE_HOOKS_ENABLED',
  'GROK_CURSOR_HOOKS_ENABLED',
  'KIMI_CODE_HOME',
  'KIMI_CODE_NO_AUTO_UPDATE',
  'VIBE_HOME',
  'VIBE_DEFAULT_AGENT',
  'VIBE_BYPASS_TOOL_PERMISSIONS',
  'VIBE_SMART_APPROVE_DEFAULT',
  'VIBE_SMART_APPROVE_AVAILABLE',
  'VIBE_ENABLE_UPDATE_CHECKS',
  'VIBE_ENABLE_SUBAGENTS',
  'QWEN_HOME',
] as const

/**
 * A worktree's .git file can name its git directory through the portal path,
 * which only exists inside the sandbox. Give host git the translated paths.
 */
export const worktreeEnvironment = (cwd: string, gitFile: string, uid: number): Readonly<Record<string, string>> => {
  const gitDir = /^gitdir:\s*(.+?)\s*$/m.exec(gitFile)?.[1]
  if (gitDir === undefined) return {}
  return { GIT_DIR: portalPath(posix.resolve(cwd, gitDir), uid), GIT_WORK_TREE: portalPath(cwd, uid) }
}

const worktreeEnvironmentAt = (cwd: string, uid: number): Readonly<Record<string, string>> => {
  try {
    return worktreeEnvironment(cwd, readFileSync(resolve(cwd, '.git'), 'utf8'), uid)
  } catch {
    return {}
  }
}

export interface DeviceFacts {
  /** The device's own environment, as its session has it. */
  readonly env: Readonly<Record<string, string>>
  readonly uid: number
  /** Althar's own environment here: what differs from it is something an executor set, and crosses. */
  readonly ambient: NodeJS.ProcessEnv
}

/**
 * A launch taken out to the device: `flatpak-spawn` runs the same command
 * there, with the names from the device's session and what an executor set
 * for the agent, and nothing else — so the device's ssh agent and its
 * signed-in tools stay away from agents. The bus address is inherited, as
 * `flatpak-spawn` itself needs it. `--watch-bus` ends the command with this
 * one, even where a kill reaches nothing else.
 */
export const relayOut = (
  spec: LaunchSpec,
  at: { readonly cwd?: string; readonly env: Readonly<Record<string, string | undefined>> },
  facts: DeviceFacts,
): LaunchSpec => {
  const args = ['--watch-bus', '--host', '--clear-env']
  // What the launch put first on its PATH, beyond the sandbox's own (an npm-installed agent's folder, where its Node is), stays first out there.
  const sandboxPath = new Set((facts.ambient.PATH ?? '').split(':'))
  const ownPath = (spec.env?.PATH ?? '').split(':').filter((part) => part !== '' && !sandboxPath.has(part))
  for (const name of FROM_THE_DEVICE) {
    const value =
      name === 'PATH' && ownPath.length > 0 ? [...ownPath, facts.env.PATH].filter((part) => part !== undefined).join(':') : facts.env[name]
    if (value !== undefined) args.push(`--env=${name}=${value}`)
  }
  for (const name of FROM_THE_EXECUTOR) {
    const value = at.env[name]
    if (value !== undefined && value !== facts.ambient[name]) args.push(`--env=${name}=${portalPath(value, facts.uid)}`)
  }
  for (const name of BASE_URLS) {
    const value = at.env[name]
    if (value !== undefined) args.push(`--env=${name}=${value}`)
  }
  // What turns an agent's telemetry off crosses whenever it is set, here or in the device's session, as it is off unless the person says.
  for (const name of TELEMETRY_VARIABLES) {
    const value = at.env[name] ?? facts.env[name]
    if (value !== undefined) args.push(`--env=${name}=${value}`)
  }
  if (at.cwd !== undefined) {
    for (const [name, value] of Object.entries(worktreeEnvironmentAt(at.cwd, facts.uid))) args.push(`--env=${name}=${value}`)
    args.push(`--directory=${portalPath(at.cwd, facts.uid)}`)
  }
  return {
    command: 'flatpak-spawn',
    args: [...args, portalPath(spec.command, facts.uid), ...spec.args.map((arg) => portalPath(arg, facts.uid))],
    inheritEnv: ['DBUS_SESSION_BUS_ADDRESS'],
  }
}

/**
 * The commands whose places are looked up on the device: the agents the
 * person may have installed themselves. Claude's status and sign-in run the
 * host's own CLI where there is one; its usual account keeps a home under the
 * app's profile (`accounts/accounts.ts`), so the host CLI and its bundled sessions
 * read the same sign-in.
 */
export const HOST_COMMANDS = ['opencode', 'claude', 'codex', 'copilot', 'junie', 'grok', 'kimi', 'vibe-acp', 'qwen'] as const

/** A shell script for the device that prints each name it finds, and where: one line, a tab apart. */
export const whereScript = (names: ReadonlyArray<string>, dirs: ReadonlyArray<string> = usualDirs('linux', '$HOME', {})): string =>
  [
    `for name in ${names.join(' ')}; do`,
    `  found=$(command -v "$name" 2>/dev/null || true)`,
    `  if [ -z "$found" ]; then`,
    `    for dir in ${dirs.map((dir) => `"${dir}"`).join(' ')}; do`,
    `      if [ -x "$dir/$name" ]; then found="$dir/$name"; break; fi`,
    `    done`,
    `  fi`,
    `  if [ -n "$found" ]; then printf '%s\\t%s\\n' "$name" "$found"; fi`,
    `done`,
  ].join('\n')

/** What the device answered: each command it found, and where (`whereScript`). */
export const whereFound = (said: string): ReadonlyMap<string, string> =>
  new Map(
    said
      .split('\n')
      .map((line) => line.split('\t'))
      .flatMap(([name, path]) => (name === undefined || name === '' || path === undefined || path === '' ? [] : [[name, path] as const])),
  )

/** The device's environment, from what `env` said there: names may carry a `=` in their value. */
export const envFound = (said: string): Record<string, string> => {
  const env: Record<string, string> = {}
  for (const line of said.split('\n')) {
    const at = line.indexOf('=')
    if (at > 0) env[line.slice(0, at)] = line.slice(at + 1)
  }
  return env
}

/**
 * The device, when Althar runs in a Flatpak; none anywhere else, where
 * everything is already local. Reachability is measured once; a device that
 * cannot be reached is still a device, and a run out there says what to put
 * right (`words.ts`) rather than looking like a missing install.
 */
export interface Device {
  readonly onDevice: OnDevice
  /** Starts one of the person's own commands out there, with the device's own environment — an editor needs its display and bus — and leaves it running. */
  readonly start: (command: string, args: ReadonlyArray<string>) => Effect.Effect<boolean>
  /** A path as the device sees it (`portalPath`). */
  readonly path: (path: string) => string
}

const ask = (args: ReadonlyArray<string>): Effect.Effect<string, Error> =>
  Effect.callback<string, Error>((resume) => {
    execFile('flatpak-spawn', [...args], { timeout: 15_000 }, (error, stdout, stderr) =>
      resume(error === null ? Effect.succeed(stdout) : Effect.fail(new Error(`${error.message}\n${stderr}`))),
    )
  })

export const deviceHere = (env: NodeJS.ProcessEnv = process.env, uid = process.getuid?.() ?? 1000): Effect.Effect<Device | undefined> => {
  if (env.FLATPAK_ID === undefined) return Effect.succeed(undefined)
  const path = (at: string) => portalPath(at, uid)
  const startThere = (command: string, args: ReadonlyArray<string>) => start('flatpak-spawn', ['--host', command, ...args], 'linux')
  const unreachable: Device = {
    onDevice: { reachable: false, where: () => null, run: (spec, at) => relayOut(spec, at, { env: {}, uid, ambient: env }) },
    start: startThere,
    path,
  }
  return Effect.gen(function* () {
    const reached = yield* Effect.exit(ask(['--host', 'true']))
    if (Exit.isFailure(reached)) return unreachable
    const facts = { env: envFound(yield* ask(['--host', 'env'])), uid, ambient: env }
    const here = whereFound(yield* ask(['--host', 'sh', '-c', whereScript(HOST_COMMANDS)]))
    return {
      onDevice: { reachable: true, where: (name) => here.get(name) ?? null, run: (spec, at) => relayOut(spec, at, facts) },
      start: startThere,
      path,
    }
  }).pipe(Effect.catch(() => Effect.succeed(unreachable)))
}
