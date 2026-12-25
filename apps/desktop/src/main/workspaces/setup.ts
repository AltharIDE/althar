import { createHash } from 'node:crypto'
import { spawn } from 'node:child_process'
import { createWriteStream } from 'node:fs'
import * as fs from 'node:fs/promises'
import { homedir, tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { Readable } from 'node:stream'
import { pipeline } from 'node:stream/promises'

import { isWslTarget as wslNameOk, sshArguments, sshEnvironment, wslEnvironment, wslProgram, wslText } from '@althar/transport-node'
import { words } from '@althar/words'

import script from '../../../../host/bootstrap/ssh.sh?raw'
import {
  isWslTarget,
  SETUP_STEPS,
  type WorkspaceSetup,
  type SetupAction,
  type SetupStep,
  type SetupTarget,
  type SshWorkspaceTarget,
  type WslWorkspaceTarget,
} from '../../workspaces/workspaces'
import { ReleaseProblem, type HostRelease } from './release'
import { withSystemd, wslBootstrap, wslCopyIn, wslLogin, wslRoot, wslTroubleOf } from './wsl/wslSetup'

/*
 * Setting a workspace up over SSH, as the host's bootstrap protocol has it (apps/host/bootstrap/README.md): the person's
 * own OpenSSH reaches the server and pipes it ssh.sh, which looks the server over, takes the verified release and
 * hands it to a setup that runs there on its own, under systemd, writing where it got to. This follows that setup,
 * by asking its status, until the workspace is running. So a dropped connection, a sleeping computer or a quit Althar
 * leaves it going or resumable: each step is safe to run again, and Try again starts again from where it stopped.
 *
 * In a WSL distro on this PC the same protocol runs through wsl.exe, as the distro's user, after wsl.sh has made it ready
 * as root (wsl/wslSetup.ts): there's no key to trust, Althar keeps the distro running while it works, and what a server's
 * administrator does by hand (systemd, lingering) it does itself, saying so.
 *
 * One setup at a time, for the whole app; where it got to is kept in the profile, so a restart of Althar opens on it.
 * Every call answers at once; the work goes on behind, and each change is told to every window.
 */

export interface Ran {
  readonly code: number | null
  readonly stdout: string
  readonly stderr: string
  /** Stopped at its deadline: whatever code it then exited with (OpenSSH says 255) is the deadline's, not its own. */
  readonly timedOut?: boolean
}
export interface RunOptions {
  readonly input?: string
  /** Its environment, where it isn't OpenSSH's (sshEnvironment's): wsl.exe's, told to speak UTF-8. */
  readonly environment?: NodeJS.ProcessEnv
  /** Each line of its output, as it comes. */
  readonly line?: (line: string) => void
  readonly signal: AbortSignal
  readonly timeout: number
}
export interface SetupSystem {
  /** Runs one of OpenSSH's programs, by its name (ssh, ssh-keyscan, ssh-add, sftp). */
  readonly run: (program: 'ssh' | 'ssh-keyscan' | 'ssh-add' | 'sftp', args: ReadonlyArray<string>, options: RunOptions) => Promise<Ran>
  readonly release: (arch: string, signal: AbortSignal) => Promise<HostRelease>
  /** The release's archive, fetched here into `to` and checked against its digest. */
  readonly fetchArchive: (release: HostRelease, to: string, progress: (bytes: number) => void, signal: AbortSignal) => Promise<void>
  readonly readFile: (path: string) => Promise<string | null>
  readonly writeFile: (path: string, text: string | null) => Promise<void>
  readonly appendFile: (path: string, text: string) => Promise<void>
  readonly wait: (ms: number, signal: AbortSignal) => Promise<void>
  readonly home: string
  /** A new folder only this user can open, for one attempt's archive; `remove` takes it and all in it away. */
  readonly scratch: () => Promise<{ readonly path: string; readonly remove: () => Promise<void> }>
  /** WSL's wsl.exe, by its arguments, for a setup in a distro; none off Windows. */
  readonly wsl?: (args: ReadonlyArray<string>, options: RunOptions) => Promise<Ran>
  /** Keeps a distro running while Althar is open, from the setup's start: WSL stops one as its last process ends. */
  readonly keep?: (distro: string) => void
  /** Lets a distro go, its keeper stopped: before Althar stops the distro itself, so the next keep starts a new one. */
  readonly letGo?: (distro: string) => void
  /**
   * Makes the person's window the owner of the workspace set up over SSH, once it answers and before the window connects
   * (owner.ts): its service stops a moment for it. It never throws.
   */
  readonly claim?: (target: SshWorkspaceTarget, workspaceId: string, signal: AbortSignal) => Promise<unknown>
}

/** What a setup keeps across a restart of Althar: where, how far, and what it learnt on the way. */
interface Saved {
  readonly target: SetupTarget
  readonly at: number
  readonly madeUser: boolean
  readonly upload: boolean
  readonly linger?: string
  readonly systemd?: boolean
  readonly version?: string
  readonly identity?: WorkspaceSetup['identity']
}

/** A step that stopped, with the code the window words. */
class Stopped extends Error {
  constructor(
    readonly code: string,
    readonly step: number,
  ) {
    super(code)
  }
}
/** The connection went under it: it reconnects, and the server goes on meanwhile. */
class Dropped extends Error {}
/** The server's key, seen for the first time: the person's to trust. */
class Unknown extends Error {
  constructor(readonly key: { host: string; type: string; fingerprint: string; file: string; line: string }) {
    super('Unknown host key')
  }
}

type Event = Readonly<Record<string, unknown>> & { readonly step: string; readonly state: string }
const quote = (value: string) => `'${value.replaceAll("'", "'\\''")}'`
const hostOf = (target: string) => target.split('@').at(-1) ?? target
const indexOf = (step: unknown) => Math.max(0, SETUP_STEPS.indexOf(step as SetupStep))
const fingerprintOf = (blob: string) =>
  `SHA256:${createHash('sha256').update(Buffer.from(blob, 'base64')).digest('base64').replace(/=+$/, '')}`
/**
 * The fingerprint of the key a login finished with, from ssh -v's log, or undefined where it can't be told for sure.
 * OpenSSH logs "Server accepts key" when the server would take a key, before it signs with it; where signing fails it
 * offers the next. So it's the last key accepted before authentication succeeded over publickey, with no signing
 * failure after it. A login that needed more than one (partial success) or ended otherwise isn't read.
 */
export const loggedInWith = (log: string): string | undefined => {
  const lines = log.split(/\r?\n/)
  const succeeded = lines.findIndex(
    (line) => /Authentication succeeded \(publickey\)/.test(line) || /Authenticated to .* using "publickey"/.test(line),
  )
  if (succeeded === -1) return undefined
  const before = lines.slice(0, succeeded)
  if (before.some((line) => /partial success/i.test(line))) return undefined
  let at = -1
  for (const [index, line] of before.entries()) if (/Server accepts key:/.test(line)) at = index
  if (at === -1) return undefined
  if (before.slice(at + 1).some((line) => /signing failed|sign_and_send_pubkey/.test(line))) return undefined
  return /(SHA256:[A-Za-z0-9+/]+)/.exec(before[at]!)?.[1]
}
const eventsIn = (text: string): Event[] =>
  text.split('\n').flatMap((line) => {
    try {
      const value: unknown = JSON.parse(line)
      return typeof value === 'object' && value !== null && 'step' in value && 'state' in value ? [value as Event] : []
    } catch {
      return []
    }
  })
/** The last thing SSH said that isn't its own chatter, for What it ran. */
const lastWords = (stderr: string) =>
  stderr
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line !== '' && !line.startsWith('debug') && !line.startsWith('Warning: Permanently'))
    .at(-1)
    ?.slice(0, 300)

