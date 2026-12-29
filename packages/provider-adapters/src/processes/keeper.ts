import { execFile } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, renameSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, toNamespacedPath } from 'node:path'

import { Cause, Deferred, Effect } from 'effect'

import { cleanUp } from './removal'

/*
 * The keeper: how Althar owns the whole tree of a process it starts on
 * Windows (processTrees.ts). Node can't make a Job Object, so a small program
 * does: Althar spawns the keeper with the command, and the keeper starts it
 * suspended, puts it in a job of its own, lets it run, waits for it and exits
 * with its code. Everything the command starts is in that job from its first
 * instruction, however its parents come and go, and the job kills them all
 * once nothing holds it: the keeper alone does, so the tree goes with the
 * keeper, whether it exits or is killed, and with Althar, whose children Node
 * keeps in a job of its own. The command runs in a console of its own whose
 * window is never shown, which the console programs it starts share whether
 * or not they ask to be hidden; with no console, each would open a window of
 * its own. The keeper also says when a process started, and whether an open
 * file is the one beneath a folder, which Node has no way to tell either.
 *
 * It is C# for the .NET Framework 4 that comes with Windows, built at first
 * use by that framework's compiler into Althar's temporary folder, so Althar
 * ships no binary for it, and named by a digest of its source, so a change is
 * built afresh. The command line after `run` is passed on as Node quoted it,
 * so the command gets its arguments as if Node had started it.
 */

