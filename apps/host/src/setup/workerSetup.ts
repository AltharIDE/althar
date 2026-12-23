import { X509Certificate, createPrivateKey, createPublicKey } from 'node:crypto'
import { execFile } from 'node:child_process'
import { existsSync } from 'node:fs'
import * as fs from 'node:fs/promises'
import { homedir } from 'node:os'
import { basename, dirname, join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { request } from 'node:https'
import { promisify } from 'node:util'

import {
  callbackIn,
  callbackOf,
  signInCheck,
  startSignInFlow,
  type AgentDefinition,
  type AgentId,
  type SignInCallback,
  type SignInWay,
} from '@althar/provider-adapters'
import { workerCodeOf } from '@althar/runtime/workerWorkspace'
import { newKey } from '@althar/transport-node'
import { RelayWorkerName } from '@althar/contracts'
import { Effect, Schema } from 'effect'

import { HOST_VERSION } from '../config/version'
import { privateDirectory, readPrivate, writePrivate } from '../config/privateFiles'
import { authenticateRelease } from '../updates/release'
import { downloadRelease, getUpdateBytes } from '../updates/network'
import { extractRelease } from '../updates/archive'
import { bringProgram, workerAgentsIn } from '../worker/workerAgents'
import type { Progress } from '@althar/runtime/installs'
import {
  checkHere,
  checkPrograms,
  checkWorker,
  linkShipped,
  MAX_PROGRAMS,
  SERVER_PROGRAM,
  shippedSandbox,
  workerPath,
  type CheckSystem,
} from '../worker/workerCheck'
import { anyTool, installTools } from '../worker/workerTools'
import {
  workspaceDial,
  joinedWords,
  ownNetwork,
  reachWorkspace,
  resultOf,
  unreachableWords,
  type Dial,
  type OwnNetwork,
  type Tried,
  type WorkerIdentity,
} from '../worker/workerReach'
import { bringBack } from './signInCallback'

/*
 * A worker, set up from the window (ADR-103): a signed worker release, published beside the workspace's. Nobody types
 * any of this. The window's SSH setup runs it on the worker (`bootstrap/ssh.sh`'s `worker-` operations), and a machine
 * without SSH runs `join` with a one-time code. Each prints JSON lines the window reads.
 *
 * - `install --program <release>`: points the worker's `current` program at the release it was just given, makes the
 *   worker's own P-256 key where it has none, and says its public key. The key never leaves the worker.
 * - `enroll --grant <base64url>`: what the workspace gave once it signed that key, written to the worker's folder; its
 *   agents, every one Althar runs, each launched as it finds its program (worker/workerAgents.ts); and its services, started.
 * - `join --code <code>`: a code's way to the same, asking the workspace itself.
 * - `agents`: which agents it has and which are signed in, kept where the worker reads it with its heartbeats.
 * - `sign-in --agent <id> --way <browser|device>`: the agent's own program first, where it isn't on the worker yet
 *   (adopted from a release here, or downloaded); then its own sign-in, as Althar runs it on a workspace, its steps said as
 *   JSON lines; a code pasted back comes in on stdin. Where the agent's page sends the browser back to the agent's own
 *   loopback here, which the person's browser can't reach, it says so (`callback`), and the browser's request, which the
 *   window's computer took, comes in on stdin too, for the agent (`called-back` says what it answered).
 * - `update`: the release its workspace names as the worker connects on another (`update-to`, kept by the worker), that
 *   version exactly, signed by the key it was installed with: unpacked into a folder of its own and switched to while the
 *   worker runs no task, or at once where the person said to update anyway, and the worker started again on it. It comes
 *   as its base, without the agents' own programs, and readies those of the agents signed in here by its own commands
 *   (`prepare`) before the worker moves to it. A task that started while it got the release keeps it from switching: the
 *   release stays unpacked, and its workspace asks again once the worker is free. Nothing else runs it: no timer, no feed.
 * - `prepare`: the programs of the agents signed in here, for this release: each adopted or downloaded. One that can't
 *   be is said, and the worker moves all the same; its check brings it later.
 * - The updater holds back a release that couldn't start here: it checks the new release's worker starts before moving
 *   to it, and goes back to the release before where the worker's service doesn't stay up on it, at once, rather than
 *   starting it again and again.
 * - `check`: whether its agents' sandbox starts, its tools, and each signed-in agent started once, which says its
 *   models (worker/workerCheck.ts); kept where the worker reads it with its heartbeats. Setup ends with it, each start of the
 *   worker's service runs it (`althar-worker-check.service`), and the window's Check again runs it over SSH.
 * - `reach [--worker <id>] [--add <host:port>…]`: whether its workspace takes it at each address its enrollment names, each tried at once as
 *   its own connection is made, and its own network with whether it is on Tailscale (worker/workerReach.ts): for the window's
 *   SSH setup, where the worker doesn't connect. `--add` gives it the addresses its workspace has now first, as a workspace that
 *   moved or took up Tailscale since has; where that changes them, the worker tries them next, and its service is started
 *   where it isn't running, never started again where it is: it may hold runs it kept going. `--worker`: the worker the
 *   window asks about; where this computer is enrolled as another now, nothing is tried, written or started.
 * - `sandbox`: what only root may do to let the sandbox start (newer Ubuntu's AppArmor rule for bubblewrap), with
 *   `sudo -n` where this login may without a password; then the check again. Without, it only says the command.
 * - `tools <name@version>…`: what a project needs that the worker installs itself (worker/workerTools.ts), before its setup.
 * - `programs <program>…`: where it has each program its workspace's MCP servers start, a package runner it lacks
 *   installed into its own folder (worker/workerCheck.ts's `checkPrograms`); kept where the worker reads it with its
 *   heartbeats. The worker runs it as its workspace asks for them.
 * - `version`: the release it is, for its packaging to check.
 *
 * A worker's own release runs these as `althar-worker.js <command>` (worker.ts); a workspace's, as `althar-host worker
 * <command>`, for workers installed from it before workers had a release of their own. Taking a worker off its
 * computer is its native program's (`althar-worker uninstall`, apps/worker/src/uninstall.rs), which the workspace starts
 * when the person removes it.
 */

const run = promisify(execFile)
const data = (env: NodeJS.ProcessEnv = process.env) => env.XDG_DATA_HOME || join(homedir(), '.local', 'share')
export const workerFolder = (env: NodeJS.ProcessEnv = process.env) => join(data(env), 'althar-worker')
export const programFolder = (env: NodeJS.ProcessEnv = process.env) => join(data(env), 'althar-worker-program')
const unitsFolder = (env: NodeJS.ProcessEnv = process.env) => join(env.XDG_CONFIG_HOME || join(homedir(), '.config'), 'systemd', 'user')
const SERVICE = 'althar-worker.service'
/** Its check, as a unit of its own: started each time the worker's service starts. */
const CHECK_SERVICE = 'althar-worker-check.service'
/** Its update, which the worker starts as its workspace asks (apps/worker's update.rs). */
const UPDATE_SERVICE = 'althar-worker-update.service'
/** The hourly timer releases before this one updated on: removed where it's still there (`dropTimer`). */
const OLD_TIMER = 'althar-worker-update.timer'

/** The system's processor, as releases name it. */
const ARCH = process.arch === 'arm64' ? 'arm64' : 'x64'

const say = (out: (text: string) => void, value: Record<string, unknown>) => out(`${JSON.stringify({ protocol: 1, ...value })}\n`)

/** An agent a worker runs: how it starts, where its own program is, and whether Althar can bring it there. */
export interface ShippedAgent {
  readonly id: AgentId
  readonly definition: AgentDefinition
  /** Its program as its launch names it: where it is, else where it will be. */
  readonly program: string
  /** Whether its program is on the worker; false where it isn't yet. */
  readonly installed?: boolean
  /** Althar can download it for this worker. */
  readonly downloadable?: boolean
  /** Its maker's page on installing it, for one Althar can't download. */
  readonly guide?: string
}

/**
 * Every agent a worker runs, as `release` has it (the one this runs from unless said): its adapter or its own ACP
 * program, found through the worker's PATH, a release that still carries it, or the worker's own folder (worker/workerAgents.ts).
 */
export const shipped = (release: string = running()): ReadonlyArray<ShippedAgent> => {
  const folder = workerFolder()
  return workerAgentsIn(folder, release, workerPath(folder, join(programFolder(), 'current'))).map((agent) => ({
    id: agent.id,
    definition: agent.definition,
    program: agent.located?.command ?? agent.definition.cli?.name ?? agent.id,
    installed: agent.located !== null,
    downloadable: agent.downloadable,
    ...(agent.guide === undefined ? {} : { guide: agent.guide }),
  }))
}

/** The release this runs from: `dist/althar-host.js`'s folder's parent. */
const running = () => resolve(dirname(process.argv[1] ?? ''), '..')

/**
 * A path in the release this runs from, as the worker's stable `current` names it, so its agents keep working across an
 * update: every release has the same layout.
 */
const stable = (path: string, release: string, current: string) =>
  path.startsWith(`${release}/`) ? `${current}${path.slice(release.length)}` : path

/** A command as the worker's shell takes it, its home folder said `~`, which that shell expands: shorter to read and to copy. */
export const homeSaid = (command: string, home: string = homedir()) =>
  command.startsWith(`${home}/`) ? `~${command.slice(home.length)}` : command

const shellQuoted = (value: string) => `'${value.replaceAll("'", `'\\''`)}'`

/**
 * Each agent the release `current` names has the program of, as a small program of its own, as `agents.conf` names it:
 * the launch Althar gives it on a workspace. An update runs it from the release before, for the release it moves to.
 */
const writeAgents = async (folder: string, current: string) => {
  const releases = [...new Set([await fs.realpath(running()), await fs.realpath(current)])]
  const at = (path: string) => releases.reduce((value, release) => stable(value, release, current), path)
  const node = join(current, 'node', 'bin', 'node')
  const programs = join(folder, 'agents')
  await privateDirectory(programs, true)
  const lines: string[] = [join(folder, 'workspaces')]
  const had = new Set(await fs.readdir(programs).catch(() => [] as string[]))
  // Every agent, its program there or not yet: the workspace sees each the worker can run, and places a task only on one
  // signed in and started by its check. Bringing a program later changes its launch, never this list.
  for (const agent of system.agents(await fs.realpath(current))) {
    had.delete(agent.id)
    const spec = agent.definition.launch(node)
    const { PATH: _path, ...rest } = spec.env ?? {}
    const env = Object.entries(rest)
      .map(([name, value]) => `export ${name}=${shellQuoted(at(value))}`)
      .join('\n')
    // The worker gives each run its PATH (agent_setup.rs `worker_path`): the tools installed for it first, the sandbox's.
    const keepPath = `if [ -z "\${PATH:-}" ]; then PATH=${shellQuoted(workerPath(folder, current))}; fi\nexport PATH`
    const command = [at(spec.command), ...spec.args.map(at)]
    const script = `#!/bin/sh\n${env}${env === '' ? '' : '\n'}${keepPath}\nexec ${command.map(shellQuoted).join(' ')} "$@"\n`
    const path = join(programs, agent.id)
    await writePrivate(path, script, true)
    await fs.chmod(path, 0o700)
    lines.push(`*\t${agent.id}\t${path}`)
  }
  // An agent whose program the release no longer has runs no more here.
  for (const gone of had) await fs.rm(join(programs, gone), { force: true })
  await writePrivate(join(folder, 'agents.conf'), `${lines.join('\n')}\n`, true)
}

