import { spawn, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { createServer, type AddressInfo, type Server, type Socket } from 'node:net'
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  renameSync,
  readFileSync,
  realpathSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, relative } from 'node:path'
import type { Writable } from 'node:stream'

import { AgentRunOutcome } from '@althar/worker-protocol'
import type { HomeSaid, WorkerSays } from '@althar/worker-protocol/testing'
import { FAKE_SCRIPT } from '@althar/provider-adapters/testing'

import { FAKE_AGENT } from './programs'

/*
 * What a worker does with the work it is given, for a scenario that has one do it: each task's folder kept, with git and a shell for
 * real and none of a worker's sandbox (apps/worker), its agents, commands and terminals run there, and both kept while its workspace
 * is away. Its agents are the fake one, each a process of its own playing the scenario's turns.
 */

const SNAPSHOT = 'refs/althar/worker-snapshot'
const HEAD = 'refs/althar/worker-head'
/** The most one frame carries. */
const CHUNK = 2_048
/** The most of a run's connections to the workspace's tools at once (`LIMIT`, apps/worker/src/agent_tools.rs). */
const TOOLS_AT_ONCE = 4
/** When what its leads commit is dated. */
const DATED = '2026-12-01T10:00:00Z'
const { EXITED, STOPPED, UNCONFIRMED } = AgentRunOutcome

type Frame<K extends NonNullable<HomeSaid['case']>> = Extract<HomeSaid, { case: K }>['value']
type Said<K extends NonNullable<WorkerSays>['case']> = Extract<NonNullable<WorkerSays>, { case: K }>['value']
type Say = (payload: WorkerSays) => void
/** Carries what an agent of a run asks of the workspace's tools. */
export type Asks = (runId: string, socket: Socket) => void
type Source = NonNullable<Frame<'start'>['source']>

const git = (at: string, ...args: ReadonlyArray<string>) => {
  const env = { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_SYSTEM: '/dev/null', GIT_COMMITTER_DATE: DATED }
  const ran = spawnSync('git', args, { cwd: at, env, maxBuffer: 256 * 1024 * 1024 })
  if (ran.status !== 0) throw new Error(`git ${args.join(' ')} in ${at}: ${ran.stderr.toString()}`)
  return ran.stdout
}
const asked = (at: string, ...args: ReadonlyArray<string>) =>
  git(at, ...args)
    .toString()
    .trimEnd()
/** What a frame of the workspace's always carries, or names of what this worker has: a workspace that sent otherwise is at fault. */
const given = <T>(value: T | undefined, what: string): T => {
  if (value === undefined) throw new Error(`The workspace sent no ${what} this worker has`)
  return value
}
const sha = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest()

interface Running {
  readonly pid: number
  readonly input: Writable
  /** Its own copy, where a helper has one. */
  readonly copy: string | undefined
  printed: Buffer
  ended: { readonly outcome: AgentRunOutcome; readonly exitCode?: number } | undefined
  stopping: boolean
}
interface Run {
  readonly folder: string
  /** Its repositories' folders, by the id of each. */
  readonly repositories: ReadonlyMap<string, string>
  readonly isTaskFolder: boolean
  readonly running: Map<string, Running>
  /** The stream that has it now. */
  on: Say | undefined
  /** Where its agents reach the workspace's tools, and the way there while its workspace is. */
  readonly tools: Server
  asks: Asks | undefined
}

/** What arrives of something large, until it all has. */
interface Arriving {
  readonly size: number
  readonly bytes: Array<Uint8Array>
  readonly whole: (bytes: Buffer) => void
}
const arrived = (arriving: Arriving | undefined, bytes: Uint8Array) => {
  const one = given(arriving, 'file for these bytes')
  one.bytes.push(bytes)
  if (one.bytes.reduce((sum, part) => sum + part.length, 0) < one.size) return one
  one.whole(Buffer.concat(one.bytes))
  return undefined
}

const chunks = (bytes: Uint8Array) =>
  Array.from({ length: Math.ceil(bytes.length / CHUNK) }, (_, at) => bytes.subarray(at * CHUNK, (at + 1) * CHUNK))

