/*
 * What an app's processes hold in memory, as each platform counts it (docs/plans/native.md, "C4. Budgets"): PSS on
 * Linux, `phys_footprint` on macOS, the private working set on Windows. A sample is the app's process tree from its
 * first process down, less the runtime and all it started (the runtime is shared by both apps, so it is left out of
 * both), each process labelled by its role: what the app's driver says it is, or else what its command line says,
 * as Chromium names its processes there.
 *
 * PSS shares each page among every process that maps it, the app's or not, so another program running the same
 * executable (another Electron app from the same build, as the end-to-end specs run one) takes a share of its file
 * pages, and the app's PSS reads lower while it runs. A sample counts those programs (`foreign`), and keeps PSS's
 * parts: what is the app's own (anon) moves only with the app.
 *
 * Linux reads /proc. macOS and Windows have their functions named and waiting to be filled in (`macFootprint`,
 * `windowsProcesses`, `windowsPrivateWorkingSet`): nothing else here changes for them.
 */

import { execFileSync } from 'node:child_process'
import { readdirSync, readFileSync, readlinkSync } from 'node:fs'
import { basename } from 'node:path'

/** A process, as the system lists it. */
export interface Proc {
  readonly pid: number
  readonly ppid: number
  /** Its command line, its arguments joined by spaces. */
  readonly command: string
  /** The executable it runs, where the system says. */
  readonly exe?: string
}

/**
 * What one process holds, in MiB, and beside it what the platform says of it, in MiB: on Linux, PSS's parts (`anon`,
 * `file`, `shmem`), its resident set (`rss`) and what of that is its alone (`private`).
 */
export interface Held {
  readonly mb: number
  readonly detail: Readonly<Record<string, number>>
}

export interface Counted extends Held {
  readonly pid: number
  readonly role: string
}

export interface Sample {
  /** Seconds since the phase's first sample. */
  readonly at: number
  /** The window side: every process counted, in MiB. */
  readonly total: number
  readonly processes: ReadonlyArray<Counted>
  /** The runtime and what it started, held but not counted, in MiB. */
  readonly runtime: number
  /** Processes outside the app running its executable as it was taken, which share its pages. */
  readonly foreign: number
}

/** How this platform counts a process's memory, as the results say it. */
export const MEASURE: string =
  process.platform === 'linux'
    ? 'PSS (/proc/<pid>/smaps_rollup)'
    : process.platform === 'darwin'
      ? 'phys_footprint'
      : process.platform === 'win32'
        ? 'private working set'
        : `none on ${process.platform}`

const MIB = 1024

const notYet = (what: string) => new Error(`${what} isn't measured here yet: fill it in, in conformance/budget/memory.ts.`)

/* Linux */

/** Every process, from /proc: its parent from `stat`, after the name in brackets, which may hold spaces of its own. */
const linuxProcesses = (): ReadonlyArray<Proc> =>
  readdirSync('/proc')
    .filter((name) => /^\d+$/.test(name))
    .flatMap((name) => {
      try {
        const stat = readFileSync(`/proc/${name}/stat`, 'utf8')
        const ppid = Number(stat.slice(stat.lastIndexOf(')') + 2).split(' ')[1])
        const command = readFileSync(`/proc/${name}/cmdline`, 'utf8').split('\0').filter(Boolean).join(' ')
        let exe: string | undefined
        try {
          exe = readlinkSync(`/proc/${name}/exe`)
        } catch {
          // Another user's, or a kernel thread.
        }
        return [{ pid: Number(name), ppid, command, ...(exe === undefined ? {} : { exe }) }]
      } catch {
        // Gone while listed.
        return []
      }
    })

/** A process's proportional set size, from /proc/<pid>/smaps_rollup: what it alone holds, and its share of what it shares. */
const linuxPss = (pid: number): Held | undefined => {
  try {
    const fields = new Map(
      readFileSync(`/proc/${pid}/smaps_rollup`, 'utf8')
        .split('\n')
        .map((line) => /^(\w+):\s+(\d+) kB/.exec(line))
        .filter((found) => found !== null)
        .map((found) => [found[1], Number(found[2]) / MIB] as const),
    )
    const mb = fields.get('Pss')
    if (mb === undefined) return undefined
    const field = (name: string) => fields.get(name) ?? 0
    return {
      mb,
      detail: {
        anon: field('Pss_Anon'),
        file: field('Pss_File'),
        shmem: field('Pss_Shmem'),
        rss: field('Rss'),
        private: field('Private_Clean') + field('Private_Dirty'),
      },
    }
  } catch {
    // Gone, or a kernel without smaps_rollup (before 4.14).
    return undefined
  }
}

/* macOS */

/** Every process, from `ps`, without its executable. Not yet run on a Mac. */
const macProcesses = (): ReadonlyArray<Proc> =>
  execFileSync('ps', ['-axo', 'pid=,ppid=,args='], { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 })
    .split('\n')
    .map((line) => /^\s*(\d+)\s+(\d+)\s+(.*)$/.exec(line))
    .filter((found) => found !== null)
    .map((found) => ({ pid: Number(found[1]), ppid: Number(found[2]), command: found[3] ?? '' }))

/**
 * A process's `phys_footprint`, what Activity Monitor's Memory column shows and macOS counts against it: from
 * `footprint --json <file> <pid>` (its `phys_footprint`, in bytes), or `proc_pid_rusage(pid, RUSAGE_INFO_V4)`'s
 * `ri_phys_footprint` through a small helper. Its detail, where `footprint` gives it: its dirty, swapped and
 * compressed memory, by kind (`IOKit`, `MALLOC_*`, `IOSurface`, `__DATA`).
 */