/** Which shipped agents are signed in, kept where the worker reads it at each hello; says each. */
const checkAgents = async (folder: string) => {
  // An agent that can't say whether it is signed in counts as signed in once the worker's check started it and it
  // offered its models (`check`), until a check finds it doesn't start.
  const started = new Set(((await readPrivate(join(folder, 'started'), 4096))?.toString('utf8') ?? '').split('\n'))
  const checked = await Promise.all(
    system.agents().map(async (agent) => {
      // One whose program isn't here yet comes with its sign-in, and runs nothing till then.
      const status = agent.installed === false ? false : await system.signedIn(agent.definition)
      return {
        id: agent.id,
        name: agent.definition.name,
        installed: agent.installed !== false,
        downloadable: agent.downloadable === true,
        signedIn: status === true || (status === 'unknown' && started.has(agent.id)),
        unknown: status === 'unknown',
        // Its own sign-in where it has none inside Althar: the command to run on the worker, as it would be typed there.
        ...(agent.definition.signIn.inApp === undefined && agent.definition.signIn.login !== ''
          ? { login: homeSaid(agent.definition.signIn.login) }
          : {}),
      }
    }),
  )
  const signedIn = checked.flatMap((agent) => (agent.signedIn ? [agent.id] : []))
  const was = (await readPrivate(join(folder, 'signed-in'), 4096))?.toString('utf8') ?? null
  const now = signedIn.map((id) => `${id}\n`).join('')
  if (was !== now) await writePrivate(join(folder, 'signed-in'), now, true)
  return { agents: checked }
}

/**
 * Whether the worker runs a task now: an agent, command or terminal beside a run (`althar-managed-…`), a project's command
 * (`althar-wpr_…`), or a run's own unit still setting its folder up. A run's unit that only holds its folder, its agents
 * gone (apps/worker's agent.rs `NO_AGENT`), runs nothing: the update doesn't wait on it, and moving drops it with its
 * worker, its folder kept for its task.
 */
const busy = async () => {
  try {
    const active = (await system.systemctl(['list-units', '--state=active', '--plain', '--no-legend', ...WORK_UNITS])).split('\n')
    for (const line of active) {
      const unit = line.trim().split(/\s+/u)[0] ?? ''
      if (unit === '') continue
      if (!unit.startsWith(RUN_UNIT)) return true
      if (await system.runsBeyondGuardian(unit)) return true
    }
    return false
  } catch {
    return true
  }
}
/** A run's own unit: its folder, held by its guardian (apps/worker's agent_reservation.rs `agent_service`). */
const RUN_UNIT = 'althar-agent-'
/** The units a task's work runs in: its runs', what runs beside them, and its project's commands. */
const WORK_UNITS = [`${RUN_UNIT}*`, 'althar-managed-*', 'althar-wpr_*'] as const

/**
 * Whether more than its guardian runs in a run's unit: its folder's setup, or the tools it installs, under it in its
 * control group (`cgroup.procs`, one process a line). A unit gone meanwhile runs nothing.
 */
export const runsBeyondGuardian = async (unit: string, cgroups = '/sys/fs/cgroup') => {
  const group = (await system.systemctl(['show', unit, '--property=ControlGroup', '--value'])).trim()
  if (group === '') return false
  const processes = await fs.readFile(join(cgroups, group, 'cgroup.procs'), 'utf8').catch((error: unknown) => {
    if (typeof error === 'object' && error !== null && 'code' in error && error.code === 'ENOENT') return ''
    throw error
  })
  return processes.split('\n').filter((line) => line.trim() !== '').length > 1
}

const systemctl = (...args: string[]) => system.systemctl(args)

