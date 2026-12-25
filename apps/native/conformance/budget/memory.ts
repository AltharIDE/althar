/*
 * What an app's processes hold in memory, as each platform counts it (docs/plans/native.md, "C4. Budgets"): PSS on
 * Linux, `phys_footprint` on macOS, the private working set on Windows. A sample is the app's process tree from its
 * first process down, less the runtime and all it started (the runtime is shared by both apps, so it is left out of
 * both), each process labelled by its role: what the app's driver says it is, or else what its command line says,
 * as Chromium names its processes there.
 *
 * PSS shares each page among every process that maps it, the app's or not, so it isn't fair between the two apps:
 * Electron's runtime is a process of the same executable as its window side, and takes a share of the file pages they
 * both map, which leaving the runtime out then leaves out too; the native app's runtime is a Node of its own that
 * shares nothing with its window. Another program running the same executable (another agent's Electron, from the
 * same build) takes a share too. So on Linux a sample also counts every page the window side's processes map once,
 * however many of them map it, and divides none with any process outside them (`alone`, from each process's pagemap):
 * what the window side holds, whatever runs beside it. The budget holds to that (budget/README.md says why). The same
 * is counted for the window and the runtime together (`whole`), what the person's computer pays for the app. The
 * software graphics driver's files are among those pages, and are left out of what the budget holds to (`held`), with what
 * it holds with nothing asked of it (`idleOf`), for both apps: a computer with a graphics card has none of it. Beside them, each process's PSS and its parts, and what is its alone (USS). A sample still counts the programs outside the
 * app that run its executable (`foreign`), as PSS reads low while they run.
 *
 * Linux reads /proc; macOS asks `ps` and `footprint`, and Windows its own management classes, through PowerShell.
 */

import { execFileSync, spawnSync } from 'node:child_process'
import { closeSync, mkdtempSync, openSync, readdirSync, readFileSync, readlinkSync, readSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'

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
 * `file`, `shmem`), its resident set (`rss`), what of that is its alone (`private`) and what is the software graphics
 * driver's files (`driver`); on macOS, the footprint by the system's own kinds (`footprintParts`).
 */
export interface Held {
  readonly mb: number
  readonly detail: Readonly<Record<string, number>>
}

export interface Counted extends Held {
  readonly pid: number
  readonly role: string
}

/** What some processes hold with each page counted once among them, in MiB: by kind, and in all. */
export interface Once {
  /** Anonymous pages: each process's heaps and stacks, and copies it made of a file's pages. */
  readonly anon: number
  /** Pages of files: executables, libraries, fonts, data. */
  readonly file: number
  /** Shared memory: what processes hand each other, and the display. */
  readonly shmem: number
  readonly total: number
  /** What of `file` is the software graphics driver's. */
  readonly driver: number
  /** The total without the driver's files. */
  readonly filesOut: number
  /** What of `anon` the driver holds of its own with nothing asked of it, measured by itself (`idleOf`). */
  readonly idle: number
  /** The total without either: what the budget holds to. */
  readonly held: number
}

export interface Sample {
  /** Seconds since the phase's first sample. */
  readonly at: number
  /** The window side: every process counted, as the platform counts it (PSS on Linux), in MiB. */
  readonly total: number
  /** The window side, each page counted once among its processes and with none outside them, where the platform says. */
  readonly alone?: Once
  readonly processes: ReadonlyArray<Counted>
  /** The runtime and what it started, held but not counted, as the platform counts it, in MiB. */
  readonly runtime: number
  /** The window and the runtime together: their PSS summed, and each page counted once among all of them. */
  readonly whole: { readonly total: number; readonly alone?: Once }
  /** Processes outside the app running its executable as it was taken, which share its pages. */
  readonly foreign: number
}

