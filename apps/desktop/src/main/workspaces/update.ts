import { API_VERSION } from '@althar/contracts'
import {
  sshReleaseInfoArguments,
  sshUpdateArguments,
  wslEnvironment,
  wslReleaseInfoArguments,
  wslUpdateArguments,
} from '@althar/transport-node'
import { words } from '@althar/words'

import type { WorkspaceUpdateCheck, WorkspaceUpdated, SshRemoteWorkspace, WslRemoteWorkspace } from '../../workspaces/workspaces'
import type { HostRelease } from './release'
import type { Ran, RunOptions } from './setup'

/** A workspace its window updates: one reached over SSH, or in a WSL distro on this PC through wsl.exe. */
export type UpdatableWorkspace = SshRemoteWorkspace | WslRemoteWorkspace

/*
 * Updating a workspace from its window, over the SSH it's reached by (or wsl.exe, for a distro's): the workspace's own managed update (apps/host/README.md,
 * Managed releases and updates), run by the launcher and profile its connection runs, so it's the very installation
 * the window talks to. It checks for a release, applies it, restarting the workspace, and waits until the new one answers.
 * The window's own connection drops meanwhile and comes back once it's done.
 *
 * One at a time for each workspace: a second ask, from another window or a second press, waits on the same one.
 *
 * Before it runs, it asks what it changes: the workspace's own `release-info` against the newest release's signed manifest,
 * authenticated under the pinned keys. The workspace's updater refuses a release whose API version or storage format differs
 * from its own unless told `--allow-incompatible`, which the window says only where the person accepted that release's
 * data change and the release still speaks this app's API. The updater's snapshot and recovery are as ever: a release
 * that fails before it starts puts the workspace back on its old one with its data as it was; once it has started on the
 * moved data, it isn't run against the old release again.
 */

/** As long as the workspace's own updater waits for a result, and a little more. */
const LONGEST = 16 * 60_000

/** What the workspace said last, other than SSH's own chatter: why it stopped. */
const lastWords = (text: string) =>
  text
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line !== '' && !line.startsWith('debug') && !line.startsWith('Warning: Permanently'))
    .at(-1)
    ?.slice(0, 300)

/** The updater's result, its last line of JSON. */
const resultIn = (stdout: string): Record<string, unknown> | undefined => {
  for (const line of stdout.split('\n').reverse()) {
    try {
      const value: unknown = JSON.parse(line)
      if (typeof value === 'object' && value !== null && !Array.isArray(value)) return value as Record<string, unknown>
    } catch {
      // Not its result.
    }
  }
  return undefined
}

/** The updater's first sentence: what went wrong, without what it adds after. */
const firstSentence = (text: string) => /^.*?[.!?](?=\s|$)/.exec(text)?.[0] ?? text

/**
 * Why the workspace's updater stopped, as the window says it in a line: each of the updater's own lines
 * (apps/host/src/updates), worded for the window, with what failed where the updater says it, and otherwise its first
 * sentence. A 0.1.0 workspace says only that the download didn't complete.
 */
export const problemOf = (said: string, name: string) => {
  const host = (pattern: RegExp) => pattern.exec(said)?.[1]
  const lookup = host(/DNS didn’t answer for (\S+)\./)
  if (lookup !== undefined) return words.main.app.workspaceUpdate.dns(name, lookup)
  const connect = host(/Couldn’t connect to (\S+)\./)
  if (connect !== undefined) return words.main.app.workspaceUpdate.noConnection(name, connect)
  const slow = host(/^(\S+) took too long to answer\./)
  if (slow !== undefined) return words.main.app.workspaceUpdate.slow(slow, name)
  const limiting = host(/^(\S+) is limiting requests from this computer\./)
  if (limiting !== undefined) return words.main.app.workspaceUpdate.limiting(limiting, name)
  const status = /^(\S+) answered with HTTP (\d{3})\./.exec(said)
  if (status !== null) return words.main.app.workspaceUpdate.httpStatus(String(status[1]), name, String(status[2]))
  if (/could not be downloaded completely/.test(said)) return words.main.app.workspaceUpdate.notDownloaded(name)
  if (/No authenticated host release is available/.test(said)) return words.main.app.workspaceUpdate.noUpdate(name)
  if (/does not match its authenticated digest/.test(said)) return words.main.app.workspaceUpdate.damaged(name)
  // Refused for a new data format: only where the window couldn't look at the release first, so it didn't ask. The words
  // are the release it runs now, which may be one from before workspaces were called so, and says home.
  if (/changes the API or stored-data format|moves the (?:home|workspace)’s data to a new format/.test(said))
    return words.main.app.workspaceUpdate.newFormat(name)
  if (/serves API version \d+, and this (?:home|workspace) serves/.test(said)) return words.main.app.workspaceUpdate.appTooOld(name)
  return firstSentence(said)
}