/** What a worker's setup runs on: the user's service manager, the agents' own sign-in checks, the agents it ships. */
export interface WorkerSystem {
  /** `systemctl --user` with these arguments: what it printed. */
  readonly systemctl: (args: ReadonlyArray<string>) => Promise<string>
  /** Whether a run's unit runs more than its guardian: its folder's setup (`runsBeyondGuardian`). */
  readonly runsBeyondGuardian: (unit: string) => Promise<boolean>
  /** Whether the agent is signed in; `unknown` where it can't say (its own status command reads nothing). */
  readonly signedIn: (agent: AgentDefinition) => Promise<boolean | 'unknown'>
  /** The agents a release has, the one this runs from unless said. */
  readonly agents: (release?: string) => ReadonlyArray<ShippedAgent>
  /** What its check runs on (worker/workerCheck.ts). */
  readonly check: CheckSystem
  /** `sudo -n sh -c <script>`: whether it ran, without a password. */
  readonly sudo: (script: string) => Promise<boolean>
  /** Where its release ships each program its agents' sandbox needs. */
  readonly shipped: (current: string) => Readonly<Partial<Record<string, string>>>
  /**
   * Brings an agent's program onto the worker (worker/workerAgents.ts `bringProgram`): adopted from one of `releases` that
   * carries the one pinned, else downloaded; `progress` hears a download's bytes.
   */
  readonly bring: (id: AgentId, releases: ReadonlyArray<string>, progress?: Progress) => Promise<'adopted' | 'downloaded'>
  /**
   * Readies a release just unpacked, by its own commands, before the worker moves to it (`prepare`): the agents signed in
   * here it couldn't bring, which don't keep it from moving; throws where its commands couldn't run.
   */
  readonly prepare: (release: string) => Promise<ReadonlyArray<string> | void>
  /** Whether a release's worker starts here at all (`althar-worker --help`), before the worker moves to it. */
  readonly starts: (release: string) => Promise<boolean>
  /** Whether the worker's service stays up once started again on a release: running a while after, not restarting itself. */
  readonly stays: () => Promise<boolean>
  /** How `reach` tries an address (worker/workerReach.ts), and this computer's own network. */
  readonly dial?: Dial
  readonly network?: () => OwnNetwork
}
/** A sign-in check's status as the worker keeps it: signed in, not, or `unknown` where the agent can't say. */
export const signedInAs = (status: string): boolean | 'unknown' =>
  status === 'signed_in' ? true : status === 'unknown' ? 'unknown' : false

/** The agents a release's `prepare` said it couldn't bring, by their lines. */
const missingOf = (said: string) =>
  said.split('\n').flatMap((line) => {
    try {
      const value = JSON.parse(line) as { step?: unknown; state?: unknown; agent?: unknown }
      return value.step === 'prepare' && value.state === 'failed' && typeof value.agent === 'string' ? [value.agent] : []
    } catch {
      return []
    }
  })

/**
 * Readies a release just unpacked by its own commands (`prepare`), with its own Node; one from before has none to run.
 * The agents it couldn't bring, which it says one a line: one that fails for them, as releases before did, readied the rest.
 */
export const prepareRelease = async (release: string) => {
  if (!existsSync(join(release, 'dist', 'althar-worker.js'))) return []
  const said = await run(join(release, 'node', 'bin', 'node'), [join(release, 'dist', 'althar-worker.js'), 'prepare'], {
    timeout: 60 * 60_000,
  }).then(
    ({ stdout }) => stdout,
    (error: unknown) => {
      const stdout =
        typeof error === 'object' && error !== null && 'stdout' in error && typeof error.stdout === 'string' ? error.stdout : ''
      if (missingOf(stdout).length === 0) throw error
      return stdout
    },
  )
  return missingOf(said)
}

/** How long the worker's service is watched once started again on a new release, and how often. */
const WATCHED_FOR_MS = 30_000
const WATCHED_EVERY_MS = 3_000

/**
 * Whether the worker's service stays up once started again: still active a while after, systemd having started it again
 * on no exit of its own meanwhile. A worker that can't reach its workspace stays up, trying, so only one that can't run fails.
 */
const staysUp = async () => {
  const shown = async () => {
    const lines = (await systemctl('show', SERVICE, '--property=ActiveState,NRestarts')).split('\n')
    const field = (name: string) =>
      lines
        .find((line) => line.startsWith(`${name}=`))
        ?.slice(name.length + 1)
        .trim()
    return { active: field('ActiveState'), restarts: Number(field('NRestarts') ?? 0) }
  }
  const first = await shown()
  for (let waited = 0; waited < WATCHED_FOR_MS; waited += WATCHED_EVERY_MS) {
    await new Promise((done) => setTimeout(done, WATCHED_EVERY_MS))
    const now = await shown()
    if (now.active === 'failed' || now.restarts > first.restarts) return false
  }
  return (await shown()).active === 'active'
}

let system: WorkerSystem = {
  systemctl: async (args) => (await run('systemctl', ['--user', ...args], { timeout: 30_000 })).stdout,
  runsBeyondGuardian: (unit) => runsBeyondGuardian(unit),
  signedIn: async (agent) => signedInAs((await Effect.runPromise(signInCheck(agent, process.execPath))).status),
  agents: shipped,
  check: checkHere,
  sudo: async (script) => (await checkHere.run('sudo', ['-n', 'sh', '-c', script], { timeout: 30_000 })).ok,
  shipped: (current) => shippedSandbox(current),
  bring: (id, releases, progress) => {
    const folder = workerFolder()
    return bringProgram(folder, workerPath(folder, join(programFolder(), 'current')), id, releases, progress)
  },
  prepare: (release) => prepareRelease(release),
  starts: (release) =>
    run(join(release, 'althar-worker'), ['--help'], { timeout: 15_000 }).then(
      () => true,
      () => false,
    ),
  stays: staysUp,
}
/** For tests: the system it runs on, in part; puts it back when called. */
export const withWorkerSystem = (given: Partial<WorkerSystem>) => {
  const was = system
  system = { ...system, ...given }
  return () => {
    system = was
  }
}

/**
 * How a release runs its worker's setup commands: a worker's own release by its own entry; a workspace's release, which
 * workers were installed from before they had their own, as `althar-host worker …`.
 */
const commandsOf = async (release: string): Promise<readonly [entry: string, ...rest: string[]]> =>
  (await fs.stat(join(release, 'dist', 'althar-worker.js')).then(
    (stat) => stat.isFile(),
    () => false,
  ))
    ? ['dist/althar-worker.js']
    : ['dist/althar-host.js', 'worker']

const renderUnits = (folder: string, program: string, [entry, ...rest]: Awaited<ReturnType<typeof commandsOf>>) => {
  const current = join(program, 'current')
  const node = [join(current, 'node', 'bin', 'node'), join(current, entry), ...rest].join(' ')
  return {
    // Each time it starts, its check runs again beside it: what an administrator let since (the sandbox's AppArmor rule,
    // a kernel switch) is said to the workspace within seconds.
    [SERVICE]: `[Unit]
Description=Althar worker
Wants=network-online.target
After=network-online.target

[Service]
ExecStart=${join(current, 'althar-worker')} serve ${folder}
ExecStartPost=-systemctl --user --no-block start ${CHECK_SERVICE}
Restart=always
RestartSec=5
UMask=0077

[Install]
WantedBy=default.target
`,
    [CHECK_SERVICE]: `[Unit]
Description=Althar worker check

[Service]
Type=oneshot
ExecStart=${node} check
`,
    // Its update, to the release its workspace names as it connects (`update`): started by the worker alone, never on a timer.
    [UPDATE_SERVICE]: `[Unit]
Description=Althar worker update

[Service]
Type=oneshot
ExecStart=${node} update
`,
  }
}

/** Its services' files, for the release `current` points at. */
const writeUnits = async (folder: string, program: string) => {
  const units = unitsFolder()
  await fs.mkdir(units, { recursive: true, mode: 0o700 })
  const commands = await commandsOf(join(program, 'current'))
  for (const [name, text] of Object.entries(renderUnits(folder, program, commands))) await writePrivate(join(units, name), text, true)
}

/**
 * The hourly timer a release before this one updated the worker on, stopped and gone: its workspace brings it to its own
 * release as it connects now. Run by its check, which each start of the worker runs on the release it moved to.
 */
const dropTimer = async () => {
  const timer = join(unitsFolder(), OLD_TIMER)
  if (!existsSync(timer)) return
  await systemctl('disable', '--now', OLD_TIMER).catch(() => '')
  await fs.rm(timer, { force: true })
  await systemctl('daemon-reload').catch(() => '')
}