const macFootprint = (_pid: number): Held | undefined => {
  throw notYet('macOS’s phys_footprint')
}

/* Windows */

/**
 * Every process, with its parent, command line and executable: `Get-CimInstance Win32_Process` (`ProcessId`,
 * `ParentProcessId`, `CommandLine`, `ExecutablePath`), through PowerShell once a sample, or `CreateToolhelp32Snapshot`
 * through a small helper.
 */
const windowsProcesses = (): ReadonlyArray<Proc> => {
  throw notYet('Windows’s process tree')
}

/**
 * A process's private working set, Task Manager's Memory column: `PROCESS_MEMORY_COUNTERS_EX2.PrivateWorkingSetSize`
 * from `GetProcessMemoryInfo`, or the `\Process(*)\Working Set - Private` counter (`Win32_PerfFormattedData_PerfProc_Process`'s
 * `WorkingSetPrivate`, matched by `IDProcess`). Its detail: the shared working set beside it, not counted.
 */
const windowsPrivateWorkingSet = (_pid: number): Held | undefined => {
  throw notYet('Windows’s private working set')
}

/* Any platform */

/** Every process on this computer. */
export const processes = (): ReadonlyArray<Proc> =>
  process.platform === 'darwin' ? macProcesses() : process.platform === 'win32' ? windowsProcesses() : linuxProcesses()

/** What a process holds, as this platform counts it; undefined once it has gone. */
export const held = (pid: number): Held | undefined =>
  process.platform === 'darwin' ? macFootprint(pid) : process.platform === 'win32' ? windowsPrivateWorkingSet(pid) : linuxPss(pid)

/** `root` and everything under it, each parent before its children. */
export const tree = (root: number, all: ReadonlyArray<Proc> = processes()): ReadonlyArray<Proc> => {
  const children = new Map<number, Proc[]>()
  for (const one of all) children.set(one.ppid, [...(children.get(one.ppid) ?? []), one])
  const top = all.find((one) => one.pid === root)
  if (top === undefined) return []
  const out: Proc[] = []
  const visit = (one: Proc) => {
    out.push(one)
    for (const child of children.get(one.pid) ?? []) visit(child)
  }
  visit(top)
  return out
}

/** Those of `these` still running: the same id with the same command line, so never another process given a freed id. */
export const running = (these: ReadonlyArray<Proc>): ReadonlyArray<Proc> => {
  const now = new Map(processes().map((one) => [one.pid, one.command]))
  return these.filter((one) => one.command !== '' && now.get(one.pid) === one.command)
}

/** Waits up to `grace` ms for `these` to end, then ends those still running outright. */
export const ended = async (these: ReadonlyArray<Proc>, grace = 10_000) => {
  for (const end = Date.now() + grace; running(these).length > 0 && Date.now() < end;) await Bun.sleep(200)
  for (const one of running(these))
    try {
      process.kill(one.pid, 'SIGKILL')
    } catch {
      // Gone since.
    }
}

/** How many processes outside `root`'s tree run its executable, and so share its pages. */
export const foreign = (root: number, everyone: ReadonlyArray<Proc> = processes()): number => {
  const mine = tree(root, everyone)
  const exe = mine[0]?.exe
  if (exe === undefined) return 0
  const ids = new Set(mine.map((one) => one.pid))
  return everyone.filter((one) => one.exe === exe && !ids.has(one.pid)).length
}

/** A Chromium process's flag, `--name=value`, from its command line. */
const flag = (command: string, name: string) => new RegExp(`--${name}=(\\S+)`).exec(command)?.[1]

/** What a process's command line says it is, as Chromium (and so Electron) names its processes there. */
export const roleFromCommand = (one: Proc, root: number): string => {
  const type = flag(one.command, 'type')
  if (type === undefined) return one.pid === root ? 'main' : basename(one.command.split(' ')[0] ?? '?')
  if (type === 'gpu-process') return 'gpu'
  if (type !== 'utility') return type
  const sub = flag(one.command, 'utility-sub-type') ?? ''
  if (sub === 'network.mojom.NetworkService') return 'network'
  return `utility (${sub.split('.')[0] ?? sub})`
}

/**
 * One sample: each process from `root` down, less those `runtime` picks and all under them, held and labelled by
 * `roles` where the app said, else by its command line. `at` is when, in seconds, for the phase it is in.
 */
export const sample = (root: number, runtime: (one: Proc) => boolean, roles: ReadonlyMap<number, string>, at: number): Sample => {
  const everyone = processes()
  const all = tree(root, everyone)
  const left = new Set<number>()
  for (const one of all) if (left.has(one.ppid) || (one.pid !== root && runtime(one))) left.add(one.pid)
  const counted: Counted[] = []
  let runtimeMb = 0
  for (const one of all) {
    const holding = held(one.pid)
    if (holding === undefined) continue
    if (left.has(one.pid)) runtimeMb += holding.mb
    else counted.push({ pid: one.pid, role: roles.get(one.pid) ?? roleFromCommand(one, root), ...holding })
  }
  return {
    at,
    total: counted.reduce((sum, one) => sum + one.mb, 0),
    processes: counted,
    runtime: runtimeMb,
    foreign: foreign(root, everyone),
  }
}
