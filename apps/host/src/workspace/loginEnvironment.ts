import { spawn } from 'node:child_process'
import { userInfo } from 'node:os'
import { isAbsolute } from 'node:path'

import { Duration, Effect, Option } from 'effect'

/*
 * The environment a terminal on the workspace has. The workspace runs as a systemd user
 * service, whose environment is its unit's: the PATH its setup ran with and
 * nothing its account's shell adds. Agents, and the MCP servers they start,
 * had that alone, so `npx`, `uvx` and what nvm, Bun or Homebrew put on a
 * terminal's PATH weren't found, and a server's `${TOKEN}` that the account's
 * shell exports was empty: a server that answered in a terminal there failed
 * in a task. As it starts, the workspace asks its account's login shell once what
 * it sets, interactive as a terminal's is, and runs with that, as the desktop
 * runs with what its session gives it. A shell that doesn't answer in time,
 * or answers with something unreadable, leaves the service's own.
 */

/** What between the marks is the shell's environment: what its startup files print around it is left out. */
const MARK = '__ALTHAR_LOGIN_ENVIRONMENT__'

/** How long the account's startup files may take. An editor's terminal waits about as long. */
const WITHIN_MS = 10_000

/** At most this much from the shell; an environment is a few kilobytes. */
const MOST = 1024 * 1024

/**
 * What stays the service's own: who it runs as and where, what systemd hands
 * it (its credentials, its readiness socket, its journal), Althar's own
 * controls, Node's options for the workspace's own Node, and what a shell sets
 * only for itself.
 */
const KEPT =
  /^(HOME|USER|LOGNAME|PWD|OLDPWD|SHLVL|_|TERM|COLUMNS|LINES|PS[1-4]|PROMPT_COMMAND|NODE_OPTIONS|NOTIFY_SOCKET|CREDENTIALS_DIRECTORY|WATCHDOG_USEC|WATCHDOG_PID|INVOCATION_ID|JOURNAL_STREAM|SYSTEMD_EXEC_PID|MANAGERPID|LISTEN_FDS|LISTEN_PID|LISTEN_FDNAMES|ALTHAR_[A-Z0-9_]*)$/

/** The account's own shell: the one it logs in with, else sh. */
export const loginShell = (env: Readonly<Record<string, string | undefined>>, account: () => string | null = accountShell): string => {
  const named = env.SHELL
  if (named !== undefined && isAbsolute(named)) return named
  const own = account()
  return own !== null && isAbsolute(own) ? own : '/bin/sh'
}

const accountShell = () => {
  try {
    return userInfo().shell
  } catch {
    return null
  }
}

/** A word the shell reads as it is. */
const quoted = (word: string) => `'${word.replaceAll("'", "'\\''")}'`

/** What the shell printed, between the marks, as the variables it set; null where it isn't that. */
export const readPrinted = (printed: string): Record<string, string> | null => {
  const start = printed.indexOf(MARK)
  const end = printed.lastIndexOf(MARK)
  if (start < 0 || end <= start) return null
  try {
    const parsed: unknown = JSON.parse(printed.slice(start + MARK.length, end))
    if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) return null
    return Object.fromEntries(Object.entries(parsed).filter((entry): entry is [string, string] => typeof entry[1] === 'string'))
  } catch {
    return null
  }
}

/** Of what the shell set, what the workspace takes: everything but what stays the service's own. */
export const takenFrom = (shell: Readonly<Record<string, string>>): Record<string, string> =>
  Object.fromEntries(Object.entries(shell).filter(([key]) => !KEPT.test(key)))

export interface LoginEnvironmentOptions {
  /** The Node that prints the environment: the workspace's own. */
  readonly node: string
  /** The environment the shell starts from: the service's. */
  readonly env: Readonly<Record<string, string | undefined>>
  readonly shell?: string
  readonly within?: number
}

/**
 * The variables the account's login shell sets that the workspace takes, or none where it couldn't be asked. Never fails:
 * the workspace starts either way, and says in its log which it runs with.
 */
export const loginEnvironment = (options: LoginEnvironmentOptions) =>
  Effect.gen(function* () {
    const shell = options.shell ?? loginShell(options.env)
    // Node options the account's shell sets are for its own Node, and may stop this one printing anything.
    const print = `NODE_OPTIONS= ${quoted(options.node)} -e ${quoted(`process.stdout.write(${JSON.stringify(MARK)}+JSON.stringify(process.env)+${JSON.stringify(MARK)})`)}`
    const env = Object.fromEntries(Object.entries(options.env).filter((entry): entry is [string, string] => entry[1] !== undefined))
    const printed = yield* Effect.callback<string | null>((resume) => {
      let said = ''
      let done = false
      // Its own process group, so the shell and whatever its startup files started go together: an interactive shell
      // takes no notice of SIGTERM, and a startup file can start something that keeps its output open.
      const child = spawn(shell, ['-i', '-l', '-c', print], { env, detached: true, stdio: ['ignore', 'pipe', 'ignore'], windowsHide: true })
      const stop = () => {
        try {
          if (child.pid !== undefined) process.kill(-child.pid, 'SIGKILL')
        } catch {
          // Gone already.
        }
      }
      const end = (value: string | null) => {
        if (done) return
        done = true
        stop()
        resume(Effect.succeed(value))
      }
      child.stdout.on('data', (chunk: Buffer) => {
        said += chunk.toString('utf8')
        if (said.length > MOST) return end(null)
        // All there is to say is said: what follows, and whatever its startup left running, isn't waited for.
        if (said.indexOf(MARK) !== said.lastIndexOf(MARK)) end(said)
      })
      child.once('error', () => end(null))
      child.once('close', () => end(said))
      // Not answered in time, or the workspace stopping meanwhile: the shell and what it started go.
      return Effect.sync(() => {
        done = true
        stop()
      })
    }).pipe(Effect.timeoutOption(Duration.millis(options.within ?? WITHIN_MS)), Effect.map(Option.getOrNull))
    const read = printed === null ? null : readPrinted(printed)
    if (read === null) {
      yield* Effect.logWarning('The workspace runs with its service’s environment: its login shell didn’t say its own').pipe(
        Effect.annotateLogs({ shell }),
      )
      return {}
    }
    const taken = takenFrom(read)
    yield* Effect.logInfo('The workspace runs with its login shell’s environment').pipe(
      Effect.annotateLogs({ shell, variables: Object.keys(taken).length }),
    )
    return taken
  })