/** A failure in its own words, by its code; said at `step` where that isn't the command's own. */
const failed = (code: string, message: string, step?: string) =>
  Object.assign(new Error(message), { code, ...(step === undefined ? {} : { step }) })

/** Points `current` at a release, atomically: a link made beside it and renamed over it. */
const pointAt = async (program: string, release: string) => {
  const link = join(program, `.current-${process.pid}`)
  await fs.rm(link, { force: true })
  await fs.symlink(release, link)
  await fs.rename(link, join(program, 'current'))
}

export const install = async (releaseFolder: string, out: (text: string) => void) => {
  const folder = workerFolder()
  const program = programFolder()
  const release = resolve(releaseFolder)
  if (dirname(release) !== program || !basename(release).startsWith('bundle-')) throw failed('InvalidRequest', 'Not a worker release.')
  await fs.access(join(release, 'althar-worker'), fs.constants.X_OK).catch(() => {
    throw failed('NoWorker', 'This release carries no worker.')
  })
  await privateDirectory(folder, true)
  await pointAt(program, release)
  await writePrivate(join(folder, 'release'), `${HOST_VERSION}\n`, true)
  let key = (await readPrivate(join(folder, 'worker.key'), 4096))?.toString('utf8')
  if (key === undefined) {
    key = newKey().key
    if (!(await writePrivate(join(folder, 'worker.key'), key, false)))
      key = (await readPrivate(join(folder, 'worker.key'), 4096))?.toString('utf8')
  }
  const publicKey = createPublicKey(createPrivateKey(key ?? ''))
    .export({ type: 'spki', format: 'der' })
    .toString('base64url')
  say(out, { step: 'key', state: 'done', publicKey, release: HOST_VERSION })
}

/** As a desktop of any release hands it: its workspace's id under the key it had before, `homeId`. */
interface Grant {
  readonly homeId: string
  readonly workerId: string
  readonly authority: string
  readonly certificate: string
  readonly serverName: string
  readonly addresses: ReadonlyArray<string>
  /** The workspace's names for its workers at Althar's relay, where its relay was on as it signed this worker. */
  readonly relays?: ReadonlyArray<string>
}
const isRelayName = Schema.is(RelayWorkerName)

const grantOf = (value: unknown): Grant => {
  const grant = value as Partial<Grant>
  if (
    typeof grant.homeId !== 'string' ||
    !/^home_[a-f0-9]{32}$/u.test(grant.homeId) ||
    typeof grant.workerId !== 'string' ||
    !/^wrk_[a-f0-9]{32}$/u.test(grant.workerId) ||
    typeof grant.authority !== 'string' ||
    typeof grant.certificate !== 'string' ||
    typeof grant.serverName !== 'string' ||
    !/^[a-z0-9.-]{1,253}$/u.test(grant.serverName) ||
    !Array.isArray(grant.addresses) ||
    grant.addresses.length === 0 ||
    !grant.addresses.every((one) => typeof one === 'string' && /^[A-Za-z0-9.:[\]_-]{1,270}$/u.test(one)) ||
    (grant.relays !== undefined && (!Array.isArray(grant.relays) || grant.relays.length > 8 || !grant.relays.every(isRelayName)))
  )
    throw failed('InvalidRequest', 'That isn’t what a workspace gives a worker.')
  return grant as Grant
}

/** What the workspace gave, written to the worker's folder; its agents and services set up and started. */
export const enroll = async (raw: unknown, out: (text: string) => void, first: ReadonlyArray<string> = []) => {
  const grant = grantOf(raw)
  const folder = workerFolder()
  const program = programFolder()
  const key = (await readPrivate(join(folder, 'worker.key'), 4096))?.toString('utf8')
  if (key === undefined) throw failed('NoKey', 'Set the worker up again: it has no key yet.')
  const certificate = new X509Certificate(grant.certificate)
  if (!certificate.checkIssued(new X509Certificate(grant.authority)) || !certificate.checkPrivateKey(createPrivateKey(key)))
    throw failed('WrongKey', 'The workspace signed another key than this worker’s.')
  say(out, { step: 'start', state: 'started' })
  // Enrolled before, with another workspace or as another worker: what it kept of that one's runs stays apart, under its name.
  const before = (await readPrivate(join(folder, 'enrollment'), 16384))?.toString('utf8').split('\n')
  if (before !== undefined && (before[0] !== grant.homeId || before[1] !== grant.workerId))
    await fs.rename(join(folder, 'journal'), join(folder, `journal-${before[1] ?? 'before'}`)).catch(() => undefined)
  await writePrivate(join(folder, 'home-ca.pem'), grant.authority, true)
  await writePrivate(join(folder, 'worker.pem'), grant.certificate, true)
  const addresses = [...new Set([...first, ...grant.addresses])]
  await writePrivate(join(folder, 'enrollment'), [grant.homeId, grant.workerId, grant.serverName, ...addresses].join('\n') + '\n', true)
  // Its workspace's names at the relay, as its heartbeats would say them: where none of its addresses answers (a worker away
  // from the workspace's network), its first connection goes there.
  if (grant.relays !== undefined && grant.relays.length > 0)
    await writePrivate(join(folder, 'relays'), grant.relays.join('\n') + '\n', true)
  await privateDirectory(join(folder, 'journal'), true)
  await privateDirectory(join(folder, 'workspaces'), true)
  const current = join(program, 'current')
  await writeAgents(folder, current)
  await linkAll(folder, current)
  const { agents: found } = await checkAgents(folder)
  await writeUnits(folder, program)
  await dropTimer()
  await systemctl('daemon-reload')
  await systemctl('enable', SERVICE)
  await systemctl('restart', SERVICE)
  say(out, { step: 'start', state: 'done', workerId: grant.workerId, agents: found })
  // A test run, so what would fail a task fails here: the sandbox started, and each signed-in agent started once.
  await check(out).catch((error: unknown) =>
    say(out, {
      step: 'check',
      state: 'failed',
      code: 'Failed',
      message: error instanceof Error ? error.message : 'The check couldn’t run.',
    }),
  )
}

/**
 * What the release ships for its agents' sandbox, linked into the worker's `bin` through `current`: the paths the running
 * release has them at, as `current` names them.
 */
const linkAll = async (folder: string, current: string) => {
  const release = await fs.realpath(running())
  const programs = Object.fromEntries(
    Object.entries(system.shipped(release)).map(([name, path]) => [name, path === undefined ? undefined : stable(path, release, current)]),
  )
  await linkShipped(folder, programs, system.check.executable)
}

/** The whole check (worker/workerCheck.ts), said as a step: `check done` with what it found, by agent. */
export const check = async (out: (text: string) => void, wanted: ReadonlyArray<string> = []) => {
  const folder = workerFolder()
  const current = join(programFolder(), 'current')
  say(out, { step: 'check', state: 'started' })
  await dropTimer().catch(() => undefined)
  // An agent signed in here whose program went missing comes back first, as an update would have brought it.
  await prepareAgents(running(), out, wanted).catch(() => 0)
  if (wanted.length > 0) await writeAgents(folder, current)
  const listed = (await checkAgents(folder)).agents
  const signedIn = new Set(listed.flatMap((agent) => (agent.signedIn ? [agent.id] : [])))
  // One that can't say is tried: started, it is signed in; not, it isn't.
  const unknown = new Set<string>(listed.flatMap((agent) => (agent.unknown && agent.installed ? [agent.id] : [])))
  const found = await checkWorker(
    {
      folder,
      current,
      program: programFolder(),
      agents: system.agents().map((agent) => ({
        id: agent.id,
        name: agent.definition.name,
        definition: agent.definition,
        signedIn: signedIn.has(agent.id) || unknown.has(agent.id),
      })),
    },
    system.check,
    undefined,
    // Its sandbox, said as soon as it is seen: Check again shows it without waiting for each agent to start.
    (sandbox) =>
      say(out, {
        step: 'sandbox',
        state: 'seen',
        sandbox: sandbox.starts
          ? { starts: true }
          : { starts: false, problem: sandbox.problem, ...(sandbox.fix === undefined ? {} : { fix: sandbox.fix }) },
      }),
  )
  const proven = found.agents.flatMap((agent) => (unknown.has(agent.id) && agent.started === true ? [agent.id] : []))
  await writePrivate(join(folder, 'started'), proven.map((id) => `${id}\n`).join(''), true)
  await checkAgents(folder)
  // Tried because it couldn't say: signed in only where it started.
  const agents = found.agents.map((agent) => ({ ...agent, signedIn: agent.signedIn && (!unknown.has(agent.id) || agent.started === true) }))
  say(out, {
    step: 'check',
    state: 'done',
    sandbox: found.sandbox.starts
      ? { starts: true }
      : { starts: false, problem: found.sandbox.problem, ...(found.sandbox.fix === undefined ? {} : { fix: found.sandbox.fix }) },
    tools: found.tools,
    agents: agents.map(({ id, name, signedIn, started, message, models }) => ({
      id,
      name,
      signedIn,
      ...(started === undefined ? {} : { started }),
      ...(message === undefined ? {} : { message }),
      models: models.length,
    })),
  })
  return { ...found, agents }
}

