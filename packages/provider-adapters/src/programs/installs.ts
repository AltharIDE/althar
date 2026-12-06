import { accessSync, constants } from 'node:fs'
import { homedir } from 'node:os'
import { delimiter, dirname, isAbsolute, posix, win32 } from 'node:path'

import type { AgentCli, AgentDefinition, LaunchSpec, OutOnDevice } from '../registry/registry'

/*
 * Finding an agent's command, on a Mac, Windows or Linux (ADR-012's "the
 * official tool owns it" holds: every copy is the agent's own program, run
 * as itself). The person's own install always wins: on the PATH, or where
 * the usual installers put one, since an app opened from the Finder or the
 * Start menu doesn't get the PATH a terminal has. Where they have none, the
 * copy that ships with Althar stands in, then one Althar downloaded at their
 * asking, each by its full path, so nothing on the person's PATH changes.
 */

/** Where installers put commands, outside a GUI app's PATH, on each system. */
export const usualDirs = (
  platform: string = process.platform,
  home: string = homedir(),
  env: Readonly<Record<string, string | undefined>> = process.env,
): ReadonlyArray<string> => {
  if (platform === 'win32') {
    const at = (...parts: ReadonlyArray<string>) => win32.join(...parts)
    return [
      at(home, '.local', 'bin'),
      at(home, '.opencode', 'bin'),
      at(home, '.grok', 'bin'),
      at(home, '.kimi-code', 'bin'),
      at(home, '.bun', 'bin'),
      at(home, 'scoop', 'shims'),
      ...(env.APPDATA === undefined ? [] : [at(env.APPDATA, 'npm')]),
    ]
  }
  const at = (...parts: ReadonlyArray<string>) => posix.join(...parts)
  return [
    ...(platform === 'darwin' ? ['/opt/homebrew/bin'] : ['/home/linuxbrew/.linuxbrew/bin']),
    '/usr/local/bin',
    at(home, '.local', 'bin'),
    at(home, '.opencode', 'bin'),
    at(home, '.grok', 'bin'),
    at(home, '.kimi-code', 'bin'),
    at(home, '.bun', 'bin'),
  ]
}

/**
 * The names a command goes by: on Windows with each of PATHEXT's endings, as
 * `opencode.exe` or `code.cmd`. A `.cmd` or `.bat` only runs through a shell,
 * so it counts only where the caller runs commands through one (`scripts`);
 * an agent's process starts without, so for an agent only a program counts.
 */
export const namesOf = (
  command: string,
  platform: string = process.platform,
  env: Readonly<Record<string, string | undefined>> = process.env,
  scripts = false,
) =>
  platform === 'win32'
    ? (env.PATHEXT ?? '.COM;.EXE;.BAT;.CMD')
        .split(';')
        .map((ending) => ending.toLowerCase())
        .filter((ending) => ending !== '' && (scripts || ending === '.exe' || ending === '.com'))
        .map((ending) => `${command}${ending}`)
    : [command]

/** A program's file name on this system: `opencode.exe` on Windows. */
export const programName = (command: string, platform: string = process.platform) => (platform === 'win32' ? `${command}.exe` : command)

const executable = (path: string): boolean => {
  try {
    accessSync(path, constants.X_OK)
    return true
  } catch {
    return false
  }
}

export interface Located {
  /** The command as a spec should run it: its bare name where it is on the PATH (outside Windows), else its full path. */
  readonly command: string
  /** Whose it is: the person's own, the copy that ships with Althar, or the one Althar downloaded. */
  readonly whose: 'theirs' | 'bundled' | 'althar'
  /**
   * Where this copy is not here but out on the device (a Flatpak's host, where
   * the person's own install lives): given the spec that names it, how that
   * spec runs out there (`installs/installs.ts`'s `onDevice`).
   */
  readonly out?: (spec: LaunchSpec) => OutOnDevice
}

export interface LocateOptions {
  readonly env?: Readonly<Record<string, string | undefined>>
  readonly dirs?: ReadonlyArray<string>
  readonly platform?: string
  readonly isExecutable?: (path: string) => boolean
  /** On Windows, a `.cmd` or `.bat` counts too: for a caller that runs it through a shell. */
  readonly scripts?: boolean
  /** Whether a copy of the person's, at this path, is one Althar can run (`AgentCli.fits`); any is, without it. */
  readonly fits?: (path: string) => boolean
}

/**
 * Where a command is: the person's, on the PATH or in a usual place, where it
 * fits (a version its adapter can drive); else the copy that ships with
 * Althar, where a build still does; else the one it downloaded; null where
 * there is none. On Windows always by its full path, as a program started
 * without a shell finds no `.cmd` by its bare name.
 */
export const locate = (
  command: string,
  copies: { readonly bundled: string | null; readonly kept: string | null },
  options: LocateOptions = {},
): Located | null => {
  const platform = options.platform ?? process.platform
  const env = options.env ?? process.env
  const isExecutable = options.isExecutable ?? executable
  const names = namesOf(command, platform, env, options.scripts === true)
  // Each system's own: the one asked about, not necessarily this one.
  const paths = platform === 'win32' ? win32 : posix
  const fits = options.fits ?? (() => true)
  const inDirs = (dirs: ReadonlyArray<string>) =>
    dirs.flatMap((dir) => (dir === '' ? [] : names.map((name) => paths.join(dir, name)))).find((path) => isExecutable(path) && fits(path))
  const onPath = inDirs((env.PATH ?? env.Path ?? '').split(paths.delimiter))
  if (onPath !== undefined) return { command: platform === 'win32' ? onPath : command, whose: 'theirs' }
  const usual = inDirs(options.dirs ?? usualDirs(platform, homedir(), env))
  if (usual !== undefined) return { command: usual, whose: 'theirs' }
  if (copies.bundled !== null && isExecutable(copies.bundled)) return { command: copies.bundled, whose: 'bundled' }
  if (copies.kept !== null && isExecutable(copies.kept)) return { command: copies.kept, whose: 'althar' }
  return null
}