/** A worker's folders, and what runs in them, its agents by the script at a socket. */
export const workerFolders = (script: string) => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-worker-of-the-harness-')))
  const history = join(root, 'history.git')
  const runs = new Map<string, Run>()

  /** A checkout made of what was sent, or the one kept there brought to it, what it had besides set aside first. */
  const made = (at: string, source: Source, bytes: Uint8Array, runId: string) => {
    if (existsSync(join(at, '.git'))) {
      git(at, 'add', '-A')
      const [head, tree] = [asked(at, 'rev-parse', 'HEAD'), asked(at, 'write-tree')]
      const known = source.known.includes(head) || source.head === head
      if (tree !== asked(at, 'rev-parse', 'HEAD^{tree}') || !known)
        git(at, 'update-ref', `refs/althar/set-aside/${runId}`, asked(at, 'commit-tree', tree, '-p', head, '-m', 'Set aside'))
    } else {
      mkdirSync(at, { recursive: true })
      git(at, 'init', '--quiet', '-b', 'main')
      for (const [name, value] of Object.entries({ 'user.name': 'A worker', 'user.email': 'worker@example.invalid' }))
        git(at, 'config', name, value)
    }
    if (existsSync(history)) git(at, 'fetch', '--quiet', history, '+refs/*:refs/history/*')
    else {
      mkdirSync(history)
      git(history, 'init', '--quiet', '--bare')
    }
    const bundle = join(at, '.git', 'sent.bundle')
    writeFileSync(bundle, bytes)
    git(at, 'fetch', '--quiet', bundle, `+${SNAPSHOT}:${SNAPSHOT}`)
    git(at, 'checkout', '--quiet', '--force', '--detach', source.head)
    git(at, 'read-tree', '-u', '--reset', SNAPSHOT)
    git(at, 'read-tree', source.head)
    git(history, 'fetch', '--quiet', at, `+${SNAPSHOT}:refs/sent/${sha(bytes).toString('hex')}`)
  }

  const exits = (say: Say | undefined, managed: Frame<'managedStop'>, ended: NonNullable<Running['ended']>) =>
    say?.({ case: 'managedExit', value: { managed, ...ended } })
  const prints = (say: Say | undefined, managed: Frame<'managedStop'>, bytes: Uint8Array) => {
    for (const data of chunks(bytes)) say?.({ case: 'managedOutput', value: { managed, data } })
  }
  const kills = (pid: number) => {
    try {
      process.kill(-pid, 'SIGKILL')
    } catch {
      // It has gone.
    }
  }

  const starts = (
    managed: Frame<'managedStop'>,
    at: string,
    command: ReadonlyArray<string>,
    copy?: string,
    more: Readonly<Record<string, string>> = {},
  ) => {
    const run = given(runs.get(managed.runId), 'run')
    const [file = '', ...args] = command
    const env = { ...process.env, PS1: '$ ', ENV: '', ALTHAR_WORKER: '1', ...more }
    const child = spawn(file, args, { cwd: at, env, detached: true, stdio: ['pipe', 'pipe', 'pipe'] })
    const running: Running = {
      pid: child.pid ?? 0,
      input: child.stdin,
      copy,
      printed: Buffer.alloc(0),
      ended: undefined,
      stopping: false,
    }
    run.running.set(managed.commandId, running)
    run.on?.({ case: 'managedReady', value: managed })
    const hears = (bytes: Buffer) => {
      running.printed = Buffer.concat([running.printed, bytes])
      prints(run.on, managed, bytes)
    }
    child.stdout.on('data', hears)
    // An agent's own words go to its worker's log, never among what it says.
    if (more[FAKE_SCRIPT] === undefined) child.stderr.on('data', hears)
    else child.stderr.resume()
    child.stdin.on('error', () => undefined)
    child.once('close', (code) => {
      running.ended = running.stopping ? { outcome: STOPPED } : { outcome: EXITED, exitCode: code ?? 137 }
      exits(run.on, managed, running.ended)
    })
  }

  /** Starts the fake agent, which plays the scenario's next session of its role. */
  const agent = (managed: Frame<'managedStop'>, at: string, copy?: string) =>
    starts(managed, at, [process.execPath, FAKE_AGENT], copy, {
      [FAKE_SCRIPT]: script,
      // What it commits is of a date of its own, so the same work makes the same commit.
      GIT_AUTHOR_DATE: DATED,
      GIT_COMMITTER_DATE: DATED,
    })

  /** A repository's checkout of a run's, or a helper's own copy. */
  const checkoutOf = (runId: string, folderId: string) => {
    const run = given(runs.get(runId), 'run')
    return run.running.get(folderId)?.copy ?? join(run.folder, run.repositories.get(folderId) ?? '')
  }
  const runningOf = (managed: Frame<'managedStop'> | undefined) => {
    const { runId, commandId } = given(managed, 'command')
    return runs.get(runId)?.running.get(commandId)
  }

  const listingOf = (file: Said<'fileListing'>['file'], at: string): Said<'fileListing'> => {
    const files: Array<{ path: string; size: number }> = []
    const walk = (folder: string) => {
      for (const entry of readdirSync(folder, { withFileTypes: true }).toSorted((a, b) => (a.name < b.name ? -1 : 1))) {
        const path = join(folder, entry.name)
        if (entry.isDirectory()) walk(path)
        else files.push({ path: relative(at, path), size: statSync(path).size })
      }
    }
    const there = existsSync(at)
    if (there) walk(at)
    return { file, unavailable: !there, files }
  }
  const sendsFile = (say: Say, file: Said<'fileResult'>['file'], at: string, part?: Frame<'fileRequest'>['part']) => {
    if (!existsSync(at)) return say({ case: 'fileResult', value: { file, unavailable: true } })
    const whole = readFileSync(at)
    const from = Number(part?.offset ?? 0)
    const sent = part === undefined ? whole : whole.subarray(from, from + part.length)
    const more = part === undefined ? {} : { total: BigInt(whole.length), version: sha(whole).toString('hex') }
    say({ case: 'fileResult', value: { file, size: sent.length, sha256: sha(sent), ...more } })
    for (const data of chunks(sent)) say({ case: 'fileChunk', value: { file, data } })
  }

  /** What a checkout has changed since a base. */
  const sendsBack = (say: Say, at: string, runId: string, base: Frame<'reconcile'>['checkouts'][number]) => {
    const of = { runId, workspaceId: base.workspaceId }
    if (!existsSync(join(at, '.git'))) return say({ case: 'snapshot', value: { ...of, unavailable: true } })
    git(at, 'add', '-A')
    const [head, tree] = [asked(at, 'rev-parse', 'HEAD'), asked(at, 'write-tree')]
    const from = base.patchFromHead ? `${head}^{tree}` : base.baseTree
    const patch = git(at, 'diff', '--binary', '--full-index', '--no-renames', from, tree)
    let commits: Buffer = Buffer.alloc(0)
    if (head !== base.baseHead) {
      const bundle = join(at, '.git', 'back.bundle')
      git(at, 'update-ref', HEAD, head)
      git(at, 'bundle', 'create', '--quiet', bundle, HEAD, `^${base.baseHead}`)
      commits = readFileSync(bundle)
    }
    const sizes = { size: patch.length, sha256: sha(patch), commitsSize: commits.length, commitsSha256: sha(commits) }
    say({ case: 'snapshot', value: { ...of, tree, head, ...sizes, patchFromHead: base.patchFromHead } })
    for (const data of chunks(patch)) say({ case: 'patch', value: { runId, data } })
    for (const data of chunks(commits)) say({ case: 'commits', value: { runId, data } })
  }

  /** Does what one stream is told, `next` called as it takes work, for another to wait beside it. */
  const serves = (say: Say, asks: Asks, next: () => void) => {
    let sources: Arriving | undefined
    let others: Arriving | undefined
    let copying: Arriving | undefined
    let putting: Arriving | undefined
    let bringing: Arriving | undefined
    const taking: Array<Frame<'resume'>['helpers'][number]> = []
    const stops = (runId: string) => {
      const run = runs.get(runId)
      runs.delete(runId)
      for (const one of run?.running.values() ?? []) kills(one.pid)
      run?.tools.close()
      return run
    }
    const opens = (start: Frame<'start'>, bytes: Buffer) => {
      const folder = join(root, start.taskFolder ? start.workspaceId : start.runId)
      const setAside: Array<{ workspaceId: string; runId: string; commit: string }> = []
      let from = 0
      const takes = (workspaceId: string, directory: string, source: Source) => {
        const at = join(folder, directory)
        made(at, source, bytes.subarray(from, from + source.size), start.runId)
        from += source.size
        const kept = asked(at, 'for-each-ref', '--format=%(refname:lstrip=3) %(objectname)', 'refs/althar/set-aside/')
        for (const line of kept.split('\n').filter((one) => one !== '')) {
          const [runId = '', commit = ''] = line.split(' ')
          setAside.push({ workspaceId, runId, commit })
        }
      }
      if (start.source !== undefined) takes('', '', start.source)
      for (const { workspaceId, directory, source } of start.repositories) if (source !== undefined) takes(workspaceId, directory, source)
      const repositories = new Map(start.repositories.map((one) => [one.workspaceId, one.directory]))
      let carried = 0
      const waiting: Array<Socket> = []
      // As a worker does, it carries no more at once than its workspace takes: the next waits until one is over.
      const carries = () => {
        const asks = runs.get(start.runId)?.asks
        while (carried < TOOLS_AT_ONCE) {
          const socket = waiting.shift()
          if (socket === undefined) return
          if (asks === undefined || socket.destroyed) {
            socket.destroy()
            continue
          }
          carried += 1
          socket.once('close', () => {
            carried -= 1
            carries()
          })
          asks(start.runId, socket)
        }
      }
      // Half open, so one its agent ends is over only once the workspace has ended it too, and its place there is free.
      const tools = createServer({ allowHalfOpen: true }, (socket) => {
        // One that goes while it waits says so to nobody.
        socket.on('error', () => undefined)
        waiting.push(socket)
        carries()
      })
      const run: Run = { folder, repositories, isTaskFolder: start.taskFolder, running: new Map(), on: say, tools, asks }
      runs.set(start.runId, run)
      const setup = start.setup === undefined ? {} : { setup: { outputTail: Buffer.from('set up there\n') } }
      tools.listen(0, '127.0.0.1', () => {
        const toolsPort = start.tools ? (tools.address() as AddressInfo).port : 0
        say({ case: 'ready', value: { runId: start.runId, workspacePath: folder, toolsPort, setAside, ...setup } })
      })
    }
    return (said: HomeSaid) => {
      switch (said.case) {
        case 'start': {
          const start = said.value
          const all = [start.source, ...start.repositories.map((one) => one.source)]
          const size = all.reduce((sum, one) => sum + (one?.size ?? 0), 0)
          // Its setup and its skills come beside its checkouts: it opens once all of it is here.
          const beside = (start.setup?.size ?? 0) + (start.skills?.size ?? 0)
          const coming = new Set(beside === 0 ? ['checkouts'] : ['checkouts', 'beside'])
          let checkouts: Buffer = Buffer.alloc(0)
          const here = (what: string) => {
            coming.delete(what)
            if (coming.size === 0) opens(start, checkouts)
          }
          sources = {
            size,
            bytes: [],
            whole: (bytes) => {
              checkouts = bytes
              here('checkouts')
            },
          }
          others = { size: beside, bytes: [], whole: () => here('beside') }
          return next()
        }
        case 'checkout':
          sources = arrived(sources, said.value.data)
          return
        case 'setupChunk':
        case 'skillsChunk':
          others = arrived(others, said.value.data)
          return
        case 'resume': {
          taking.push(...said.value.helpers)
          if (said.value.more) return
          next()
          const { runId } = said.value
          const run = runs.get(runId)
          const wanted = taking.splice(0)
          // It started again since: it can't say how that ended.
          if (run === undefined) return say({ case: 'exit', value: { runId, outcome: UNCONFIRMED } })
          run.on = say
          run.asks = asks
          for (const [id, one] of run.running)
            if (!wanted.some((helper) => helper.commandId === id)) {
              one.stopping = true
              kills(one.pid)
              run.running.delete(id)
            }
          const helpers = wanted.filter((one) => run.running.has(one.commandId)).map(({ commandId }) => ({ commandId }))
          say({
            case: 'resumed',
            value: { runId, workspacePath: run.folder, toolsPort: (run.tools.address() as AddressInfo).port, helpers },
          })
          for (const { commandId, outputReceived } of wanted) {
            const one = run.running.get(commandId)
            const managed = { runId, commandId } as Frame<'managedStop'>
            if (one === undefined) continue
            prints(say, managed, one.printed.subarray(Number(outputReceived)))
            if (one.ended !== undefined) exits(say, managed, one.ended)
          }
          return
        }
        case 'stop': {
          const run = stops(said.value.runId)
          if (run?.isTaskFolder === false) rmSync(run.folder, { recursive: true, force: true })
          return say({ case: 'exit', value: { runId: said.value.runId, outcome: STOPPED } })
        }
        case 'reconcile': {
          next()
          const { runId, workspaceId, checkouts, canvases } = said.value
          stops(runId)
          const folder = join(root, workspaceId)
          for (const one of checkouts) sendsBack(say, join(folder, one.directory), runId, one)
          if (canvases !== undefined) {
            const at = join(folder, '.althar', 'canvases')
            const listed = listingOf(canvases, at)
            say({ case: 'fileListing', value: listed })
            for (const { path } of listed.files ?? []) sendsFile(say, canvases, join(at, path ?? ''))
          }
          return say({ case: 'exit', value: { runId, outcome: STOPPED } })
        }
        case 'managedStart': {
          const { directory, command } = said.value
          const managed = given(said.value.managed, 'command')
          starts(managed, join(checkoutOf(managed.runId, ''), directory), ['/bin/sh', '-c', command])
          return
        }
        case 'terminalStart': {
          const { directory, cols, rows } = said.value
          const managed = given(said.value.managed, 'command')
          const at = join(checkoutOf(managed.runId, ''), directory)
          // The system's own pseudo-terminal, of the size asked.
          starts(managed, at, ['script', '-qec', `stty cols ${cols} rows ${rows}; exec /bin/sh`, '/dev/null'])
          // Said a moment later, as a worker looks at what is in front now and then: the opening is answered before it, every time.
          setTimeout(() => say({ case: 'terminalFront', value: { managed, name: 'sh' } }), 1_000)
          return
        }
        case 'helperStart': {
          const { directory, checkout } = said.value
          const managed = given(said.value.managed, 'command')
          const { folder } = given(runs.get(managed.runId), 'run')
          if (checkout === undefined) return agent(managed, join(folder, directory))
          // Beside the task's folder, never in it, where its lead would commit it.
          const copy = join(root, `${managed.runId}-${managed.commandId}`)
          const whole = (bytes: Buffer) => {
            made(copy, checkout, bytes, managed.runId)
            agent(managed, join(copy, directory), copy)
          }
          copying = { size: checkout.size, bytes: [], whole }
          return
        }
        case 'helperCheckoutChunk':
          copying = arrived(copying, said.value.data)
          return
        case 'helperInput':
          runningOf(said.value.managed)?.input.write(said.value.data)
          return
        case 'managedStop': {
          const one = runningOf(said.value)
          if (one === undefined) return
          one.stopping = true
          return kills(one.pid)
        }
        case 'snapshot': {
          const { runId, ...base } = said.value
          return sendsBack(say, checkoutOf(runId, base.workspaceId), runId, base as unknown as Frame<'reconcile'>['checkouts'][number])
        }
        case 'filePut': {
          const { file, workspaceId, relativePath, size } = said.value
          const at = join(checkoutOf(given(file, 'file').runId, workspaceId), relativePath)
          const whole = (bytes: Buffer) => {
            mkdirSync(dirname(at), { recursive: true })
            writeFileSync(at, bytes)
            say({ case: 'filePutResult', value: { file } })
          }
          if (size === 0) whole(Buffer.alloc(0))
          else putting = { size, bytes: [], whole }
          return
        }
        case 'filePutChunk':
          putting = arrived(putting, said.value.data)
          return
        case 'fileList': {
          const { file, workspaceId, relativePath } = said.value
          return say({
            case: 'fileListing',
            value: listingOf(file, join(checkoutOf(given(file, 'file').runId, workspaceId), relativePath)),
          })
        }
        case 'fileRequest': {
          const { file, workspaceId, relativePath, part } = said.value
          return sendsFile(say, file, join(checkoutOf(given(file, 'file').runId, workspaceId), relativePath), part)
        }
        case 'refsPut': {
          const { file, workspaceId, size, refs } = said.value
          const at = checkoutOf(given(file, 'file').runId, workspaceId)
          const whole = (bytes: Buffer) => {
            const bundle = join(at, '.git', 'refs.bundle')
            writeFileSync(bundle, bytes)
            git(at, 'fetch', '--quiet', bundle, ...refs.map(({ name }) => `+${name}:${name}`))
            say({ case: 'refsResult', value: { file } })
          }
          bringing = { size, bytes: [], whole }
          return
        }
        case 'refsChunk':
          bringing = arrived(bringing, said.value.data)
          return
        case 'foldersKeep': {
          const { keepId, projectIds, folders } = said.value
          const gone = readdirSync(root).filter((name) => name.startsWith('ws_') && !folders.some((one) => one.workspaceId === name))
          const free = gone.filter((name) => ![...runs.values()].some((run) => run.folder === join(root, name)))
          for (const name of free) rmSync(join(root, name), { recursive: true, force: true })
          const dropped = free.map((workspaceId) => ({ projectId: projectIds[0] ?? '', workspaceId }))
          return say({ case: 'foldersKept', value: { keepId, dropped } })
        }
        default:
          return
      }
    }
  }

  /** The checkout of the one task folder open there. */
  const oneCheckout = () => {
    const run = given(runs.size === 1 ? [...runs.values()][0] : undefined, 'one task folder open')
    return join(run.folder, [...run.repositories.values()][0] ?? '')
  }

  return {
    serves,
    /** The runs it kept going, for its next hello to name. */
    detached: () => [...runs.keys()],
    /** Its connection is cut: what runs there goes on. */
    away: () => {
      for (const run of runs.values()) {
        run.on = undefined
        run.asks = undefined
      }
    },
    /** It starts again: what ran there is gone, and its folders stay. */
    restarts: () => {
      for (const one of [...runs.values()].flatMap((run) => [...run.running.values()])) kills(one.pid)
      for (const run of runs.values()) run.tools.close()
      runs.clear()
    },
    /** What its task folders hold, by their paths there, but for what git keeps of itself. */
    holds: () => {
      const folders = readdirSync(root).filter((name) => name.startsWith('ws_'))
      return folders
        .flatMap((name) => listingOf(undefined, join(root, name)).files ?? [])
        .flatMap(({ path = '' }) => (path.includes('.git/') ? [] : [path]))
    },
    /** Commits files in the one folder open there, of a date of its own, so the same work makes the same commit. */
    commits: (files: Readonly<Record<string, string>>, words: string) => {
      const at = oneCheckout()
      for (const [path, text] of Object.entries(files)) writeFileSync(join(at, path), text)
      git(at, 'add', '-A')
      git(at, 'commit', '--quiet', '-m', words, `--date=${DATED}`)
    },
    /** What git keeps of the one folder open there can't be read, or can again: its work can't be sent meanwhile. */
    reads: (readable: boolean) => {
      const at = oneCheckout()
      const [kept, away] = [join(at, '.git'), join(at, 'git-away')]
      if (readable) renameSync(away, kept)
      else renameSync(kept, away)
    },
    close: () => {
      for (const one of [...runs.values()].flatMap((run) => [...run.running.values()])) kills(one.pid)
      for (const run of runs.values()) run.tools.close()
      rmSync(root, { recursive: true, force: true })
    },
  }
}