/**
 * Lets the sandbox start where only root may (newer Ubuntu's AppArmor rule for bubblewrap, or a kernel switch), with
 * `sudo -n` where this login may without a password; then checks again. Where it may not, the check's command stays for
 * an administrator to run, and this fails saying so.
 */
export const allowSandbox = async (out: (text: string) => void) => {
  const before = await check(out)
  if (before.sandbox.starts) return
  const fix = before.sandbox.fix
  // The check's own command, as `sudo sh -c '<script>'`: the script alone goes to sudo.
  const script = fix === undefined ? undefined : /^sudo sh -c '(.*)'$/u.exec(fix)?.[1]
  if (script === undefined) throw failed('SandboxUnfixable', 'Nothing Althar knows lets the sandbox start on this computer.')
  if (!(await system.sudo(script))) throw failed('NeedsAdministrator', 'This login can’t use sudo without a password here.')
  const after = await check(out)
  if (!after.sandbox.starts) throw failed('SandboxStillFails', 'The sandbox still can’t start after that.')
}

/** A code's way to a grant: ask the workspace at each address it gave, trusting only the authority it carries. */
export const join_ = async (code: string, name: string, out: (text: string) => void) => {
  const read = workerCodeOf(code)
  if (read === undefined) throw failed('InvalidRequest', 'That isn’t a worker code. Copy it again from Settings › Computers.')
  if (read.expiresAt <= Date.now()) throw failed('Expired', 'That code expired. Make a new one in Settings › Computers.')
  const authority = new X509Certificate(Buffer.from(read.authority, 'base64url')).toString()
  const folder = workerFolder()
  const key = (await readPrivate(join(folder, 'worker.key'), 4096))?.toString('utf8')
  if (key === undefined) throw failed('NoKey', 'Install the worker first.')
  const publicKey = createPublicKey(createPrivateKey(key)).export({ type: 'spki', format: 'der' }).toString('base64url')
  const body = JSON.stringify({ token: read.token, publicKey, name })
  say(out, { step: 'enroll', state: 'started' })
  // What each address gave back, for the words where none takes the worker; and one that answered, where any did.
  const tried: Tried[] = []
  let answered: string | undefined
  for (const address of read.addresses) {
    let heard = false
    const at = address.lastIndexOf(':')
    const host = address.slice(0, at).replace(/^\[|\]$/gu, '')
    try {
      const answer = await new Promise<{ status: number; body: unknown }>((resolve, reject) => {
        const asked = request(
          {
            host,
            port: Number(address.slice(at + 1)),
            method: 'POST',
            path: '/v1/workers/enroll',
            ca: authority,
            servername: 'home.althar.invalid',
            timeout: 8_000,
            headers: { 'content-type': 'application/json' },
          },
          (response) => {
            const chunks: Buffer[] = []
            response.on('data', (chunk: Buffer) => chunks.push(chunk))
            response.on('end', () => {
              try {
                resolve({ status: response.statusCode ?? 0, body: JSON.parse(Buffer.concat(chunks).toString('utf8')) })
              } catch (error) {
                reject(error)
              }
            })
          },
        )
        asked.on('timeout', () => asked.destroy(Object.assign(new Error('timed out'), { code: 'ETIMEDOUT' })))
        asked.on('error', reject)
        asked.end(body)
      })
      heard = true
      if (answer.status !== 200) {
        const message = (answer.body as { message?: unknown }).message
        throw failed('Refused', typeof message === 'string' ? message : 'The workspace refused this worker.')
      }
      say(out, { step: 'enroll', state: 'done' })
      // The address that answered goes first: the workspace was there.
      await enroll(answer.body, out, [`${address.slice(0, at)}:${(answer.body as { port?: number }).port ?? ''}`])
      // Enrolled at its workspace's enrollment port, which isn't the one its worker connects on: that one is tried as its own
      // connection is, so a workspace whose firewall lets one through and not the other is said here, not left waiting.
      const joined = await reachWith(await enrolledAs())
      if (!joined.tried.some((one) => one.result === 'answered'))
        throw failed('JoinedUnreachable', joinedWords(joined.tried, (system.network ?? ownNetwork)()), 'connect')
      say(out, { step: 'connect', state: 'done' })
      return
    } catch (error) {
      // Refused by its workspace, or joined and unable to connect: said as that, not as another address to try.
      if (error instanceof Error && 'code' in error && (error.code === 'Refused' || error.code === 'JoinedUnreachable')) throw error
      if (heard) answered ??= address
      tried.push({ address, result: heard ? 'answered' : resultOf(error) })
    }
  }
  if (answered !== undefined)
    throw failed(
      'Unreachable',
      `The workspace answered at ${answered}, but this worker couldn’t join with what it said. Make a new code in Settings › Computers, then run its line.`,
    )
  throw failed('Unreachable', unreachableWords(tried, (system.network ?? ownNetwork)()))
}

/** What its enrollment keeps: the addresses its workspace gave it, and who it is to its workspace; none before it enrolled. */
const enrolledAs = async () => {
  const folder = workerFolder()
  const lines = (await readPrivate(join(folder, 'enrollment'), 16384))?.toString('utf8').split('\n') ?? []
  const [ca, cert, key] = await Promise.all(
    ['home-ca.pem', 'worker.pem', 'worker.key'].map(async (name) => (await readPrivate(join(folder, name), 65536))?.toString('utf8')),
  )
  const identity: WorkerIdentity | undefined =
    ca === undefined || cert === undefined || key === undefined || lines[2] === undefined || lines[2] === ''
      ? undefined
      : { ca, cert, key, serverName: lines[2] }
  return { lines, addresses: lines.slice(3).filter((line) => line !== ''), identity }
}

/** Each address tried as its own connection is made, where it has what that takes; else as far as TCP. */
const reachWith = async ({ addresses, identity }: Awaited<ReturnType<typeof enrolledAs>>) => {
  const dial = system.dial ?? (identity === undefined ? undefined : workspaceDial(identity))
  return { tried: await reachWorkspace(addresses, dial === undefined ? {} : { dial }) }
}

/** The most addresses an enrollment keeps. */
const MAX_ADDRESSES = 16
const ADDRESS = /^[A-Za-z0-9.:[\]_-]{1,270}$/u

/**
 * Whether its workspace takes it at each address its enrollment names, and its own network (worker/workerReach.ts). `add`: the
 * addresses its workspace has now, put first where it lacks them; the worker tries them as it tries its workspace next, and its service
 * is started where it isn't running. One running isn't started again: it may hold runs it kept going.
 */