/** What an update that ran said, as the window words it; an Error with a line where it didn't update. */
export const updatedFrom = (ran: Ran, name: string): WorkspaceUpdated => {
  if (ran.code === 0) {
    const result = resultIn(ran.stdout)
    const version = typeof result?.version === 'string' ? result.version : undefined
    if (result?.state === 'applied') return version === undefined ? { state: 'applied' } : { state: 'applied', version }
    if (result?.state === 'current') throw new Error(words.main.app.workspaceUpdate.noNewer(name))
    throw new Error(words.main.app.workspaceUpdate.notApplied(name))
  }
  if (ran.code === 255) {
    if (/Permission denied|Authentication failed|no supported authentication methods/i.test(ran.stderr))
      throw new Error(words.main.app.workspaceUpdate.noSignIn(name))
    throw new Error(words.main.app.workspaceUpdate.unreachable(name))
  }
  if (ran.code === null) throw new Error(words.main.app.workspaceUpdate.tooLong(name))
  const said = lastWords(ran.stderr)
  throw new Error(said === undefined ? words.main.app.workspaceUpdate.failed(name) : problemOf(said, name))
}

/**
 * A 0.1.0 workspace's updater tries a download once, and a flaky network there (a DNS server that drops some lookups, as
 * runner-1's did) fails it often: the window asks again, twice at most. Its installed release is unchanged each time.
 * Later updaters try again themselves.
 */
const TRIES = 3
/** How long the newest release's manifest is kept: asked of GitHub a few minutes apart at most. */
const KEPT = 10 * 60_000

const later = (left: string, right: string) => {
  const a = left.split('.').map(Number)
  const b = right.split('.').map(Number)
  for (let index = 0; index < 3; index++) if ((a[index] ?? 0) !== (b[index] ?? 0)) return (a[index] ?? 0) > (b[index] ?? 0)
  return false
}

/** What the workspace says it runs (`release-info --json`). */
interface Installed {
  readonly version: string
  readonly apiVersion: number
  readonly storage: string
  readonly arch: 'x64' | 'arm64'
}
const installedIn = (stdout: string): Installed | undefined => {
  const info = resultIn(stdout)
  const { version, apiVersion, storage, arch } = info ?? {}
  if (typeof version !== 'string' || typeof apiVersion !== 'number' || typeof storage !== 'string' || (arch !== 'x64' && arch !== 'arm64'))
    return undefined
  return { version, apiVersion, storage, arch }
}

/**
 * What updating from what the workspace runs to the newest release changes: nothing where it's no newer; an API this app
 * doesn't speak; or, where its API or storage format differs from the workspace's (the updater's own `compatible`), its data.
 */
export const changeOf = (
  installed: Omit<Installed, 'arch'>,
  newest: Pick<HostRelease, 'version' | 'apiVersion' | 'storage'>,
  apiVersion = API_VERSION,
) => {
  const check = (change: WorkspaceUpdateCheck['change']): WorkspaceUpdateCheck => ({ from: installed.version, to: newest.version, change })
  if (!later(newest.version, installed.version)) return check('none')
  if (newest.apiVersion !== apiVersion) return check('api')
  return check(newest.apiVersion !== installed.apiVersion || newest.storage !== installed.storage ? 'data' : 'none')
}

/** Why the window doesn't update a workspace to a release of another API, and what to do. */
export const apiLine = (check: WorkspaceUpdateCheck, newest: number, name: string, apiVersion = API_VERSION) =>
  newest > apiVersion
    ? words.main.app.workspaceUpdate.releaseNeedsNewerApp(check.to, name)
    : words.main.app.workspaceUpdate.releaseTooOld(check.to, name)

/** Why the workspace couldn't be asked what it runs, as the window says it in a line. */
const unasked = (ran: Ran, name: string) => {
  if (ran.code === 255)
    return /Permission denied|Authentication failed|no supported authentication methods/i.test(ran.stderr)
      ? words.main.app.workspaceUpdate.noSignIn(name)
      : words.main.app.workspaceUpdate.unreachable(name)
  return words.main.app.workspaceUpdate.versionUnsaid(name)
}
const downloadFailed = (ran: Ran) =>
  ran.code !== 0 && ran.code !== 255 && ran.code !== null && /could not be downloaded completely/.test(ran.stderr)