export const KEEPER_SOURCE = String.raw`using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;

// Althar's keeper (packages/provider-adapters/src/keeper.ts). "run <command line>" runs a command in a Job Object that kills
// everything in it once the keeper has gone, in a console whose window is hidden; "started <pid>" prints when a process started, in UTC;
// "beneath <folder> <its volume> <its id> <a file's volume> <its id> <name>..." exits with 0 where those names lead from that folder to that file.
static class Keeper
{
    const uint KillOnJobClose = 0x2000;
    const int ExtendedLimitInformation = 9;
    const uint CreateSuspended = 0x4;
    const uint CreateNewConsole = 0x10;
    const int UseShowWindow = 0x1;
    const int UseStdHandles = 0x100;
    const short Hide = 0;
    const uint Infinite = 0xFFFFFFFF;
    const uint BelowNormal = 0x4000;
    const int CpuRateInformation = 15;
    [StructLayout(LayoutKind.Sequential)]
    struct CpuLimits { public uint ControlFlags; public uint Weight; }
    [DllImport("kernel32.dll", EntryPoint = "SetInformationJobObject", SetLastError = true)]
    static extern bool SetCpuLimits(IntPtr job, int infoClass, ref CpuLimits info, int length);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool SetPriorityClass(IntPtr process, uint priority);
    [DllImport("kernel32.dll")]
    static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr OpenJobObject(uint access, bool inherit, string name);
    [DllImport("kernel32.dll", EntryPoint = "QueryInformationJobObject", SetLastError = true)]
    static extern bool QueryCpu(IntPtr job, int infoClass, out CpuLimits info, int length, out uint returned);
    [StructLayout(LayoutKind.Sequential)]
    struct Accounting
    {
        public long User, Kernel, PeriodUser, PeriodKernel;
        public uint PageFaults, Total, Active, Terminated;
    }
    [DllImport("kernel32.dll", EntryPoint = "QueryInformationJobObject", SetLastError = true)]
    static extern bool QueryAccounting(IntPtr job, int infoClass, out Accounting info, int length, out uint returned);

    [StructLayout(LayoutKind.Sequential)]
    struct BasicLimits
    {
        public long PerProcessUserTimeLimit;
        public long PerJobUserTimeLimit;
        public uint LimitFlags;
        public UIntPtr MinimumWorkingSetSize;
        public UIntPtr MaximumWorkingSetSize;
        public uint ActiveProcessLimit;
        public UIntPtr Affinity;
        public uint PriorityClass;
        public uint SchedulingClass;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct IoCounters
    {
        public ulong ReadOperationCount;
        public ulong WriteOperationCount;
        public ulong OtherOperationCount;
        public ulong ReadTransferCount;
        public ulong WriteTransferCount;
        public ulong OtherTransferCount;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct ExtendedLimits
    {
        public BasicLimits BasicLimitInformation;
        public IoCounters IoInfo;
        public UIntPtr ProcessMemoryLimit;
        public UIntPtr JobMemoryLimit;
        public UIntPtr PeakProcessMemoryUsed;
        public UIntPtr PeakJobMemoryUsed;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct StartupInfo
    {
        public int cb;
        public string lpReserved;
        public string lpDesktop;
        public string lpTitle;
        public int dwX;
        public int dwY;
        public int dwXSize;
        public int dwYSize;
        public int dwXCountChars;
        public int dwYCountChars;
        public int dwFillAttribute;
        public int dwFlags;
        public short wShowWindow;
        public short cbReserved2;
        public IntPtr lpReserved2;
        public IntPtr hStdInput;
        public IntPtr hStdOutput;
        public IntPtr hStdError;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct ProcessInformation
    {
        public IntPtr hProcess;
        public IntPtr hThread;
        public int dwProcessId;
        public int dwThreadId;
    }

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr CreateJobObject(IntPtr attributes, string name);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool SetInformationJobObject(IntPtr job, int infoClass, ref ExtendedLimits info, int length);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool CreateProcess(string application, StringBuilder commandLine, IntPtr processAttributes, IntPtr threadAttributes,
        bool inheritHandles, uint flags, IntPtr environment, string directory, ref StartupInfo startup, out ProcessInformation started);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern uint ResumeThread(IntPtr thread);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool TerminateProcess(IntPtr process, uint code);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern uint WaitForSingleObject(IntPtr handle, uint milliseconds);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetExitCodeProcess(IntPtr process, out uint code);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern IntPtr GetStdHandle(int which);

    // BY_HANDLE_FILE_INFORMATION: which file a handle is of, among the rest.
    [StructLayout(LayoutKind.Sequential)]
    struct FileFacts
    {
        public uint Attributes;
        public uint CreatedLow, CreatedHigh, ReadLow, ReadHigh, WrittenLow, WrittenHigh;
        public uint Volume;
        public uint SizeHigh, SizeLow, Links;
        public uint IdHigh, IdLow;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct TagFacts { public uint Attributes; public uint Tag; }

    [StructLayout(LayoutKind.Sequential)]
    struct NativeString { public ushort Length; public ushort MaximumLength; public IntPtr Buffer; }

    [StructLayout(LayoutKind.Sequential)]
    struct ObjectAttributes
    {
        public int Length;
        public IntPtr RootDirectory;
        public IntPtr ObjectName;
        public uint Attributes;
        public IntPtr SecurityDescriptor;
        public IntPtr SecurityQualityOfService;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct IoStatus { public IntPtr Status; public IntPtr Information; }

    const uint Traverse = 0x20;
    const uint ReadAttributes = 0x80;
    const uint Synchronize = 0x100000;
    const uint ShareAll = 0x7;

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr CreateFile(string path, uint access, uint share, IntPtr security, uint disposition, uint flags, IntPtr template);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetFileInformationByHandle(IntPtr file, out FileFacts facts);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetFileInformationByHandleEx(IntPtr file, int infoClass, out TagFacts facts, uint length);

    [DllImport("ntdll.dll")]
    static extern int NtCreateFile(out IntPtr file, uint access, ref ObjectAttributes attributes, out IoStatus status, IntPtr allocation,
        uint fileAttributes, uint share, uint disposition, uint options, IntPtr extended, uint extendedLength);

    static int Main(string[] args)
    {
        try
        {
            if (args.Length == 2 && args[0] == "started") return Started(int.Parse(args[1], CultureInfo.InvariantCulture));
            if (args.Length == 2 && args[0] == "resources") return InspectResources(args[1]);
            if (args.Length >= 7 && args[0] == "beneath") return Beneath(args);
            if (args.Length >= 2 && args[0] == "run") return Run(After(Environment.CommandLine, "run"), null);
            if (args.Length >= 2 && args[0].StartsWith("background-", StringComparison.Ordinal))
                return Run(After(Environment.CommandLine, args[0]), args[0].Substring(11));
            Console.Error.WriteLine("althar-keeper: run <command> [arguments] | started <pid> | beneath <folder> <volume> <id> <volume> <id> <name>...");
            return 2;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine("althar-keeper: " + error.Message);
            return 1;
        }
    }

    // The command line as it was given, after the keeper's own name and the word that says what to do.
    static string After(string line, string word)
    {
        int at = 0;
        if (line.Length > 0 && line[0] == '"')
        {
            int closing = line.IndexOf('"', 1);
            at = closing < 0 ? line.Length : closing + 1;
        }
        else
        {
            while (at < line.Length && line[at] != ' ' && line[at] != '\t') at++;
        }
        while (at < line.Length && (line[at] == ' ' || line[at] == '\t')) at++;
        if (string.CompareOrdinal(line, at, word, 0, word.Length) != 0) throw new ArgumentException("the command line doesn't say " + word);
        at += word.Length;
        while (at < line.Length && (line[at] == ' ' || line[at] == '\t')) at++;
        return line.Substring(at);
    }

    // A shared parent job accounts for all the commands of one worker. CPU weight is work-conserving,
    // and failure to apply it leaves the command's mandatory lifetime job and lower priority intact.
    static IntPtr Resources(string owner)
    {
        if (owner == null) return IntPtr.Zero;
        IntPtr resource = CreateJobObject(IntPtr.Zero, "Local\\Althar.Worker." + owner);
        if (resource == IntPtr.Zero) return IntPtr.Zero;
        CpuLimits cpu = new CpuLimits();
        cpu.ControlFlags = 3; // ENABLE | WEIGHT_BASED, rather than a fixed hard cap.
        cpu.Weight = 1;
        if (SetCpuLimits(resource, CpuRateInformation, ref cpu, Marshal.SizeOf(typeof(CpuLimits)))) return resource;
        CloseHandle(resource);
        return IntPtr.Zero;
    }

    // Diagnostics for native verification and the app's log; absence means the optional controller was unavailable.
    static int InspectResources(string owner)
    {
        IntPtr job = OpenJobObject(4, false, "Local\\Althar.Worker." + owner);
        if (job == IntPtr.Zero) return 3;
        try
        {
            CpuLimits cpu;
            Accounting accounting;
            uint returned;
            if (!QueryCpu(job, CpuRateInformation, out cpu, Marshal.SizeOf(typeof(CpuLimits)), out returned) ||
                !QueryAccounting(job, 1, out accounting, Marshal.SizeOf(typeof(Accounting)), out returned)) return 3;
            Console.Out.Write("{\"weight\":" + cpu.Weight + ",\"processes\":" + accounting.Active + "}");
            return 0;
        }
        finally { CloseHandle(job); }
    }

    static int Run(string commandLine, string owner)
    {
        IntPtr job = CreateJobObject(IntPtr.Zero, null);
        if (job == IntPtr.Zero) throw new Win32Exception();
        ExtendedLimits limits = new ExtendedLimits();
        limits.BasicLimitInformation.LimitFlags = KillOnJobClose;
        if (!SetInformationJobObject(job, ExtendedLimitInformation, ref limits, Marshal.SizeOf(typeof(ExtendedLimits)))) throw new Win32Exception();

        StartupInfo startup = new StartupInfo();
        startup.cb = Marshal.SizeOf(typeof(StartupInfo));
        // A console of its own, created hidden, for everything it starts to share: a process with none, as under CREATE_NO_WINDOW,
        // would have each console program it starts open a window, unless that program asked to be hidden.
        startup.dwFlags = UseStdHandles | UseShowWindow;
        startup.wShowWindow = Hide;
        startup.hStdInput = GetStdHandle(-10);
        startup.hStdOutput = GetStdHandle(-11);
        startup.hStdError = GetStdHandle(-12);
        IntPtr resource = Resources(owner);
        ProcessInformation started;
        if (!CreateProcess(null, new StringBuilder(commandLine), IntPtr.Zero, IntPtr.Zero, true, CreateSuspended | CreateNewConsole,
                IntPtr.Zero, null, ref startup, out started))
            throw new Win32Exception();
        bool grouped = resource != IntPtr.Zero && AssignProcessToJobObject(resource, started.hProcess);
        if (!AssignProcessToJobObject(job, started.hProcess))
        {
            Win32Exception refused = new Win32Exception();
            TerminateProcess(started.hProcess, 1);
            if (!grouped) throw refused;
            // The optional nesting was denied. The first child never ran: retry once with only the lifetime job.
            CloseHandle(started.hThread);
            CloseHandle(started.hProcess);
            if (!CreateProcess(null, new StringBuilder(commandLine), IntPtr.Zero, IntPtr.Zero, true, CreateSuspended | CreateNewConsole,
                    IntPtr.Zero, null, ref startup, out started)) throw new Win32Exception();
            if (!AssignProcessToJobObject(job, started.hProcess))
            {
                refused = new Win32Exception();
                TerminateProcess(started.hProcess, 1);
                throw refused;
            }
        }
        if (owner != null) SetPriorityClass(started.hProcess, BelowNormal);
        if (ResumeThread(started.hThread) == Infinite)
        {
            Win32Exception refused = new Win32Exception();
            TerminateProcess(started.hProcess, 1);
            throw refused;
        }
        WaitForSingleObject(started.hProcess, Infinite);
        uint code;
        if (!GetExitCodeProcess(started.hProcess, out code)) throw new Win32Exception();
        if (resource != IntPtr.Zero) CloseHandle(resource);
        return unchecked((int)code);
    }

    // Walks from a folder held open, each name looked up in the folder before it, itself held, and never by a path again: so what
    // is swapped for another meanwhile leads nowhere else. Nothing is gone through that stands for another place, as a junction or
    // a symbolic link does. Every handle is held until the keeper exits.
    static int Beneath(string[] args)
    {
        // FILE_FLAG_BACKUP_SEMANTICS, which opens a folder, and FILE_FLAG_OPEN_REPARSE_POINT, a link itself.
        IntPtr at = CreateFile(args[1], Traverse | ReadAttributes | Synchronize, ShareAll, IntPtr.Zero, 3, 0x02000000 | 0x00200000, IntPtr.Zero);
        if (at == new IntPtr(-1) || Elsewhere(at) || !Is(at, args[2], args[3])) return 3;
        for (int index = 6; index < args.Length; index++)
        {
            at = Within(at, args[index], index == args.Length - 1);
            if (at == IntPtr.Zero || Elsewhere(at)) return 3;
        }
        return Is(at, args[4], args[5]) ? 0 : 3;
    }

    static IntPtr Within(IntPtr folder, string name, bool file)
    {
        NativeString text = new NativeString();
        text.Length = text.MaximumLength = checked((ushort)(name.Length * 2));
        text.Buffer = Marshal.StringToHGlobalUni(name);
        IntPtr pointer = Marshal.AllocHGlobal(Marshal.SizeOf(typeof(NativeString)));
        try
        {
            Marshal.StructureToPtr(text, pointer, false);
            ObjectAttributes attributes = new ObjectAttributes();
            attributes.Length = Marshal.SizeOf(typeof(ObjectAttributes));
            attributes.RootDirectory = folder;
            attributes.ObjectName = pointer;
            attributes.Attributes = 0x40; // OBJ_CASE_INSENSITIVE
            // FILE_OPEN_REPARSE_POINT | FILE_OPEN_FOR_BACKUP_INTENT | FILE_SYNCHRONOUS_IO_NONALERT, and a file or a folder alone.
            uint options = 0x00200000 | 0x00004000 | 0x00000020 | (file ? 0x00000040u : 0x00000001u);
            IntPtr found;
            IoStatus status;
            int refused = NtCreateFile(out found, (file ? 0u : Traverse) | ReadAttributes | Synchronize, ref attributes, out status, IntPtr.Zero,
                0, ShareAll, 1, options, IntPtr.Zero, 0);
            return refused < 0 ? IntPtr.Zero : found;
        }
        finally
        {
            Marshal.FreeHGlobal(pointer);
            Marshal.FreeHGlobal(text.Buffer);
        }
    }

    // A name surrogate: it stands for another place. Other reparse points, as a deduplicated or a cloud file's, are the file itself.
    static bool Elsewhere(IntPtr file)
    {
        TagFacts facts;
        if (!GetFileInformationByHandleEx(file, 9, out facts, (uint)Marshal.SizeOf(typeof(TagFacts)))) return true;
        return (facts.Attributes & 0x400) != 0 && (facts.Tag & 0x20000000) != 0;
    }

    static bool Is(IntPtr file, string volume, string id)
    {
        FileFacts facts;
        return GetFileInformationByHandle(file, out facts) &&
            facts.Volume == uint.Parse(volume, CultureInfo.InvariantCulture) &&
            (((ulong)facts.IdHigh << 32) | facts.IdLow) == ulong.Parse(id, CultureInfo.InvariantCulture);
    }

    static int Started(int pid)
    {
        Process process;
        try
        {
            process = Process.GetProcessById(pid);
        }
        catch (ArgumentException)
        {
            return 3;
        }
        using (process)
        {
            Console.Out.Write(process.StartTime.ToUniversalTime().ToString("yyyy-MM-dd'T'HH:mm:ss.fff'Z'", CultureInfo.InvariantCulture));
        }
        return 0;
    }
}
`