export const reach = async (out: (text: string) => void, add: ReadonlyArray<string> = [], expected?: string) => {
  const enrolled = await enrolledAs()
  if (enrolled.addresses.length === 0) throw failed('NotEnrolled', 'This worker isn’t enrolled with a workspace yet.', 'reach')
  // Asked about one worker, and enrolled as another since, as with another workspace: nothing tried, written or started.
  if (expected !== undefined && enrolled.lines[1] !== expected)
    throw failed('OtherEnrollment', 'This computer is enrolled as another worker now, as with another workspace.', 'reach')
  const given = add.filter((one) => ADDRESS.test(one))
  const addresses = [...new Set([...given, ...enrolled.addresses])].slice(0, MAX_ADDRESSES)
  const refreshed = addresses.some((one) => !enrolled.addresses.includes(one))
  if (refreshed) {
    await writePrivate(join(workerFolder(), 'enrollment'), [...enrolled.lines.slice(0, 3), ...addresses].join('\n') + '\n', true)
    // The worker reads them again as it tries its workspace next, so one running isn't started again: unconnected, it may hold
    // runs it kept going, which a restart would end. One that isn't running is started, on them.
    await systemctl('start', SERVICE).catch(() => undefined)
  }
  const { tried } = await reachWith({ ...enrolled, addresses })
  say(out, { step: 'reach', state: 'done', tried, own: (system.network ?? ownNetwork)(), ...(refreshed ? { refreshed: true } : {}) })
  return tried
}

export const listAgents = async (out: (text: string) => void) => {
  const folder = workerFolder()
  // The worker reads the file again with its heartbeats: the workspace hears of it within seconds, a task running or not.
  const { agents: found } = await checkAgents(folder)
  say(out, { step: 'agents', state: 'done', agents: found })
}

/** What an install's failure is, in a sentence: its own where it has one. */
const installWords = (error: unknown) =>
  typeof error === 'object' && error !== null && 'summary' in error && typeof error.summary === 'string'
    ? error.summary
    : error instanceof Error
      ? error.message
      : 'Its program couldn’t be brought onto this worker.'

/**
 * An agent's own program onto the worker, where it isn't there yet: Claude Code's or Codex's adopted from a release
 * here that carries it, else downloaded, checked and kept, said as the sign-in's `getting` steps; then its launch
 * names it. One Althar can't download is the person's to install there, which it says, with its maker's page.
 */
export const bringAgent = async (id: string, out: (text: string) => void) => {
  const agent = system.agents().find((one) => one.id === id)
  if (agent === undefined || agent.installed !== false) return
  const name = agent.definition.name
  if (agent.downloadable !== true)
    throw failed(
      'NotInstalled',
      `${name} isn’t on this worker, and Althar can’t download it there. Install it on the worker${agent.guide === undefined ? '' : ` (${agent.guide})`}, then sign it in.`,
      'sign-in',
    )
  let said = 0
  const getting = (bytes: number, totalBytes: number | undefined) =>
    say(out, { step: 'sign-in', kind: 'getting', name, bytes, ...(totalBytes === undefined ? {} : { totalBytes }) })
  getting(0, undefined)
  const program = programFolder()
  const current = await fs.realpath(join(program, 'current')).catch(() => undefined)
  try {
    await system.bring(agent.id, await releasesHere(program, current), (bytes, total) => {
      if (Date.now() - said < 1000) return
      said = Date.now()
      getting(bytes, total)
    })
  } catch (error) {
    throw failed('CannotDownload', installWords(error), 'sign-in')
  }
  say(out, { step: 'sign-in', kind: 'got', name })
  // Its launch names it now; with no release current yet, nothing launches, and enrolling writes them.
  if (current !== undefined) await writeAgents(workerFolder(), join(program, 'current'))
}

/**
 * The programs of the agents signed in here, there for `release` before the worker runs on it: each adopted from a
 * release here that carries it, else downloaded. The updater runs it with the new release's own commands, whose pins
 * are the ones it needs; its check runs it too, for one that went missing. An agent that can’t be brought is
 * said, and the rest go on; how many couldn't is what it returns.
 */
export const prepareAgents = async (release: string, out: (text: string) => void, wanted: ReadonlyArray<string> = []) => {
  const folder = workerFolder()
  const signedIn = ((await readPrivate(join(folder, 'signed-in'), 4096))?.toString('utf8') ?? '').split('\n').filter((line) => line !== '')
  const listed = system.agents(release)
  const program = programFolder()
  const current = await fs.realpath(join(program, 'current')).catch(() => undefined)
  let missing = 0
  for (const id of new Set([...signedIn, ...wanted])) {
    const agent = listed.find((one) => one.id === id)
    if (agent === undefined || agent.installed !== false || agent.downloadable !== true) continue
    say(out, { step: 'prepare', state: 'started', agent: id })
    try {
      const how = await system.bring(agent.id, await releasesHere(program, current))
      say(out, { step: 'prepare', state: 'done', agent: id, how })
    } catch (error) {
      missing += 1
      say(out, { step: 'prepare', state: 'failed', agent: id, code: 'CannotDownload', message: installWords(error) })
    }
  }
  return missing
}

/**
 * An agent's sign-in, as on a workspace: its steps said, a pasted code or the browser's way back read from `input`; checked
 * again once it ends.
 */
export const signIn = async (id: string, way: SignInWay, out: (text: string) => void, input: NodeJS.ReadableStream = process.stdin) => {
  if (system.agents().find((one) => one.id === id) === undefined) throw failed('UnknownAgent', 'This worker has no such agent.')
  // Its own program first, where the worker hasn't it yet.
  await bringAgent(id, out)
  const agent = system.agents().find((one) => one.id === id)
  if (agent === undefined) throw failed('UnknownAgent', 'This worker has no such agent.')
  await new Promise<void>((resolve) => {
    const lines = createInterface({ input })
    // Where the agent's own page comes back to, on this worker's loopback: the one place a callback is ever taken.
    let callback: SignInCallback | null = null
    let brought = false
    const comesBack = (link: string | null) => {
      callback ??= callbackOf(link ?? '')
      return callback === null ? {} : { callback: true }
    }
    const bring = async (given: string) => {
      const path = callback === null || brought ? null : callbackIn(callback, given)
      if (callback === null || path === null) return say(out, { step: 'sign-in', kind: 'called-back', status: 400 })
      brought = true
      say(out, { step: 'sign-in', kind: 'called-back', ...(await bringBack(callback, path)) })
    }
    let handle: ReturnType<typeof startSignInFlow> = null
    handle = startSignInFlow(
      agent.definition,
      (event) => {
        say(out, { step: 'sign-in', ...event, ...(event.kind === 'browser' ? comesBack(event.link) : {}) })
        if (event.kind === 'done' || event.kind === 'failed') {
          lines.close()
          resolve()
        }
      },
      // The window opens what it would have opened: this worker has no browser.
      { way, node: process.execPath, openUrl: (url) => say(out, { step: 'sign-in', kind: 'open', url, ...comesBack(url) }) },
    )
    if (handle === null) {
      // Its sign-in is its own command, in a terminal on the worker: what to run there, as it would be typed. The window
      // gives it with the SSH address it reaches the worker by, and checks again once it is run.
      if (agent.definition.signIn.inApp === undefined && agent.definition.signIn.login !== '')
        say(out, { step: 'sign-in', kind: 'terminal', command: homeSaid(agent.definition.signIn.login) })
      else say(out, { step: 'sign-in', kind: 'failed', message: 'This agent doesn’t sign in that way on a worker.' })
      lines.close()
      return resolve()
    }
    lines.on('line', (line) => {
      try {
        const message = JSON.parse(line) as { paste?: unknown; callback?: unknown; cancel?: unknown }
        if (typeof message.paste === 'string') handle?.paste(message.paste)
        if (typeof message.callback === 'string') void bring(message.callback)
        if (message.cancel === true) {
          handle?.cancel()
          resolve()
        }
      } catch {
        // Not a message for it.
      }
    })
    lines.on('close', () => {
      handle?.cancel()
      resolve()
    })
  })
  await listAgents(out)
  // Signed in: started once, which also says its models there.
  await check(out).catch(() => undefined)
}