export const workspaceUpdates = ({
  run,
  program,
  wsl,
  latest,
  signal,
  log,
  claim,
  apiVersion = API_VERSION,
}: {
  /** Runs a program by its path. */
  readonly run: (program: string, args: ReadonlyArray<string>, options: RunOptions) => Promise<Ran>
  /** The ssh the window's own connection runs (transport-node's sshProgram), so the update reaches the workspace as it does. */
  readonly program: string
  /** wsl.exe, for a workspace in a distro: none off Windows. */
  readonly wsl?: string
  /** The newest host release for an architecture, authenticated under the pinned keys (release.ts's findRelease). */
  readonly latest: (arch: 'x64' | 'arm64', signal: AbortSignal) => Promise<HostRelease>
  readonly signal: AbortSignal
  /** The app's log: what the workspace's updater said, in full, where it didn't update. */
  readonly log?: (line: string) => void
  /**
   * Makes the person's window the owner of a workspace it updated over SSH, where it isn't yet (owner.ts): its service
   * stops once more for it, and the window reconnects as the person. It never throws.
   */
  readonly claim?: (workspace: SshRemoteWorkspace, signal: AbortSignal) => Promise<unknown>
  /** The API version this app speaks. */
  readonly apiVersion?: number
}) => {
  const running = new Map<string, Promise<WorkspaceUpdated>>()
  const newest = new Map<string, { readonly at: number; readonly release: Promise<HostRelease> }>()
  const newestFor = (arch: 'x64' | 'arm64') => {
    const kept = newest.get(arch)
    if (kept !== undefined && Date.now() - kept.at < KEPT) return kept.release
    const release = latest(arch, AbortSignal.any([signal, AbortSignal.timeout(20_000)]))
    newest.set(arch, { at: Date.now(), release })
    // A failed look isn't kept: the next asks again.
    release.catch(() => {
      if (newest.get(arch)?.release === release) newest.delete(arch)
    })
    return release
  }
  /** How the workspace is reached to update it: its program, arguments and environment. */
  const through = (workspace: UpdatableWorkspace) => {
    if (workspace.wsl === undefined)
      return {
        program,
        info: sshReleaseInfoArguments(workspace.ssh),
        update: (allow: boolean) => sshUpdateArguments(workspace.ssh, allow),
        environment: undefined,
      }
    if (wsl === undefined) throw new Error(words.main.app.workspaceUpdate.unreachable(workspace.name))
    return {
      program: wsl,
      info: wslReleaseInfoArguments(workspace.wsl),
      update: (allow: boolean) => wslUpdateArguments(workspace.wsl, allow),
      environment: wslEnvironment(process.env),
    }
  }
  /** What updating the workspace changes, with the newest release's API version, for saying why where it's another. */
  const look = async (workspace: UpdatableWorkspace) => {
    const way = through(workspace)
    const ran = await run(way.program, way.info, {
      signal,
      timeout: 60_000,
      ...(way.environment === undefined ? {} : { environment: way.environment }),
    })
    const installed = ran.code === 0 ? installedIn(ran.stdout) : undefined
    if (installed === undefined) throw new Error(unasked(ran, workspace.name))
    const release = await newestFor(installed.arch)
    return { check: changeOf(installed, release, apiVersion), api: release.apiVersion }
  }
  return {
    check: async (workspace: UpdatableWorkspace): Promise<WorkspaceUpdateCheck> => (await look(workspace)).check,
    update: (workspace: UpdatableWorkspace, accept?: string): Promise<WorkspaceUpdated> => {
      const under = running.get(workspace.workspaceId)
      if (under !== undefined) return under
      const way = through(workspace)
      const attempt = async (args: ReadonlyArray<string>, tried: number): Promise<WorkspaceUpdated> => {
        const ran = await run(way.program, args, {
          signal,
          timeout: LONGEST,
          ...(way.environment === undefined ? {} : { environment: way.environment }),
        })
        if (ran.code !== 0)
          log?.(`Updating ${workspace.name} stopped (exit ${ran.code ?? 'timed out'}): ${ran.stderr.trim().slice(-2_000)}`)
        if (downloadFailed(ran) && tried < TRIES && !signal.aborted) return attempt(args, tried + 1)
        return updatedFrom(ran, workspace.name)
      }
      const one = (async (): Promise<WorkspaceUpdated> => {
        // Where it can't be looked at first, the update goes as it would, and the workspace's updater refuses a new format itself.
        const looked = await look(workspace).catch((error: unknown) => {
          log?.(`What updating ${workspace.name} changes couldn’t be found out: ${error instanceof Error ? error.message : String(error)}`)
          return undefined
        })
        const check = looked?.check
        if (looked !== undefined && check?.change === 'api') throw new Error(apiLine(looked.check, looked.api, workspace.name, apiVersion))
        if (check?.change === 'data' && accept !== check.to) return { state: 'confirm', check }
        const updated = await attempt(way.update(check?.change === 'data'), 1)
        if (updated.state === 'applied' && workspace.ssh !== undefined) await claim?.(workspace, signal)
        return updated
      })().finally(() => running.delete(workspace.workspaceId))
      running.set(workspace.workspaceId, one)
      return one
    },
  }
}