/** How this platform counts a process's memory, as the results say it. */
export const MEASURE: string =
  process.platform === 'linux'
    ? 'each page once among the window side’s processes, less the software graphics driver’s files and what it holds alone (/proc/<pid>/pagemap), beside PSS (smaps_rollup)'
    : process.platform === 'darwin'
      ? 'phys_footprint'
      : process.platform === 'win32'
        ? 'private working set'
        : `none on ${process.platform}`

const MIB = 1024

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

/** The software graphics driver's own files, by name: Mesa's Vulkan and OpenGL on the processor, and the compiler they run on. */
const DRIVER = /\/lib(vulkan_lvp|LLVM|gallium|GLX_mesa|EGL_mesa|vk_swiftshader)[^/]*$/

/**
 * How much of what a process holds is the software graphics driver's files, its code and data as mapped, in MiB: a fact
 * said beside the figures, of which only `held` leaves it out (budget/README.md).
 */
const linuxDriver = (pid: number): number => {
  let name = ''
  let sum = 0
  for (const line of readFileSync(`/proc/${pid}/smaps`, 'utf8').split('\n')) {
    const head = /^[0-9a-f]+-[0-9a-f]+ \S{4} \S+ \S+ \d+\s*(.*)$/.exec(line)
    if (head !== null) name = head[1] ?? ''
    else if (line.startsWith('Rss:') && DRIVER.test(name)) sum += Number(/(\d+) kB/.exec(line)?.[1] ?? 0) / MIB
  }
  return sum
}

/** A software driver an app makes its device from: what the driver itself holds then can be measured without the app. */
const VULKAN = /\/lib(vulkan_lvp|vk_swiftshader)[^/]*$/

const idles = new Map<string, number>()

/**
 * What the software graphics driver at `path` holds with nothing asked of it, in MiB: the private memory a process of its own
 * takes to make a device and a queue (idle.c). The second of two runs, whose shaders the first left compiled, as the app
 * measured finds them. Measured once a run of the budget.
 */
const idleOf = (path: string): number => {
  const known = idles.get(path)
  if (known !== undefined) return known
  const folder = mkdtempSync(join(tmpdir(), 'althar-idle-'))
  try {
    const probe = join(folder, 'idle')
    execFileSync('cc', ['-O2', '-o', probe, join(import.meta.dirname, 'idle.c'), '-ldl'], { stdio: 'inherit' })
    const env = { ...process.env, MESA_SHADER_CACHE_DIR: folder }
    const kb = [1, 2].map(() => Number(execFileSync(probe, [path], { encoding: 'utf8', env })))[1] ?? Number.NaN
    if (!(kb >= 0)) throw new Error(`What ${path} holds by itself couldn’t be measured`)
    process.stderr.write(`${path} holds ${(kb / 1024).toFixed(1)} MiB with nothing asked of it.\n`)
    idles.set(path, kb / 1024)
    return kb / 1024
  } finally {
    rmSync(folder, { recursive: true, force: true })
  }
}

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
        driver: linuxDriver(pid),
      },
    }
  } catch {
    // Gone, or a kernel without smaps_rollup (before 4.14).
    return undefined
  }
}

/** The physical pages a process maps, by the frame each is in, sorted by kind; unsorted, and a frame may come twice. */
interface Frames {
  readonly anon: ReadonlyArray<number>
  readonly file: ReadonlyArray<number>
  readonly shmem: ReadonlyArray<number>
  /** Those of `file` that are the software graphics driver's. */
  readonly driver: ReadonlyArray<number>
  /** The software drivers it has loaded that a device is made from, each once. */
  readonly drivers: ReadonlySet<string>
}

const PAGE = 4096
/** How many pages of a mapping's pagemap are read at once. */
const READ_PAGES = 64 * 1024

/** The kernel's own mappings in every process (the vDSO and its data), not counted. */
const KERNELS = ['[vdso]', '[vvar]', '[vvar_vclock]', '[vsyscall]']