/**
 * The release its workspace named (`update-to`, which the worker keeps as its workspace asks: apps/worker's update.rs), got and moved
 * to: that version exactly, a worker release signed by the key the worker was installed with, into a folder of its own
 * (`bundle-<sha256>`, which nothing changes once it is there), and the worker started again on it. Its workspace names its own
 * release as the worker connects on another, so the two run one release; an older one, where the workspace is older, too.
 * Nothing runs it otherwise: no timer, no feed of newer releases. While a task runs here it says so and waits, its workspace
 * asking again once it's free, unless the person said to update anyway: then what runs here stops, and it moves now.
 */
export const update = async (out: (text: string) => void, fetcher: typeof fetch = fetch) => {
  const folder = workerFolder()
  const asked = await askedRelease(folder)
  // None named, as by an older workspace: nothing to move to.
  if (asked === undefined) return noUpdate(out)
  const program = programFolder()
  const current = await fs.realpath(join(program, 'current'))
  const keys = [(await fs.readFile(join(current, '.release-key'), 'utf8')).trim()]
  const installed = authenticateRelease(await fs.readFile(join(current, '.manifest')), keys, ARCH)
  // The one installed: nothing to move to. A worker installed from a workspace’s release, before workers had their own, moves
  // to the worker’s own of the same release.
  const on = installed.manifest.version
  if (asked.release === on && installed.manifest.product === 'worker') {
    await fs.rm(join(folder, ASKED), { force: true })
    return noUpdate(out)
  }
  // Said once: a later run (Update on the worker by hand) takes the same release, and waits for its tasks again.
  if (asked.anyway) await writePrivate(join(folder, ASKED), `${asked.release}\n`, true)
  const failure = (code: string, message: string) => say(out, { step: 'update', state: 'failed', code, version: asked.release, message })
  let bytes: Uint8Array
  try {
    bytes = await getUpdateBytes(await manifestAddress(folder, asked.release), 262_144, fetcher)
  } catch {
    return failure('NoRelease', `Release ${asked.release} isn’t published for this worker, so it runs on ${on}.`)
  }
  let verified: ReturnType<typeof authenticateRelease>
  try {
    verified = authenticateRelease(bytes, keys, installed.manifest.arch)
    const now = Date.now()
    if (
      verified.manifest.version !== asked.release ||
      verified.manifest.product !== 'worker' ||
      Date.parse(verified.manifest.publishedAt) > now + 300_000 ||
      Date.parse(verified.manifest.expiresAt) <= now
    )
      throw new Error('Not the release asked for.')
  } catch {
    return failure('ReleaseRejected', `Release ${asked.release} failed its check here, so the worker runs on ${on}.`)
  }
  // One that couldn't start here, or didn't stay up, isn't tried again: its workspace names another once it updates.
  if ((await readPrivate(join(folder, DID_NOT_START), 64).catch(() => null))?.toString('utf8').trim() === asked.release)
    return noUpdate(out, { held: asked.release, why: 'did-not-start' })
  const waiting = () => say(out, { step: 'update', state: 'waiting', version: asked.release })
  if (!asked.anyway && (await busy())) return waiting()
  // A release that knows it comes as its base, without the agents' own programs: those of the agents signed in here are
  // readied by its own commands before the worker moves to it (`prepare`). One from before comes whole.
  const first = verified.manifest.base ?? {
    ...verified.manifest.archive,
    files: verified.manifest.files,
    unpackedBytes: verified.manifest.unpackedBytes,
  }
  const target = join(program, `bundle-${first.sha256}`)
  /** The agents signed in here the release couldn't bring, which it moves without, saying so; their programs come later. */
  let missing: ReadonlyArray<string> = []
  const readied = async (release: string) => {
    try {
      missing = (await system.prepare(release)) ?? []
      return true
    } catch {
      // Not moved to: the worker runs on as it was, and its workspace asks again as it next connects.
      failure('NotReady', 'The agents signed in here couldn’t be readied for the new release. The worker runs on as it was.')
      return false
    }
  }
  // Got and unpacked before, by an update a task kept from moving to it, or the release before it: it's there whole, as a
  // release only comes to its folder once it is, and is readied again, for an agent signed in since.
  const staged = await fs.stat(target).then(
    (stat) => stat.isDirectory(),
    () => false,
  )
  if (staged) {
    if (!(await readied(target))) return
  } else {
    const scratch = join(program, `.update-${process.pid}`)
    await fs.rm(scratch, { recursive: true, force: true })
    await privateDirectory(scratch, true)
    try {
      await downloadRelease(first, join(scratch, 'release.tar.gz'), fetcher)
      await extractRelease(join(scratch, 'release.tar.gz'), join(scratch, 'release'), first)
      await fs.rm(join(scratch, 'release.tar.gz'))
      await fs.writeFile(join(scratch, 'release', '.manifest'), bytes, { mode: 0o600 })
      await fs.writeFile(join(scratch, 'release', '.release-key'), `${keys[0]}\n`, { mode: 0o600 })
      if (!(await readied(join(scratch, 'release')))) return
      await fs.rm(target, { recursive: true, force: true })
      await fs.rename(join(scratch, 'release'), target)
    } finally {
      await fs.rm(scratch, { recursive: true, force: true })
    }
  }
  // One whose worker can't start here at all (its processor, a library it needs) isn't moved to, nor tried again.
  if (!(await system.starts(target))) {
    await writePrivate(join(folder, DID_NOT_START), `${asked.release}\n`, true)
    await fs.rm(target, { recursive: true, force: true })
    return failure('DidNotStart', `Release ${asked.release} couldn’t start on this worker. The worker runs on as it was.`)
  }
  // Getting it took a while, and its workspace may have started a task here meanwhile (it doesn't while it waits for this): the
  // worker isn't started again under one, unless the person said to update anyway. The release stays unpacked, and its
  // workspace asks again once the worker is free. Anyway, what runs here stops first, and is seen stopped: else it runs on,
  // on the release it has, and the worker with it.
  if (asked.anyway) {
    if (!(await stopRuns())) return failure('NotStopped', `The work running there couldn’t be stopped, so the worker runs on ${on}.`)
  } else if (await busy()) return waiting()
  const was = (await readPrivate(join(folder, 'release'), 64))?.toString('utf8') ?? `${HOST_VERSION}\n`
  /** `current` pointed at `release`, and the worker started again on it, its launches, links and units its. */
  const moveTo = async (release: string, version: string) => {
    await pointAt(program, release)
    await writePrivate(join(folder, 'release'), version, true)
    await writeAgents(folder, join(program, 'current'))
    await linkAll(folder, join(program, 'current'))
    // Its update runs from the release it's on: a worker's own runs its own entry.
    await writeUnits(folder, program)
    await systemctl('daemon-reload')
    await systemctl('restart', SERVICE)
  }
  // One that doesn't stay up, or that couldn't be started on at all (its units, systemd), goes back to the release
  // before, at once, rather than starting again and again, and isn't tried again.
  const up = await moveTo(target, `${asked.release}\n`)
    .then(() => system.stays())
    .catch(() => false)
  if (!up) {
    const back = await moveTo(current, was).then(
      () => true,
      () => false,
    )
    await writePrivate(join(folder, DID_NOT_START), `${asked.release}\n`, true)
    // Its folder goes only where `current` no longer points at it.
    if ((await fs.realpath(join(program, 'current')).catch(() => target)) !== target) await fs.rm(target, { recursive: true, force: true })
    return failure(
      'DidNotStart',
      back
        ? `Release ${asked.release} didn’t stay up on this worker, so it went back to ${was.trim()}.`
        : `Release ${asked.release} didn’t stay up on this worker, and going back to ${was.trim()} failed: run its update there.`,
    )
  }
  await fs.rm(join(folder, ASKED), { force: true })
  // The release before it stays, for a step back; older ones go.
  // By name: `current` is a real path, which a folder reached through a link doesn't spell the same.
  for (const entry of await fs.readdir(program))
    if (entry.startsWith('bundle-') && entry !== basename(target) && entry !== basename(current))
      await fs.rm(join(program, entry), { recursive: true, force: true })
  // An agent signed in here that couldn't be brought for it: the worker moved all the same, and its check brings it later.
  say(out, { step: 'update', state: 'done', version: asked.release, ...(missing.length > 0 ? { missing } : {}) })
}