/** Codes no Try again can help with: the server itself can't run a workspace. */
export const FINAL = new Set(['UnsupportedOS', 'UnsupportedArchitecture', 'NoSystemd', 'AccountConflict', 'NoRelease', 'NeedsNewerApp'])
/** In a distro, systemd off is Althar's to turn on (`systemd`), and a distro gone or WSL not there no Try again helps. */
const FINAL_IN_WSL = new Set([
  'UnsupportedArchitecture',
  'NoSystemd',
  'SystemdPending',
  'AccountConflict',
  'NoRelease',
  'NeedsNewerApp',
  'WslNotInstalled',
])
/** Whether no Try again can help with what stopped a setup on `target`. */
export const isFinal = (target: SetupTarget, problem: string | undefined) => (isWslTarget(target) ? FINAL_IN_WSL : FINAL).has(problem ?? '')

export const workspaceSetups = (system: SetupSystem, changed: (setup: WorkspaceSetup | null) => void) => {
  let setup: WorkspaceSetup | null = null
  let running: AbortController | null = null
  // The person asked for systemd in the distro: the next run turns it on and starts the distro again first.
  let systemdWanted = false
  // The key a run stopped on, for the person to trust: theirs to answer for that run only.
  let pendingKey: { file: string; line: string; run: AbortController } | null = null
  let saved = ''
  const savedAt = join(system.home, 'home-setup.json')
  let ready: Promise<void> = system
    .readFile(savedAt)
    .then((text) => {
      if (text === null || setup !== null) return
      const read = JSON.parse(text) as Saved & { readonly identity?: { readonly homeId?: string } }
      // One saved before workspaces were called so names its workspace's id `homeId`.
      const value: Saved =
        typeof read.identity?.homeId === 'string'
          ? { ...read, identity: { workspaceId: read.identity.homeId, hostDeviceId: read.identity.hostDeviceId } }
          : read
      const where = value.target as Partial<SshWorkspaceTarget & WslWorkspaceTarget> | undefined
      if ((typeof where?.target !== 'string' && typeof where?.distro !== 'string') || typeof value.at !== 'number') return
      saved = text
      setup = {
        ...value,
        phase: 'stopped',
        log: [isWslTarget(value.target) ? words.main.app.setup.wsl.quitPartway : words.main.app.setup.quitPartway],
      }
      changed(setup)
    })
    .catch(() => undefined)

  const persist = () => {
    const next =
      setup === null
        ? ''
        : JSON.stringify({
            target: setup.target,
            at: setup.at,
            madeUser: setup.madeUser,
            upload: setup.upload,
            ...(setup.linger === undefined ? {} : { linger: setup.linger }),
            ...(setup.systemd === undefined ? {} : { systemd: setup.systemd }),
            ...(setup.version === undefined ? {} : { version: setup.version }),
            ...(setup.identity === undefined ? {} : { identity: setup.identity }),
          } satisfies Saved)
    if (next === saved) return
    saved = next
    ready = ready.then(() => system.writeFile(savedAt, next === '' ? null : next)).catch(() => undefined)
  }

  /** One run of the setup: everything it changes is dropped once it's stopped or replaced. */
  const drive = () => {
    running?.abort()
    const stop = new AbortController()
    running = stop
    const { signal } = stop
    const set = (next: Partial<WorkspaceSetup>) => {
      if (signal.aborted || setup === null) return
      setup = { ...setup, ...next }
      changed(setup)
      persist()
    }
    const say = (line: string) => setup !== null && set({ log: [...setup.log, line].slice(-200) })
    const advance = (step: number) => setup !== null && step > setup.at && set({ at: step })
    let drops = 0
    // Reached once in this run: a connection failing after that dropped, rather than never answered.
    let reached = false
    let turningOn = systemdWanted
    systemdWanted = false
    /** The SSH target, where the setup is a server's: the steps only a server has never run for a distro. */
    const sshTarget = (): SshWorkspaceTarget => {
      const target = setup!.target
      if (isWslTarget(target)) throw new Stopped('InvalidRequest', setup!.at)
      return target
    }

    /** wsl.exe, run in this run: where it never reached the distro's sh, WSL's own trouble, by its code. */
    const wsl = async (args: ReadonlyArray<string>, options: Omit<RunOptions, 'signal'>) => {
      if (system.wsl === undefined) throw new Stopped('WslNotInstalled', 0)
      const ran = await system.wsl(args, { ...options, signal })
      if (signal.aborted) throw signal.reason
      if (ran.code !== 0 && eventsIn(ran.stdout).length === 0) {
        const said = lastWords(wslText(ran.stderr).replaceAll('\0', ''))
        if (said !== undefined) say(said)
        const trouble = wslTroubleOf(ran.stderr, ran.stdout)
        if (trouble !== undefined) throw new Stopped(trouble, 0)
      }
      return ran
    }

    const sshArgs = (target: SshWorkspaceTarget, verbose = false) => {
      sshArguments(target)
      return [
        '-T',
        ...(verbose ? ['-v'] : []),
        '-oBatchMode=yes',
        '-oStrictHostKeyChecking=yes',
        '-oForwardAgent=no',
        '-oClearAllForwardings=yes',
        '-oControlMaster=no',
        '-oControlPath=none',
        '-oConnectTimeout=20',
        '-oServerAliveInterval=15',
        '-oServerAliveCountMax=3',
        '-oRequestTTY=no',
        ...(target.configFile === undefined ? [] : ['-F', target.configFile]),
        ...(target.port === undefined ? [] : ['-p', String(target.port)]),
        '--',
        target.target,
      ]
    }

    /** ssh.sh, piped to the server's sh, with one operation: its events as they come, and how it ended. */
    const bootstrap = async (
      operation: string,
      args: ReadonlyArray<string>,
      { verbose = false, timeout = 60_000, event }: { verbose?: boolean; timeout?: number; event?: (event: Event) => void } = {},
    ) => {
      const target = setup!.target
      const lines =
        event === undefined
          ? {}
          : {
              line: (line: string) => {
                for (const one of eventsIn(line)) event(one)
              },
            }
      if (isWslTarget(target)) {
        const piped = wslBootstrap(target, operation, args)
        const ran = await wsl(piped.args, { input: piped.input, timeout, ...lines })
        const events = eventsIn(ran.stdout)
        // Its sh ended before the script said anything: it was stopped under it, or never ran.
        if (ran.code !== 0 && events.length === 0) {
          if (drops > 0 || reached) throw new Dropped()
          throw new Stopped('WslWontStart', 0)
        }
        return { ...ran, events }
      }
      const ran = await system.run('ssh', [...sshArgs(target, verbose), `sh -s -- ${[operation, ...args].map(quote).join(' ')}`], {
        input: script,
        signal,
        timeout,
        ...lines,
      })
      if (signal.aborted) throw signal.reason
      const events = eventsIn(ran.stdout)
      // OpenSSH's own failure, before or under the script.
      if (ran.code === 255 && !events.some((one) => one.state === 'failed')) {
        const said = lastWords(ran.stderr)
        if (said !== undefined) say(said)
        if (/HOST IDENTIFICATION HAS CHANGED/i.test(ran.stderr)) throw new Stopped('HostKeyChanged', 0)
        if (/Host key verification failed|No .*host key is known/i.test(ran.stderr)) throw new Unknown(await scan(target))
        if (/Permission denied|Authentication failed|no supported authentication methods/i.test(ran.stderr))
          throw new Stopped('AuthFailed', 0)
        if (events.length > 0 || drops > 0 || reached) throw new Dropped()
        throw new Stopped('Unreachable', 0)
      }
      return { ...ran, events }
    }
    const failedIn = (events: ReadonlyArray<Event>) => {
      const failed = events.find((one) => one.state === 'failed')
      if (failed !== undefined) throw new Stopped(typeof failed.code === 'string' ? failed.code : 'InstallFailed', indexOf(failed.step))
    }

    /** What OpenSSH makes of the target: the host it reaches, its port, where it keeps known keys. */
    const resolve = async (target: SshWorkspaceTarget) => {
      const ran = await system.run(
        'ssh',
        [
          '-G',
          ...(target.configFile === undefined ? [] : ['-F', target.configFile]),
          ...(target.port === undefined ? [] : ['-p', String(target.port)]),
          '--',
          target.target,
        ],
        { signal, timeout: 10_000 },
      )
      const said = (key: string) =>
        ran.stdout
          .split('\n')
          .filter((line) => line.toLowerCase().startsWith(`${key} `))
          .map((line) => line.slice(key.length + 1).trim())
      const expand = (path: string) => (path.startsWith('~/') ? join(homedir(), path.slice(2)) : path)
      return {
        host: said('hostname')[0] ?? hostOf(target.target),
        port: Number(said('port')[0] ?? '22'),
        alias: said('hostkeyalias')[0],
        known: expand((said('userknownhostsfile')[0] ?? '~/.ssh/known_hosts').split(/\s+/)[0]!),
        identities: said('identityfile').map(expand),
      }
    }

    /** The server's own key, read the first time, for the person to compare. */
    const scan = async (target: SshWorkspaceTarget) => {
      const where = await resolve(target)
      const ran = await system.run('ssh-keyscan', ['-T', '10', '-p', String(where.port), '-t', 'ed25519,ecdsa,rsa', where.host], {
        signal,
        timeout: 20_000,
      })
      const keys = ran.stdout
        .split('\n')
        .map((line) => line.trim().split(/\s+/))
        .filter((parts) => parts.length >= 3 && !parts[0]!.startsWith('#'))
      const key = keys.find((parts) => parts[1] === 'ssh-ed25519') ?? keys.find((parts) => parts[1]!.startsWith('ecdsa-')) ?? keys[0]
      if (key === undefined) throw new Stopped('KeyScanFailed', 0)
      const name = where.alias ?? (where.port === 22 ? where.host : `[${where.host}]:${where.port}`)
      return {
        host: where.host,
        type: key[1] === 'ssh-ed25519' ? 'ED25519' : key[1]!.startsWith('ecdsa-') ? 'ECDSA' : 'RSA',
        fingerprint: fingerprintOf(key[2]!),
        file: where.known,
        line: `${name} ${key[1]} ${key[2]}`,
      }
    }

    /** The public key the server took, from what OpenSSH said: the one to give the user Althar makes. */
    const acceptedKey = async (stderr: string) => {
      const fingerprint = loggedInWith(stderr)
      const where = await resolve(sshTarget())
      const agent = await system.run('ssh-add', ['-L'], { signal, timeout: 10_000 }).catch(() => ({ stdout: '' }))
      const files = await Promise.all(where.identities.map((path) => system.readFile(`${path}.pub`).catch(() => null)))
      const keys = [agent.stdout, ...files]
        .flatMap((text) => (text ?? '').split('\n'))
        .map((line) => line.trim().split(/\s+/))
        .filter((parts) => parts.length >= 2 && /^(ssh-ed25519|ssh-rsa|ecdsa-sha2-nistp(256|384|521))$/.test(parts[0]!))
      // Only the key that logged in: any other may be one this computer can't log in with as althar.
      const key = fingerprint === undefined ? undefined : keys.find((parts) => fingerprintOf(parts[1]!) === fingerprint)
      if (key === undefined) throw new Stopped('NoPublicKey', 1)
      return `${key[0]} ${key[1]}`
    }

    /** Reach the server and look it over: what it is, and whether it can be a workspace. */
    const look = async () => {
      const target = setup!.target
      if (!isWslTarget(target) && !setup!.log.at(-1)?.startsWith(`$ ssh ${target.target}`)) say(`$ ssh ${target.target}`)
      const ran = await bootstrap('probe', ['1'], {
        verbose: true,
        event: (one) => {
          if (one.step === 'reach' && one.state === 'done') advance(1)
        },
      })
      advance(1)
      failedIn(ran.events)
      const found = ran.events.find((one) => one.step === 'look' && one.state === 'done')
      if (found === undefined) throw new Stopped('Unreachable', 0)
      reached = true
      const facts = {
        arch: typeof found.arch === 'string' ? found.arch : 'x64',
        freeKiB: typeof found.freeKiB === 'number' ? found.freeKiB : 0,
        git: found.git === true,
      }
      const action = found.action as Record<string, unknown> | undefined
      set({
        facts,
        ...(action?.code === 'LingerOff' && typeof action.command === 'string' ? { linger: `sudo ${action.command}` } : {}),
      })
      say(words.main.app.setup.facts(facts.arch, Math.round(facts.freeKiB / 1_048_576), facts.git))
      return { root: found.root === true, stderr: ran.stderr, arch: facts.arch }
    }

    /** Logged in as root: the workspace gets a user of its own, althar, with this computer's key, and is reached as it. */
    const makeUser = async (stderr: string) => {
      const key = await acceptedKey(stderr)
      say(words.main.app.setup.makeUser)
      const ran = await bootstrap('root-login', [key])
      const failed = ran.events.find((one) => one.state === 'failed')
      if (failed !== undefined) throw new Stopped(typeof failed.code === 'string' ? failed.code : 'AccountCreationFailed', 1)
      if (!ran.events.some((one) => one.step === 'setup' && one.state === 'done' && one.login === 'althar'))
        throw new Stopped('AccountCreationFailed', 1)
      const own = { ...sshTarget(), target: `althar@${hostOf(sshTarget().target)}` }
      set({ target: own, madeUser: true })
      say(`$ ssh ${own.target}  ${words.main.app.setup.asAlthar}`)
    }

    /**
     * In a distro, before it's looked over: started and kept running while Althar is open, systemd there, and the
     * user's manager lingering, so the workspace runs while the distro does; `althar` made where the default is root.
     */
    const prepare = async (target: WslWorkspaceTarget) => {
      const reach = `$ wsl --distribution ${target.distro}${target.user === undefined ? '' : ` --user ${target.user}`}`
      if (setup!.log.at(-1) !== reach) say(reach)
      system.keep?.(target.distro)
      // A distro started cold takes a while, its systemd with it.
      const who = await wsl(wslLogin(target), { timeout: 120_000 })
      const [login, uid] = who.stdout
        .trim()
        .split(/\r?\n/)
        .map((line) => line.trim())
      if (who.code !== 0 || login === undefined || uid === undefined || !/^\d+$/.test(uid)) throw new Stopped('WslWontStart', 0)
      advance(1)
      reached = true
      const root = uid === '0'
      if (root) say(words.main.app.setup.wsl.account)
      const piped = wslRoot(target, 'prepare', [root ? 'root' : login])
      const ran = await wsl(piped.args, { input: piped.input, timeout: 60_000 })
      const failed = eventsIn(ran.stdout).find((one) => one.state === 'failed')
      if (failed !== undefined) throw new Stopped(typeof failed.code === 'string' ? failed.code : 'NoUserManager', 1)
      const ready = eventsIn(ran.stdout).find((one) => one.step === 'look' && one.state === 'done')
      if (ready === undefined || typeof ready.login !== 'string') throw new Stopped(ran.code === 0 ? 'NoUserManager' : 'WslWontStart', 1)
      if (ready.login !== login) {
        set({ target: { distro: target.distro, user: ready.login }, madeUser: true })
        say(`$ wsl --distribution ${target.distro} --user ${ready.login}  ${words.main.app.setup.asAlthar}`)
      }
      say(words.main.app.setup.wsl.linger(ready.login))
    }

    /** systemd turned on in the distro's /etc/wsl.conf, and the distro started again with it, as the person asked. */
    const turnOnSystemd = async (target: WslWorkspaceTarget) => {
      say(words.main.app.setup.wsl.systemd(target.distro))
      const read = wslRoot(target, 'wsl-conf')
      const conf = await wsl(read.args, { input: read.input, timeout: 120_000 })
      if (conf.code !== 0) throw new Stopped('WslWontStart', 1)
      const written = wslRoot(target, 'systemd', [Buffer.from(withSystemd(conf.stdout)).toString('base64')])
      const ran = await wsl(written.args, { input: written.input, timeout: 60_000 })
      const failed = eventsIn(ran.stdout).find((one) => one.state === 'failed')
      if (failed !== undefined) throw new Stopped(typeof failed.code === 'string' ? failed.code : 'NoSystemd', 1)
      if (!eventsIn(ran.stdout).some((one) => one.step === 'setup' && one.state === 'done')) throw new Stopped('NoSystemd', 1)
      say(`$ wsl --terminate ${target.distro}`)
      // Its keeper goes with the distro: let go first, so prepare's keep starts one for the distro started again.
      system.letGo?.(target.distro)
      await wsl(['--terminate', target.distro], { timeout: 60_000 })
      set({ systemd: true })
    }

    /** How the setup stands on the server: none yet, its transfer, or the host's own setup and its state. */
    const status = async () => {
      const ran = await bootstrap('status', [], { timeout: 30_000 })
      try {
        const value = JSON.parse(ran.stdout.trim()) as { state?: unknown; events?: unknown } | null
        if (typeof value === 'object' && value !== null && typeof value.state === 'string' && Array.isArray(value.events))
          return { kind: 'host' as const, state: value.state, events: eventsIn(value.events.map((one) => JSON.stringify(one)).join('\n')) }
      } catch {
        // Not the host's status: the transfer's events, or nothing yet.
      }
      if (ran.events.some((one) => one.code === 'SetupNotFound')) return { kind: 'none' as const }
      return { kind: 'transfer' as const, events: ran.events }
    }

    /** The release to install, found and checked once a run: before anything changes on the server. */
    let found: HostRelease | undefined
    const releaseFor = async (arch: string) => {
      if (found !== undefined) return found
      try {
        found = await system.release(arch, signal)
      } catch (error) {
        if (signal.aborted) throw signal.reason
        throw new Stopped(error instanceof ReleaseProblem ? error.code : 'ReleaseRejected', 2)
      }
      set({ version: found.version })
      return found
    }

    /** Get althar-host onto the server: downloaded there, or sent from here; it ends with the setup going on its own. */
    const get = async (arch: string) => {
      advance(2)
      const release = await releaseFor(arch)
      set({ progress: { bytes: 0, total: release.bytes } })
      const signed = [release.sha256, String(release.bytes), String(release.unpackedBytes)]
      const trust = [Buffer.from(release.envelope).toString('base64'), Buffer.from(release.key).toString('base64')]
      const install = async (method: 'download' | 'upload', source: string) => {
        let detached = false
        const ran = await bootstrap('install', [method, ...signed, source, ...trust], {
          timeout: 15 * 60_000,
          event: (one) => {
            if (one.step === 'get' && typeof one.bytes === 'number' && typeof one.totalBytes === 'number')
              set({ progress: { bytes: one.bytes, total: one.totalBytes } })
            if (one.step === 'get' && one.state === 'done') {
              say(words.main.app.setup.checked(release.version))
              advance(3)
            }
            if (one.step === 'setup' && one.state === 'started' && one.detached === true) detached = true
          },
        })
        for (const one of ran.events) if (one.step === 'setup' && one.state === 'started' && one.detached === true) detached = true
        failedIn(ran.events)
        if (!detached) throw new Dropped()
      }
      const inWsl = isWslTarget(setup!.target)
      if (!setup!.upload) {
        say(inWsl ? words.main.app.setup.wsl.downloading(release.version) : words.main.app.setup.downloading(release.version))
        return install('download', release.url)
      }
      say(inWsl ? words.main.app.setup.wsl.copying(release.version) : words.main.app.setup.sending(release.version))
      const prepared = await bootstrap('prepare-upload', signed.slice(1))
      failedIn(prepared.events)
      const started = prepared.events.find((one) => one.step === 'get' && one.state === 'started')
      if (typeof started?.uploadId !== 'string' || typeof started.uploadPath !== 'string' || /["\n]/.test(started.uploadPath))
        throw new Stopped('CannotDownload', 2)
      // A folder of this attempt's own: nothing else's file is written through, and it goes however this ends.
      const scratch = await system.scratch().catch(() => {
        throw new Stopped('UploadFailed', 2)
      })
      try {
        const file = join(scratch.path, 'althar-host.tar.gz')
        try {
          await system.fetchArchive(
            release,
            file,
            (bytes) => set({ progress: { bytes: Math.round(bytes / 2), total: release.bytes } }),
            signal,
          )
        } catch {
          if (signal.aborted) throw signal.reason
          throw new Stopped('UploadFailed', 2)
        }
        const target = setup!.target
        if (isWslTarget(target)) {
          // Through /mnt, where the distro reaches this PC's disk: no transfer of its own to drop.
          const copied = await wsl(wslCopyIn(target, file, started.uploadPath), { timeout: 15 * 60_000 })
          if (copied.code !== 0) throw new Stopped('UploadFailed', 2)
          set({ progress: { bytes: release.bytes, total: release.bytes } })
          return install('upload', started.uploadId)
        }
        const sent = await system.run(
          'sftp',
          [
            '-b',
            '-',
            '-oBatchMode=yes',
            '-oStrictHostKeyChecking=yes',
            '-oConnectTimeout=20',
            ...(target.configFile === undefined ? [] : ['-F', target.configFile]),
            ...(target.port === undefined ? [] : ['-P', String(target.port)]),
            target.target,
          ],
          { input: `put "${file}" "${started.uploadPath}"\n`, signal, timeout: 15 * 60_000 },
        )
        if (signal.aborted) throw signal.reason
        if (sent.code !== 0) throw new Dropped()
      } finally {
        await scratch.remove().catch(() => undefined)
      }
      set({ progress: { bytes: release.bytes, total: release.bytes } })
      return install('upload', started.uploadId)
    }

    /**
     * A transfer the server is running already, from a run the connection dropped under or another window's: followed
     * by its journal until it's staged, it ends, or it stops moving (its process gone, so the lock is free again).
     */
    const watch = async () => {
      let last = ''
      let still = 0
      for (;;) {
        const now = await status()
        if (now.kind === 'host') return 'staged' as const
        if (now.kind === 'none') return 'ended' as const
        // It failed there (couldn't download, didn't match): that's the setup's trouble, with its own way out.
        failedIn(now.events)
        const moved = [...now.events].reverse().find((one) => one.step === 'get' && typeof one.bytes === 'number')
        if (moved !== undefined && typeof moved.totalBytes === 'number')
          set({ progress: { bytes: moved.bytes as number, total: moved.totalBytes } })
        const seen = JSON.stringify(now.events.at(-1) ?? null)
        if (seen !== last) {
          last = seen
          still = 0
        } else if (++still > 40) return 'ended' as const
        await system.wait(1500, signal)
      }
    }

    /** Get it there, or follow the transfer that holds the server's lock, until it's staged. */
    const transfer = async (arch: string) => {
      for (let held = 0; ; held++) {
        try {
          return await get(arch)
        } catch (error) {
          if (!(error instanceof Stopped) || error.code !== 'LockHeld' || held >= 3) throw error
        }
        say(words.main.app.setup.followingTransfer)
        if ((await watch()) === 'staged') return
      }
    }

    /** Follow the setup the server runs on its own, step by step, until the workspace answers. */
    const follow = async () => {
      advance(3)
      const said = new Set<string>()
      let resumed = false
      let absent = 0
      for (;;) {
        const now = await status()
        if (now.kind === 'none') throw new Stopped('SetupNotFound', setup!.at)
        if (now.kind === 'transfer') {
          // Staged and then not: the transfer's own end, where it has one, else it never got going.
          failedIn(now.events)
          if (++absent > 20) throw new Stopped('SetupLaunchFailed', 3)
        }
        if (now.kind === 'host') {
          for (const one of now.events) {
            const key = `${one.step}:${one.state}`
            if (one.state !== 'done' || said.has(key)) continue
            said.add(key)
            if (one.step === 'setup') {
              // The bootstrap protocol's events say a workspace's id by its key from before, as a host of any release does.
              say(words.main.app.setup.newWorkspace(typeof one.homeId === 'string' ? `${one.homeId.slice(0, 13)}…` : ''))
              advance(4)
            }
            if (one.step === 'start') {
              say('systemctl --user enable --now althar-host.service')
              advance(5)
            }
          }
          if (now.state === 'done') {
            // The workspace it made, as it says: the one the window connects to must be it.
            const identity = now.events.find((one) => one.step === 'identity' && one.state === 'done')
            if (typeof identity?.homeId !== 'string' || typeof identity.hostDeviceId !== 'string') throw new Stopped('IdentityMismatch', 5)
            const target = setup!.target
            if (!isWslTarget(target)) await system.claim?.(target, identity.homeId, signal)
            say(words.main.app.setup.statusReady(identity.homeId))
            set({
              phase: 'done',
              at: 5,
              identity: { workspaceId: identity.homeId, hostDeviceId: identity.hostDeviceId },
              ...(typeof identity.version === 'string' ? { version: identity.version } : {}),
            })
            return
          }
          if (now.state === 'failed') failedIn([...now.events].reverse())
          if (now.state === 'interrupted') {
            if (resumed) throw new Stopped('InstallFailed', setup!.at)
            resumed = true
            say(words.main.app.setup.interrupted)
            failedIn((await bootstrap('resume', [], { timeout: 60_000 })).events)
          }
          if (now.state === 'absent' && ++absent > 20) throw new Stopped('SetupLaunchFailed', 3)
        }
        await system.wait(1500, signal)
      }
    }

    /**
     * Once through: reach and look, make the user where it's root (once there's a release to install, so nothing changes
     * on a server Althar can't finish), then follow what the server has, or get it there, and follow it.
     */
    const once = async () => {
      const target = setup!.target
      if (isWslTarget(target)) {
        if (turningOn) {
          await turnOnSystemd(target)
          turningOn = false
        }
        await prepare(target)
      }
      const looked = await look()
      // In a distro, prepare gave the workspace a user of its own already.
      if (looked.root && isWslTarget(setup!.target)) throw new Stopped('DedicatedUserRequired', 1)
      if (looked.root) {
        await releaseFor(looked.arch)
        await makeUser(looked.stderr)
        const again = await look()
        if (again.root) throw new Stopped('DedicatedUserRequired', 1)
      }
      const known = await status()
      if (known.kind === 'host' && known.state !== 'absent') {
        advance(3)
        if (known.state === 'failed') {
          say(words.main.app.setup.tryingFrom(String(SETUP_STEPS[setup!.at])))
          failedIn((await bootstrap('resume', [], { timeout: 60_000 })).events)
        }
        return follow()
      }
      // Not staged yet: a transfer still going there holds its lock, and is followed rather than started over.
      await transfer(looked.arch)
      return follow()
    }

    void (async () => {
      for (;;) {
        try {
          await once()
          return
        } catch (error) {
          if (signal.aborted) return
          // A distro that can't download it has this PC's: copied in at once, as nothing needs the person's word for it.
          if (error instanceof Stopped && error.code === 'CannotDownload' && isWslTarget(setup!.target) && !setup!.upload) {
            say(words.main.app.setup.wsl.noDownload)
            set({ upload: true })
            continue
          }
          if (error instanceof Dropped && drops < 5) {
            drops++
            set({ phase: 'reconnecting' })
            const where = setup!.target
            say(
              isWslTarget(where)
                ? words.main.app.setup.wsl.reconnecting(where.distro)
                : words.main.app.setup.reconnecting(hostOf(where.target)),
            )
            try {
              await system.wait(2000 * drops, signal)
            } catch {
              return
            }
            set({ phase: 'running' })
            continue
          }
          if (error instanceof Unknown) {
            pendingKey = { file: error.key.file, line: error.key.line, run: stop }
            say(words.main.app.setup.unknownHost(error.key.host, error.key.type, error.key.fingerprint))
            set({ phase: 'trust', hostKey: { host: error.key.host, type: error.key.type, fingerprint: error.key.fingerprint } })
            return
          }
          const stopped =
            error instanceof Stopped ? error : new Stopped(error instanceof Dropped ? 'Dropped' : 'InstallFailed', setup?.at ?? 0)
          set({ phase: 'failed', problem: stopped.code, at: Math.max(stopped.step, setup?.at ?? 0) })
          return
        }
      }
    })()
  }

  const begin = () => {
    if (setup === null) return
    setup = { ...setup, phase: 'running', problem: undefined, hostKey: undefined }
    changed(setup)
    persist()
    drive()
  }

  return {
    state: async () => {
      await ready
      return setup
    },
    /** Sets a workspace up on this target, from the start: another under way is called off. */
    start: (given: SetupTarget) => {
      let target: SetupTarget
      if (isWslTarget(given)) {
        // Its user is found as it's set up: the distro's default, or althar made in its place.
        if (system.wsl === undefined || !wslNameOk({ distro: given.distro })) throw new Error(words.main.app.workspaceStore.target)
        target = { distro: given.distro }
      } else {
        // It installs althar-host where it always goes, with its own profile: a launcher or profile given would read another.
        const { launcher: _launcher, profile: _profile, ...ssh } = given
        sshArguments(ssh)
        target = ssh
      }
      running?.abort()
      pendingKey = null
      systemdWanted = false
      setup = { target, phase: 'running', at: 0, upload: false, madeUser: false, log: [] }
      changed(setup)
      persist()
      drive()
    },
    act: async (action: SetupAction) => {
      await ready
      if (setup === null) return
      switch (action) {
        case 'trust': {
          if (setup.phase !== 'trust' || pendingKey === null) return
          const key = pendingKey
          pendingKey = null
          // Kept where OpenSSH looks, then the same run goes on: unless it was stopped, called off or replaced meanwhile.
          const current = () => running === key.run && !key.run.signal.aborted && setup?.phase === 'trust'
          let kept: unknown = null
          try {
            const existing = (await system.readFile(key.file)) ?? ''
            await system.appendFile(key.file, `${existing === '' || existing.endsWith('\n') ? '' : '\n'}${key.line}\n`)
          } catch (error) {
            kept = error
          }
          if (!current() || setup === null) return
          if (kept !== null) {
            setup = {
              ...setup,
              phase: 'failed',
              problem: 'KnownHostsUnwritable',
              hostKey: undefined,
              log: [...setup.log, words.main.app.setup.keyNotKept(key.file, kept instanceof Error ? kept.message : null)],
            }
            changed(setup)
            return
          }
          setup = {
            ...setup,
            log: [...setup.log, words.main.app.setup.trusted(setup.hostKey?.host ?? '', setup.hostKey?.fingerprint ?? '', key.file)],
          }
          return begin()
        }
        case 'stop':
          if (setup.phase !== 'running' && setup.phase !== 'reconnecting' && setup.phase !== 'trust') return
          running?.abort()
          running = null
          setup = { ...setup, phase: 'stopped', log: [...setup.log, words.main.app.setup.stopped] }
          changed(setup)
          return
        case 'upload':
          if (setup.phase !== 'failed' || setup.problem !== 'CannotDownload') return
          setup = { ...setup, upload: true }
          return begin()
        case 'systemd':
          if (setup.phase !== 'failed' || !isWslTarget(setup.target)) return
          if (setup.problem !== 'NoSystemd' && setup.problem !== 'SystemdPending') return
          systemdWanted = true
          return begin()
        case 'resume':
          if (setup.phase !== 'failed' && setup.phase !== 'stopped') return
          if (setup.phase === 'failed' && isFinal(setup.target, setup.problem)) return
          setup = {
            ...setup,
            log: [...setup.log, setup.phase === 'stopped' ? words.main.app.setup.resuming : words.main.app.setup.tryingAgain],
          }
          return begin()
        case 'dismiss':
          running?.abort()
          running = null
          pendingKey = null
          setup = null
          changed(null)
          persist()
          return
      }
    },
    stop: () => {
      running?.abort()
      running = null
      return ready
    },
  }
}
export type WorkspaceSetups = ReturnType<typeof workspaceSetups>

/**
 * Whether this build can set a workspace up: not inside the Flatpak, which keeps the person's SSH keys, agent and known
 * hosts out of its sandbox (docs/decisions/061), so it can't read the key that logs in, scan a host or send a file.
 * There a workspace is set up by hand and connected over SSH or with a pairing code.
 */
export const canSetUp = (env: NodeJS.ProcessEnv = process.env) => env.FLATPAK_ID === undefined

/** Runs a program by its path, as OpenSSH's are run: its own process group, the SSH environment, bounded output. */
export const runProgram = (
  program: string,
  args: ReadonlyArray<string>,
  { input, line, signal, timeout, environment }: RunOptions,
): Promise<Ran> =>
  new Promise((resolve) => {
    const child = spawn(program, [...args], {
      env: environment ?? sshEnvironment(process.env),
      windowsHide: true,
      detached: process.platform !== 'win32',
      stdio: 'pipe',
    })
    let stdout = ''
    let stderr = ''
    let partial = ''
    const kill = () => {
      try {
        if (process.platform !== 'win32' && child.pid !== undefined) process.kill(-child.pid, 'SIGTERM')
        else child.kill()
      } catch {
        child.kill()
      }
    }
    let timedOut = false
    const deadline = setTimeout(() => {
      timedOut = true
      kill()
    }, timeout)
    signal.addEventListener('abort', kill, { once: true })
    child.stdout.setEncoding('utf8')
    child.stderr.setEncoding('utf8')
    child.stdout.on('data', (data: string) => {
      if (stdout.length < 1_048_576) stdout += data
      partial += data
      const lines = partial.split('\n')
      partial = lines.pop() ?? ''
      for (const one of lines) line?.(one)
    })
    child.stderr.on('data', (data: string) => {
      stderr = (stderr + data).slice(-65_536)
    })
    child.stdin.on('error', () => undefined)
    child.stdout.on('error', () => undefined)
    child.stderr.on('error', () => undefined)
    const end = (code: number | null) => {
      clearTimeout(deadline)
      signal.removeEventListener('abort', kill)
      if (partial !== '') line?.(partial)
      partial = ''
      resolve({ code, stdout, stderr, ...(timedOut ? { timedOut } : {}) })
    }
    child.once('error', () => end(255))
    child.once('close', (code) => end(code))
    child.stdin.end(input ?? '')
  })

/**
 * The system as it is: OpenSSH beside the ssh the app reaches workspaces with, WSL's wsl.exe on Windows, the network, and
 * the profile's files.
 */
export const nativeSetupSystem = (profile: string, release: SetupSystem['release'], own?: string): SetupSystem => {
  const tools = own ?? (process.platform === 'win32' ? join(process.env.SystemRoot ?? 'C:\\Windows', 'System32/OpenSSH') : '/usr/bin')
  const executable = (name: string) => join(tools, process.platform === 'win32' ? `${name}.exe` : name)
  return {
    home: profile,
    scratch: async () => {
      // mkdtemp makes it new, and only this user's (0700): no file of another's is there to follow or truncate.
      const path = await fs.mkdtemp(join(tmpdir(), 'althar-host-'))
      return { path, remove: () => fs.rm(path, { recursive: true, force: true }) }
    },
    run: (program, args, options) => runProgram(executable(program), args, options),
    ...(process.platform === 'win32'
      ? { wsl: (args, options) => runProgram(wslProgram(), args, { ...options, environment: wslEnvironment(process.env) }) }
      : {}),
    release,
    fetchArchive: async (found, to, progress, signal) => {
      const response = await fetch(found.url, { signal, redirect: 'follow' })
      if (!response.ok || response.body === null) throw new Error(words.main.app.setup.downloadFailed)
      const hash = createHash('sha256')
      let bytes = 0
      const counted = Readable.fromWeb(response.body as import('node:stream/web').ReadableStream<Uint8Array>).map((chunk: Buffer) => {
        bytes += chunk.length
        if (bytes > found.bytes) throw new Error(words.main.app.setup.tooLarge)
        hash.update(chunk)
        progress(bytes)
        return chunk
      })
      await pipeline(counted, createWriteStream(to, { flags: 'wx', mode: 0o600 }), { signal })
      if (bytes !== found.bytes || hash.digest('hex') !== found.sha256) {
        await fs.rm(to, { force: true })
        throw new Error(words.main.app.setup.wrongDigest)
      }
    },
    readFile: async (path) => {
      try {
        return await fs.readFile(path, 'utf8')
      } catch {
        return null
      }
    },
    writeFile: async (path, text) => {
      if (text === null) return fs.rm(path, { force: true })
      const temporary = `${path}.${process.pid}.tmp`
      await fs.writeFile(temporary, text, { mode: 0o600 })
      await fs.rename(temporary, path)
    },
    appendFile: async (path, text) => {
      await fs.mkdir(dirname(path), { recursive: true, mode: 0o700 })
      await fs.appendFile(path, text, { mode: 0o600 })
    },
    wait: (ms, signal) =>
      new Promise((resolve, reject) => {
        if (signal.aborted) return reject(signal.reason)
        const timer = setTimeout(() => {
          signal.removeEventListener('abort', abort)
          resolve()
        }, ms)
        const abort = () => {
          clearTimeout(timer)
          reject(signal.reason)
        }
        signal.addEventListener('abort', abort, { once: true })
      }),
  }
}