/** A shared page's kind by the mapping it is in: a file's, or shared memory (POSIX's and System V's, a memfd, an anonymous shared mapping). */
const sharedKind = (name: string): 'file' | 'shmem' =>
  /^\/(dev\/shm\/|memfd:|SYSV|dev\/zero)/.test(name) || !name.startsWith('/') ? 'shmem' : 'file'

/**
 * The pages a process maps that are in memory, from /proc/<pid>/pagemap, read for each of its mappings that holds any
 * (smaps). A page the kernel says is a file's or shared is of its mapping's kind; any other is anonymous, a private
 * copy of a file's page among them. Needs root for the frames, as the kernel hides them from others (they read 0).
 */
const linuxFrames = (pid: number): Frames | undefined => {
  let fd: number | undefined
  try {
    const mappings: Array<{ start: number; end: number; shared: 'file' | 'shmem'; driver: boolean }> = []
    const drivers = new Set<string>()
    let last: { start: number; end: number; name: string } | undefined
    for (const line of readFileSync(`/proc/${pid}/smaps`, 'utf8').split('\n')) {
      const head = /^([0-9a-f]+)-([0-9a-f]+) \S{4} \S+ \S+ \d+\s*(.*)$/.exec(line)
      if (head !== null) {
        last = { start: Number.parseInt(head[1] ?? '0', 16), end: Number.parseInt(head[2] ?? '0', 16), name: head[3] ?? '' }
        if (VULKAN.test(last.name)) drivers.add(last.name)
      } else if (last !== undefined && line.startsWith('Rss:')) {
        if (!/^Rss:\s+0 kB/.test(line) && !KERNELS.includes(last.name))
          mappings.push({ start: last.start, end: last.end, shared: sharedKind(last.name), driver: DRIVER.test(last.name) })
        last = undefined
      }
    }
    const frames = { anon: [] as number[], file: [] as number[], shmem: [] as number[], driver: [] as number[], drivers }
    fd = openSync(`/proc/${pid}/pagemap`, 'r')
    const buffer = Buffer.alloc(READ_PAGES * 8)
    let seen = 0
    for (const { start, end, shared, driver } of mappings) {
      for (let page = start / PAGE; page < end / PAGE; page += READ_PAGES) {
        const count = Math.min(READ_PAGES, end / PAGE - page)
        const read = readSync(fd, buffer, 0, count * 8, page * 8)
        for (let at = 0; at + 8 <= read; at += 8) {
          const high = buffer.readUInt32LE(at + 4)
          // Bit 63: in memory. Bits 0–54: its frame. Bit 61: a file's page, or shared.
          if ((high & 0x8000_0000) === 0) continue
          const frame = buffer.readUInt32LE(at) + (high & 0x7f_ffff) * 0x1_0000_0000
          if (frame !== 0) seen += 1
          const kind = (high & 0x2000_0000) === 0 ? 'anon' : shared
          frames[kind].push(frame)
          if (driver && kind === 'file') frames.driver.push(frame)
        }
      }
    }
    // Every frame 0: not root, so the frames are hidden, and pages can't be told apart.
    return seen === 0 ? undefined : frames
  } catch {
    // Gone, or its pagemap can't be read here.
    return undefined
  } finally {
    if (fd !== undefined) closeSync(fd)
  }
}

/** How many distinct frames `lists` hold between them, in MiB. */
const distinct = (lists: ReadonlyArray<ReadonlyArray<number>>) => {
  const all = new Float64Array(lists.reduce((sum, one) => sum + one.length, 0))
  let at = 0
  for (const one of lists) for (const frame of one) all[at++] = frame
  all.sort()
  let count = 0
  for (let i = 0; i < all.length; i++) if (i === 0 || all[i] !== all[i - 1]) count += 1
  return (count * PAGE) / 1024 / 1024
}