/** The keeper's file name: its source's digest in it, so a changed keeper is built afresh. */
export const keeperName = `althar-keeper-${createHash('sha256').update(KEEPER_SOURCE).digest('hex').slice(0, 16)}.exe`

/** Where Windows keeps the .NET Framework 4 compiler, 64-bit first; undefined where it has none. */
export const compilerOf = (
  env: Readonly<Record<string, string | undefined>> = process.env,
  exists: (path: string) => boolean = existsSync,
): string | undefined =>
  ['Framework64', 'Framework']
    .map((framework) => `${env.SystemRoot ?? 'C:\\Windows'}\\Microsoft.NET\\${framework}\\v4.0.30319\\csc.exe`)
    .find(exists)

let built: string | undefined

/**
 * The builds under way here, by where each puts its keeper: what asks for it
 * meanwhile, as several agents starting at once on Althar's first launch do,
 * waits for that build rather than run the compiler beside it, each slower
 * for the other.
 */
const building = new Map<string, Deferred.Deferred<string, string>>()

/**
 * The keeper's path, built where it isn't yet; why it can't be, where it
 * can't. Asked for again while it is built here, it is that build's. Two
 * Althars building at once each build their own and the first in place stays.
 */
export const keeper = (folder: string = join(tmpdir(), 'althar')): Effect.Effect<string, string> =>
  Effect.suspend(() => {
    const path = join(folder, keeperName)
    if (built === path || existsSync(path)) {
      built = path
      return Effect.succeed(path)
    }
    const under = building.get(path)
    // That build stopped before it ended, as its asker was, this one builds it.
    if (under !== undefined)
      return Deferred.await(under).pipe(
        Effect.catchCause((cause) => (Cause.hasInterruptsOnly(cause) ? keeper(folder) : Effect.failCause(cause))),
      )
    const done = Deferred.makeUnsafe<string, string>()
    building.set(path, done)
    return build(folder, path).pipe(
      Effect.onExit((exit) =>
        Effect.andThen(
          Effect.sync(() => {
            if (building.get(path) === done) building.delete(path)
          }),
          Deferred.done(done, exit),
        ),
      ),
    )
  })