/** Beside `signed-in`: the release its workspace last named (apps/worker's update.rs `ASKED`), and whether to move whatever runs. */
const ASKED = 'update-to'

/** The release its workspace named, where it named one. */
const askedRelease = async (folder: string) => {
  const lines = ((await readPrivate(join(folder, ASKED), 128).catch(() => null))?.toString('utf8') ?? '').split('\n')
  const release = lines[0]?.trim() ?? ''
  return /^\d{1,9}\.\d{1,9}\.\d{1,9}$/u.test(release) ? { release, anyway: lines[1]?.trim() === 'anyway' } : undefined
}

/**
 * Where a release's worker manifest is: beside the workspace's on Althar's releases page, under its own tag, or under the
 * address `release-base` names, for a lab's releases of its own.
 */
const manifestAddress = async (folder: string, release: string) => {
  const base = (await readPrivate(join(folder, 'release-base'), 2048).catch(() => null))?.toString('utf8').trim()
  return `${base === undefined || base === '' ? RELEASES : base.replace(/\/+$/u, '')}/host-v${release}/althar-worker-linux-${ARCH}.json`
}
const RELEASES = 'https://github.com/AltharIDE/althar/releases/download'

/**
 * Stops what runs here, the person having said to update anyway: its agents' runs and the commands run in its tasks'
 * folders. Whether they stopped: systemd said so, and none of them runs now.
 */
const stopRuns = async () => {
  try {
    await systemctl('stop', 'althar-agent-*', 'althar-wpr_*')
  } catch {
    return false
  }
  return !(await busy())
}

/** The release it last moved to that couldn't start here, or didn't stay up: not tried again. */
const DID_NOT_START = 'update-did-not-start'

/** No release to move to: said, with the one it holds back where it does; and its check again. */
const noUpdate = async (out: (text: string) => void, held?: { readonly held: string; readonly why: 'did-not-start' }) => {
  say(out, { step: 'update', state: 'current', version: HOST_VERSION, ...held })
  // Not while it works: its check again, for what changed on it (a lead's fix, a sign-in run out).
  if (!(await busy())) await check(out).catch(() => undefined)
}

/** The releases on this computer a part may be lent from: the one it runs first, then the rest. */
const releasesHere = async (program: string, current?: string) => {
  const others = (await fs.readdir(program).catch(() => [] as string[]))
    .filter((entry) => entry.startsWith('bundle-'))
    // By name: `current` is a real path, which a folder reached through a link doesn't spell the same.
    .filter((entry) => current === undefined || entry !== basename(current))
    .map((entry) => join(program, entry))
  return current === undefined ? others : [current, ...others]
}

/**
 * `althar-host worker …`: the window's, over SSH or with a code. Exits 1 with its words where it can't. A code's `join`
 * is run by the person in a terminal, who reads its failure as a plain line too (`plain`), not only as JSON.
 */
export const workerMain = async (
  args: ReadonlyArray<string>,
  out: (text: string) => void,
  plain?: (text: string) => void,
): Promise<number> => {
  const [command, ...rest] = args
  const flag = (name: string) => {
    const at = rest.indexOf(name)
    return at === -1 ? undefined : rest[at + 1]
  }
  try {
    switch (command) {
      case 'install':
        await install(flag('--program') ?? '', out)
        return 0
      case 'enroll': {
        const grant: unknown = JSON.parse(Buffer.from(flag('--grant') ?? '', 'base64url').toString('utf8'))
        // The computer this was set up from, where that is the workspace: first, on the workspace's worker port.
        const host = flag('--first') ?? ''
        const port = (grant as { port?: unknown }).port
        const first = host === '' || typeof port !== 'number' ? [] : [`${host.includes(':') ? `[${host}]` : host}:${port}`]
        await enroll(grant, out, first)
        return 0
      }
      case 'join':
        await join_(flag('--code') ?? '', flag('--name') ?? '', out)
        return 0
      case 'agents':
        await listAgents(out)
        return 0
      case 'sign-in': {
        const way = flag('--way') === 'device' ? 'device' : 'browser'
        await signIn(flag('--agent') ?? '', way, out)
        return 0
      }
      case 'update':
        await update(out)
        return 0
      case 'check': {
        const wanted = rest[0] === '--agents' ? rest.slice(1) : []
        if (wanted.length > 32 || wanted.some((id) => !/^[a-z][a-z0-9-]{0,47}$/u.test(id)))
          throw failed('InvalidRequest', 'The workspace asked for an invalid agent list.', 'check')
        const found = await check(out, wanted)
        // A later check retries programs still missing, and an agent signed in here that couldn't start, without
        // repeatedly probing an agent whose sign-in is local; the worker waits longer after each that fails (`Provisioning`).
        return wanted.length > 0 &&
          (!found.sandbox.starts ||
            found.agents.some((agent) => wanted.includes(agent.id) && agent.signedIn && agent.started === false) ||
            system.agents().some((agent) => wanted.includes(agent.id) && agent.downloadable && agent.installed === false))
          ? 1
          : 0
      }
      case 'reach': {
        // Each address after --add, up to the next flag; --worker, the worker the window asks about.
        const at = rest.indexOf('--add')
        const worker = flag('--worker')
        if (worker !== undefined && !/^wrk_[a-f0-9]{32}$/u.test(worker)) throw failed('InvalidRequest', 'That isn’t a worker.', 'reach')
        await reach(out, at === -1 ? [] : rest.slice(at + 1).filter((one) => !one.startsWith('--')), worker)
        return 0
      }
      case 'prepare':
        // The updater's, with this release's own commands: the programs of the agents signed in here, for it. One it
        // couldn't bring is said, and doesn't keep the worker from moving to it: its check brings it later.
        await prepareAgents(running(), out)
        return 0
      case 'version':
        // What a release says it is, for its packaging to check against what it signs (updates/publish.ts).
        say(out, { step: 'version', state: 'done', version: HOST_VERSION, arch: ARCH })
        return 0
      case 'sandbox':
        await allowSandbox(out)
        return 0
      case 'programs': {
        // The programs its workspace's MCP servers start, as its heartbeats ask: each found, or installed where a package
        // runner is missing. 1 where one isn't there, so the worker looks again sooner (`Provisioning`).
        if (rest.length > MAX_PROGRAMS || rest.some((program) => !SERVER_PROGRAM.test(program)))
          throw failed('InvalidRequest', 'The workspace asked for an invalid program.', 'programs')
        const folder = workerFolder()
        const found = await checkPrograms({ folder, current: join(programFolder(), 'current'), programs: rest }, system.check, (tool) =>
          anyTool(join(folder, 'tools'), tool),
        )
        say(out, { step: 'programs', state: 'done', found: found.map(({ name, path }) => ({ name, found: path !== undefined })) })
        return found.every(({ path }) => path !== undefined) ? 0 : 1
      }
      case 'tools':
        // Plain lines, which the worker keeps as its setup's output: `path\t<folder>` for each tool, or why not.
        try {
          await installTools(join(workerFolder(), 'tools'), rest, out)
          return 0
        } catch (error) {
          out(`${error instanceof Error ? error.message : 'A tool couldn’t be installed.'}\n`)
          return 1
        }
      default:
        say(out, { step: 'worker', state: 'failed', code: 'InvalidRequest', message: 'Unknown worker command.' })
        return 64
    }
  } catch (error) {
    const code = error instanceof Error && 'code' in error && typeof error.code === 'string' ? error.code : 'Failed'
    const step = error instanceof Error && 'step' in error && typeof error.step === 'string' ? error.step : command
    const message = error instanceof Error ? error.message : 'The worker couldn’t be set up.'
    say(out, { step: step ?? 'worker', state: 'failed', code, message })
    if (command === 'join') plain?.(`\n${message}\n`)
    return 1
  }
}