/** What processes hold with each page counted once among them, from each one's frames; undefined where one's are unknown. */
const once = (each: ReadonlyArray<Frames | undefined>): Once | undefined => {
  if (each.length === 0 || each.some((one) => one === undefined)) return undefined
  const known = each as ReadonlyArray<Frames>
  const anon = distinct(known.map((one) => one.anon))
  const file = distinct(known.map((one) => one.file))
  const shmem = distinct(known.map((one) => one.shmem))
  const driver = distinct(known.map((one) => one.driver))
  const total = anon + file + shmem
  // Each process that loaded one made a device of its own.
  const idle = known.flatMap((one) => [...one.drivers]).reduce((sum, path) => sum + idleOf(path), 0)
  return { anon, file, shmem, total, driver, filesOut: total - driver, idle, held: total - driver - idle }
}

/* macOS */

/** Every process, from `ps`, without its executable. */
const macProcesses = (): ReadonlyArray<Proc> =>
  execFileSync('ps', ['-axo', 'pid=,ppid=,args='], { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 })
    .split('\n')
    .map((line) => /^\s*(\d+)\s+(\d+)\s+(.*)$/.exec(line))
    .filter((found) => found !== null)
    .map((found) => ({ pid: Number(found[1]), ppid: Number(found[2]), command: found[3] ?? '' }))

/** What `footprint` says a process holds, in MiB, out of its words: `Footprint: 123456789 B` in its head. */
export const footprintIn = (said: string): number | undefined => {
  const found = /Footprint:\s+(\d+)\s*B\b/i.exec(said)?.[1]
  return found === undefined ? undefined : Number(found) / (MIB * MIB)
}

/** What macOS' detail says of the pages of code and other files a process has in memory, clean, which its footprint leaves out. */
export const UNCOUNTED = 'clean pages of files, not counted'

/**
 * What a footprint is made of, in MiB, by the kinds `footprint` lists under its head (`MALLOC_SMALL`, `IOSurface`,
 * `__DATA`, …), and beside them the clean pages of files, a program's code among them, which count for nothing in it: a
 * footprint that grew is its heap's, its surfaces' or its written data's, and never its code's. Nothing where no kind can be read.
 */
export const footprintParts = (said: string): Readonly<Record<string, number>> => {
  const parts: Record<string, number> = {}
  for (const line of said.split('\n')) {
    // Dirty, clean and reclaimable bytes, how many regions, and the kind.
    const [, dirty, clean, kind] = /^\s*(\d+) B\s+(\d+) B\s+\d+ B\s+\d+\s+(\S.*?)\s*$/.exec(line) ?? []
    if (kind === undefined || kind === 'TOTAL') continue
    if (Number(dirty) > 0) parts[kind] = (parts[kind] ?? 0) + Number(dirty) / (MIB * MIB)
    if (/^(__|mapped file)/.test(kind)) parts[UNCOUNTED] = (parts[UNCOUNTED] ?? 0) + Number(clean) / (MIB * MIB)
  }
  return parts
}

/** A process's `phys_footprint`, what Activity Monitor's Memory column shows and macOS counts against it. */
const macFootprint = (pid: number): Held | undefined => {
  const asks = ['footprint', '-f', 'bytes', '-p', String(pid)]
  let said = spawnSync(asks[0]!, asks.slice(1), { encoding: 'utf8' })
  // A hardened app's is said to root alone, whom it is asked as where that takes no password (a runner): the app itself never runs so,
  // since one of root's windows isn't brought to the front, and Chromium draws nothing in a window that isn't seen.
  if (footprintIn(said.stdout) === undefined) said = spawnSync('sudo', ['-n', ...asks], { encoding: 'utf8' })
  const mb = footprintIn(said.stdout)
  if (mb !== undefined) {
    const detail = footprintParts(said.stdout)
    // Listed another way by this macOS: shown as it is, so the log still says what the footprint is made of.
    if (Object.keys(detail).length === 0) console.warn(`footprint's kinds can't be read:\n${said.stdout}`)
    return { mb, detail }
  }
  // Gone while it was asked; anything else is a measure not taken, never a zero.
  if (spawnSync('ps', ['-p', String(pid)]).status !== 0) return undefined
  throw new Error(`footprint said nothing of ${pid}: ${said.stdout}${said.stderr}`)
}