/** Builds the keeper at `path`, in a folder of its own beside it. */
const build = (folder: string, path: string): Effect.Effect<string, string> =>
  Effect.suspend(() => {
    const compiler = compilerOf()
    if (compiler === undefined)
      return Effect.fail("Windows has no .NET Framework 4 compiler, which Althar builds the keeper of its agents' processes with")
    return Effect.callback<string, string>((resume) => {
      let work: string
      try {
        mkdirSync(folder, { recursive: true })
        work = mkdtempSync(join(folder, 'build-'))
        writeFileSync(join(work, 'keeper.cs'), KEEPER_SOURCE)
      } catch (error) {
        return resume(Effect.fail(`Althar couldn't build the keeper of its agents' processes: ${String(error)}`))
      }
      execFile(
        compiler,
        ['/nologo', '/target:exe', '/optimize+', `/out:${join(work, keeperName)}`, join(work, 'keeper.cs')],
        { cwd: work, timeout: 60_000, windowsHide: true },
        (error, stdout) => {
          try {
            if (error === null) renameSync(join(work, keeperName), path)
          } catch {
            // Another build put its keeper in place first.
          }
          // Where it was built goes, but a folder Windows still holds after the compiler leaves no keeper unbuilt.
          resume(
            Effect.andThen(
              cleanUp(work, "where the keeper of agents' processes was built"),
              Effect.suspend(() => {
                if (!existsSync(path))
                  return Effect.fail(
                    `Althar couldn't build the keeper of its agents' processes: ${(stdout || (error?.message ?? "it couldn't be put in place")).trim().slice(-500)}`,
                  )
                built = path
                return Effect.succeed(path)
              }),
            ),
          )
        },
      )
    })
  })