/** A path as a shell reads it as one word: single quotes on a Mac and Linux, double quotes on Windows. */
export const quoted = (path: string, platform: string = process.platform): string =>
  // A backslash is only a separator on Windows; elsewhere the shell would read it as an escape.
  (platform === 'win32' ? /^[\w./:\\-]+$/ : /^[\w./-]+$/).test(path)
    ? path
    : platform === 'win32'
      ? `"${path}"`
      : `'${path.replaceAll("'", `'\\''`)}'`

/**
 * How a person's own terminal runs the copy the agent's commands point at:
 * its path, where this system can reach it. A copy that lives inside the
 * sandbox — the one that ships with the app in a Flatpak, under `/app` — is
 * reached through the installed app instead, by the id the sandbox names.
 */
const inATerminal = (found: Located, flatpakId: string | undefined): string =>
  found.whose === 'bundled' && flatpakId !== undefined && flatpakId !== ''
    ? `flatpak run --command=${quoted(found.command)} ${quoted(flatpakId)}`
    : quoted(found.command)

/**
 * An adapter that drives the agent's command rather than being it, told by
 * its variable (`AgentCli.drivenBy`) which copy to drive: the person's own
 * where they have one here that fits, else the one Althar downloaded, by its
 * full path. A copy out on the device (a Flatpak's host) is reached its own
 * way, unless what the adapter drives is a bridge that runs it there
 * (`AgentCli.drivesOutThere`), which is told it; where the copy is the one
 * beside the adapter, it drives that, as before.
 */
const drivingTheirs = (spec: LaunchSpec, cli: AgentCli, find: () => Located | null): LaunchSpec => {
  const variable = cli.drivenBy
  if (variable === undefined) return spec
  const found = find()
  if (found === null || found.whose === 'bundled' || (found.out !== undefined && cli.drivesOutThere !== true)) return spec
  return { ...spec, env: { ...spec.env, [variable]: found.command } }
}

/**
 * The agent, with every command it runs pointed at where its command is,
 * looked up each time, so a copy downloaded while Althar runs is used at
 * once; and what the person runs to sign in names the same copy — through
 * the app where the copy lives inside its sandbox. An agent without a named
 * command, or whose command is nowhere, is as it was.
 */
export const usingLocated = (
  definition: AgentDefinition,
  find: () => Located | null,
  /** The app that carries a bundled copy, in a Flatpak (`FLATPAK_ID`); none elsewhere. */
  flatpakId?: string,
): AgentDefinition => {
  const cli = definition.cli
  if (cli === undefined) return definition
  const pointed =
    <A extends ReadonlyArray<unknown>>(make: (...args: A) => LaunchSpec) =>
    (...args: A): LaunchSpec => {
      const spec = make(...args)
      if (spec.command !== cli.name) return drivingTheirs(spec, cli, find)
      const found = find()
      if (found === null) return spec
      // An npm-installed Node script found off the PATH finds the Node beside it, as it would in the terminal that installed it.
      const path =
        cli.node === true && found.whose === 'theirs' && isAbsolute(found.command)
          ? {
              env: {
                ...spec.env,
                PATH: [dirname(found.command), process.env.PATH].filter((part) => part !== undefined && part !== '').join(delimiter),
              },
            }
          : {}
      const named = { ...spec, command: found.command, ...path }
      return found.out === undefined ? named : { ...named, onDevice: found.out(named) }
    }
  const { signIn } = definition
  return {
    ...definition,
    launch: pointed(definition.launch),
    signIn: {
      ...signIn,
      get login() {
        const found = find()
        return found === null || !signIn.login.startsWith(`${cli.name} `)
          ? signIn.login
          : `${inATerminal(found, flatpakId)}${signIn.login.slice(cli.name.length)}`
      },
      ...(signIn.status === undefined ? {} : { status: pointed(signIn.status) }),
      ...(signIn.statusFallback === undefined ? {} : { statusFallback: pointed(signIn.statusFallback) }),
      ...(signIn.credentials === undefined ? {} : { credentials: pointed(signIn.credentials) }),
      ...(signIn.inApp === undefined || signIn.inApp.kind === 'copilot-device'
        ? {}
        : { inApp: { ...signIn.inApp, run: pointed(signIn.inApp.run) } }),
      ...(signIn.logout === undefined ? {} : { logout: { ...signIn.logout, run: pointed(signIn.logout.run) } }),
    },
    ...(definition.version === undefined ? {} : { version: pointed(definition.version) }),
    ...(definition.usage === undefined ? {} : { usage: { ...definition.usage, run: pointed(definition.usage.run) } }),
    ...(definition.usageLimits === undefined ? {} : { usageLimits: pointed(definition.usageLimits) }),
  }
}