/* Windows */

/** What a PowerShell expression gives, as JSON: one thing comes alone, not in a list. */
const powershell = <T>(expression: string): ReadonlyArray<T> => {
  const said = execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', `${expression} | ConvertTo-Json -Compress`], {
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
  }).trim()
  if (said === '') return []
  const parsed = JSON.parse(said) as T | ReadonlyArray<T>
  return Array.isArray(parsed) ? (parsed as ReadonlyArray<T>) : [parsed as T]
}

/** Every process, with its parent, its command line and its executable. */
const windowsProcesses = (): ReadonlyArray<Proc> =>
  powershell<{ ProcessId: number; ParentProcessId: number; CommandLine: string | null; ExecutablePath: string | null; Name: string }>(
    'Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,CommandLine,ExecutablePath,Name',
  ).map((one) => ({
    pid: one.ProcessId,
    ppid: one.ParentProcessId,
    command: (one.CommandLine ?? one.Name).replaceAll('"', ''),
    ...(one.ExecutablePath === null ? {} : { exe: one.ExecutablePath }),
  }))

/** A process's private working set, Task Manager's Memory column; and its whole working set beside it, not counted. */
const windowsPrivateWorkingSet = (pid: number): Held | undefined => {
  const [found] = powershell<{ WorkingSetPrivate: number | string; WorkingSet: number | string }>(
    `Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter 'IDProcess=${pid}' | Select-Object WorkingSetPrivate,WorkingSet`,
  )
  if (found === undefined) return undefined
  const mib = (bytes: number | string) => Number(bytes) / (MIB * MIB)
  return { mb: mib(found.WorkingSetPrivate), detail: { rss: mib(found.WorkingSet) } }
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

/** The pages each process maps, where this platform can tell pages apart (Linux, as root). */
const framesOf = (pid: number): Frames | undefined => (process.platform === 'linux' ? linuxFrames(pid) : undefined)

/**
 * One sample: each process from `root` down, less those `runtime` picks and all under them, held and labelled by
 * `roles` where the app said, else by its command line; the window side's pages counted once among its processes, and
 * all the app's among all of them. `at` is when, in seconds, for the phase it is in.
 */
export const sample = (root: number, runtime: (one: Proc) => boolean, roles: ReadonlyMap<number, string>, at: number): Sample => {
  const everyone = processes()
  const all = tree(root, everyone)
  const left = new Set<number>()
  for (const one of all) if (left.has(one.ppid) || (one.pid !== root && runtime(one))) left.add(one.pid)
  const counted: Counted[] = []
  const windowFrames: Array<Frames | undefined> = []
  const runtimeFrames: Array<Frames | undefined> = []
  let runtimeMb = 0
  for (const one of all) {
    const holding = held(one.pid)
    if (holding === undefined) continue
    const frames = framesOf(one.pid)
    if (left.has(one.pid)) {
      runtimeMb += holding.mb
      runtimeFrames.push(frames)
    } else {
      counted.push({ pid: one.pid, role: roles.get(one.pid) ?? roleFromCommand(one, root), ...holding })
      windowFrames.push(frames)
    }
  }
  const total = counted.reduce((sum, one) => sum + one.mb, 0)
  const alone = once(windowFrames)
  const together = once([...windowFrames, ...runtimeFrames])
  return {
    at,
    total,
    ...(alone === undefined ? {} : { alone }),
    processes: counted,
    runtime: runtimeMb,
    whole: { total: total + runtimeMb, ...(together === undefined ? {} : { alone: together }) },
    foreign: foreign(root, everyone),
  }
}