/** When the keeper says a process started, as ISO 8601, or undefined where it can't say, as for one that has exited. */
export const keeperStartedAt = (path: string, pid: number): Effect.Effect<string | undefined> =>
  Effect.callback((resume) => {
    execFile(path, ['started', String(pid)], { timeout: 5_000, windowsHide: true }, (error, stdout) => {
      const started = error === null ? new Date(stdout.trim()) : undefined
      resume(Effect.succeed(started !== undefined && !Number.isNaN(started.getTime()) ? started.toISOString() : undefined))
    })
  })

/** Which file or folder it is, as Node's `stat` says. */
export interface FileIdentity {
  readonly dev: bigint
  readonly ino: bigint
}

/** An identity as Windows says it, of no sign: a volume's number in 32 bits, and a file's in 64. */
const windowsIdentity = ({ dev, ino }: FileIdentity) => [String(BigInt.asUintN(32, dev)), String(BigInt.asUintN(64, ino))]

/**
 * Whether `names` lead from `folder`, where it is still the folder it was, to `file`, through no link: the keeper walks
 * there from the folder held open. The file is to be held open meanwhile, so no other takes its identity.
 */
export const keeperFinds = (
  path: string,
  folder: FileIdentity & { readonly path: string },
  names: ReadonlyArray<string>,
  file: FileIdentity,
): Effect.Effect<boolean> =>
  Effect.callback((resume) => {
    const args = ['beneath', toNamespacedPath(folder.path), ...windowsIdentity(folder), ...windowsIdentity(file), ...names]
    execFile(path, args, { timeout: 10_000, windowsHide: true }, (error) => resume(Effect.succeed(error === null)))
  })
