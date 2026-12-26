import { execFileSync, spawn } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { App } from './app'
import { ELECTRON } from './electron'
import { asRoot, powershell } from './thisComputer'

/*
 * What happens to a computer rather than what is set on it, brought about in the system itself, on macOS and Windows: its clock
 * put off, its network gone, asleep, its graphics device lost, its screen at another scale, another one beside it. For a computer
 * that is thrown away after (thisComputer.ts, `mayChange`).
 */

const MAC = process.platform === 'darwin'

/** Windows' own calls, compiled once for each script that asks for them. */
const NATIVE = `
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Althar {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string name, string title);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
  [DllImport("user32.dll")] public static extern bool EnumWindows(Each each, IntPtr with);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr window, System.Text.StringBuilder name, int most);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr w, string l, uint how, uint wait, out IntPtr said);
  public delegate bool Each(IntPtr window, IntPtr with);
  [DllImport("user32.dll")] static extern int GetDisplayConfigBufferSizes(uint which, out uint paths, out uint modes);
  [DllImport("user32.dll")] static extern int QueryDisplayConfig(uint which, ref uint paths, byte[] path, ref uint modes, byte[] mode, IntPtr none);
  [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(byte[] ask);
  [DllImport("user32.dll")] static extern int DisplayConfigSetDeviceInfo(byte[] ask);
  static byte[] Ask(int type, int size) {
    uint paths, modes;
    GetDisplayConfigBufferSizes(2, out paths, out modes);
    var path = new byte[paths * 72]; var mode = new byte[modes * 64];
    var failed = QueryDisplayConfig(2, ref paths, path, ref modes, mode, IntPtr.Zero);
    if (failed != 0) throw new Exception("QueryDisplayConfig " + failed);
    var ask = new byte[size];
    BitConverter.GetBytes(type).CopyTo(ask, 0); BitConverter.GetBytes(size).CopyTo(ask, 4);
    Array.Copy(path, 0, ask, 8, 12);
    return ask;
  }
  // The scale's steps about the one Windows recommends: the least, the one there is, the most.
  public static int[] Steps() {
    var ask = Ask(-3, 32); var failed = DisplayConfigGetDeviceInfo(ask);
    if (failed != 0) throw new Exception("DisplayConfigGetDeviceInfo " + failed);
    return new[] { BitConverter.ToInt32(ask, 20), BitConverter.ToInt32(ask, 24), BitConverter.ToInt32(ask, 28) };
  }
  public static void Step(int step) {
    var ask = Ask(-4, 24); BitConverter.GetBytes(step).CopyTo(ask, 20);
    var failed = DisplayConfigSetDeviceInfo(ask);
    if (failed != 0) throw new Exception("DisplayConfigSetDeviceInfo " + failed);
  }
}
'@
`
const windows = (script: string) => powershell(`${NATIVE}\n${script}`).trim()

/** Puts the clock so many hours on, or back; what the network says of the time is let alone meanwhile. */
export const clockMoves = (hours: number): string => {
  if (process.platform === 'win32') return powershell(`Set-Date -Date (Get-Date).AddHours(${hours})`)
  const at = new Date(Date.now() + hours * 3_600_000)
  if (!MAC) {
    asRoot('timedatectl', 'set-ntp', 'false')
    return asRoot('date', '-s', `@${Math.round(at.getTime() / 1000)}`)
  }
  const said = asRoot('systemsetup', '-setusingnetworktime', 'off')
  const two = (part: number) => String(part).padStart(2, '0')
  return `${said} ${asRoot(
    'date',
    '-u',
    `${two(at.getUTCMonth() + 1)}${two(at.getUTCDate())}${two(at.getUTCHours())}${two(at.getUTCMinutes())}${at.getUTCFullYear()}.${two(at.getUTCSeconds())}`,
  )}`
}

/**
 * Takes a Mac's network away, giving what puts it back. It comes back by itself within a minute, whatever becomes of the test:
 * the runner is heard through it.
 */
export const networkGoes = (): (() => void) => {
  const services = asRoot('networksetup', '-listallnetworkservices')
    .split('\n')
    .slice(1)
    .filter((name) => name !== '' && !name.startsWith('*'))
  const each = (to: 'on' | 'off') => services.map((name) => `networksetup -setnetworkserviceenabled '${name}' ${to}`).join('; ')
  spawn('sudo', ['-n', 'sh', '-c', `sleep 50; ${each('on')}`], { detached: true, stdio: 'ignore' }).unref()
  asRoot('sh', '-c', each('off'))
  return () => void asRoot('sh', '-c', each('on'))
}

/** Tells the app that Windows goes to sleep, or woke, as Windows tells its windows; gives which heard it. */
export const windowsSleeps = (pid: number, sleeps: boolean): string =>
  windows(`
    $family = @(${pid}); do { $before = $family.Count; $family += @(Get-CimInstance Win32_Process | Where-Object { $family -contains $_.ParentProcessId -and $family -notcontains $_.ProcessId } | ForEach-Object ProcessId) } while ($family.Count -ne $before)
    $told = @()
    $tell = { param($window)
      $of = 0; [void][Althar]::GetWindowThreadProcessId($window, [ref]$of)
      $name = New-Object Text.StringBuilder 200; [void][Althar]::GetClassName($window, $name, 200)
      # The windows each app hears it by: the others of Electron's take no such message made by another's hand.
      if ($family -contains $of -and 'Zed::PlatformWindow', 'Base_PowerMessageWindow' -contains "$name") {
        $script:told += "$name"
        [void][Althar]::PostMessage($window, 0x218, [IntPtr]${sleeps ? 4 : 18}, [IntPtr]::Zero)
      }
    }
    [void][Althar]::EnumWindows({ param($window, $with) & $tell $window; $true }, [IntPtr]::Zero)
    $window = [IntPtr]::Zero
    while (($window = [Althar]::FindWindowEx([IntPtr](-3), $window, $null, $null)) -ne [IntPtr]::Zero) { & $tell $window }
    $told -join ' '`)

/** Windows' text size, by Accessibility's settings, as a share of what it is without. */
export const textSize = (percent: number): void =>
  void windows(`
    New-Item 'HKCU:\\Software\\Microsoft\\Accessibility' -Force | Out-Null
    Set-ItemProperty 'HKCU:\\Software\\Microsoft\\Accessibility' TextScaleFactor ${percent} -Type DWord -Force
    $said = [IntPtr]::Zero
    [void][Althar]::SendMessageTimeout([IntPtr]0xffff, 0x1A, [IntPtr]::Zero, 'WindowMetrics', 2, 2000, [ref]$said)`)

/** Puts Windows' own pointer in the screen's far corner, off a window that would answer it. */
export const pointerAway = (): void =>
  void windows(`
    Add-Type -AssemblyName System.Windows.Forms
    $screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    [Windows.Forms.Cursor]::Position = New-Object Drawing.Point ($screen.Right - 1), ($screen.Bottom - 1)`)

/** How far Windows' scale goes on this screen, in steps about the one it recommends: least, now, most. */
export const scaleSteps = (): ReadonlyArray<number> => windows(`[Althar]::Steps() -join ' '`).split(' ').map(Number)

export const setScaleStep = (step: number): void => void windows(`[Althar]::Step(${step})`)

/** A second screen beside a Mac's own, until it is unplugged. */
export const secondScreen = async (): Promise<{ readonly at: string; readonly unplug: () => void }> => {
  const beside = mkdtempSync(join(tmpdir(), 'althar-screen-'))
  const [source, program] = [join(beside, 'screen.m'), join(beside, 'screen')]
  writeFileSync(
    source,
    `#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
@interface CGVirtualDisplayMode : NSObject
- (instancetype)initWithWidth:(unsigned)width height:(unsigned)height refreshRate:(double)rate;
@end
@interface CGVirtualDisplaySettings : NSObject
@property(retain) NSArray *modes;
@property unsigned hiDPI;
@end
@interface CGVirtualDisplayDescriptor : NSObject
@property(retain) dispatch_queue_t queue;
@property(retain) NSString *name;
@property unsigned maxPixelsWide, maxPixelsHigh, productID, vendorID, serialNum;
@property CGSize sizeInMillimeters;
@end
@interface CGVirtualDisplay : NSObject
- (instancetype)initWithDescriptor:(id)descriptor;
- (BOOL)applySettings:(id)settings;
@property(readonly) unsigned displayID;
@end
int main(void) {
  @autoreleasepool {
    CGVirtualDisplayDescriptor *says = [NSClassFromString(@"CGVirtualDisplayDescriptor") new];
    says.queue = dispatch_get_main_queue();
    says.name = @"Kestrel";
    says.maxPixelsWide = 3200; says.maxPixelsHigh = 2000;
    says.sizeInMillimeters = CGSizeMake(340, 212);
    says.productID = 1; says.vendorID = 2; says.serialNum = 3;
    CGVirtualDisplay *display = [[NSClassFromString(@"CGVirtualDisplay") alloc] initWithDescriptor:says];
    CGVirtualDisplaySettings *settings = [NSClassFromString(@"CGVirtualDisplaySettings") new];
    settings.hiDPI = 1;
    settings.modes = @[ [[NSClassFromString(@"CGVirtualDisplayMode") alloc] initWithWidth:1600 height:1000 refreshRate:60] ];
    BOOL done = [display applySettings:settings];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
      CGRect at = CGDisplayBounds(display.displayID);
      printf("%d %u %g %g %g %g\\n", done, display.displayID, at.origin.x, at.origin.y, at.size.width, at.size.height);
      fflush(stdout);
    });
    dispatch_main();
  }
}
`,
  )
  execFileSync('clang', ['-fobjc-arc', '-framework', 'Foundation', '-framework', 'CoreGraphics', source, '-o', program])
  const holds = spawn(program, { stdio: ['ignore', 'pipe', 'inherit'] })
  const at = await new Promise<string>((said, failed) => {
    holds.stdout.once('data', (words: Buffer) => said(words.toString().trim()))
    holds.once('exit', (code) => failed(new Error(`No second screen (${code})`)))
  })
  return { at, unplug: () => void holds.kill() }
}

/** Where a Mac has the app's window, in the screens' own points. */
export const macWindow = (pid: number, to?: readonly [x: number, y: number]): string =>
  execFileSync(
    'osascript',
    [
      '-e',
      `tell application "System Events" to tell (first process whose unix id is ${pid})
        ${to === undefined ? '' : `set position of window 1 to {${to[0]}, ${to[1]}}\ndelay 1`}
        return (position of window 1 as list) & (size of window 1 as list)
      end tell`,
    ],
    { encoding: 'utf8' },
  ).trim()

/** The app's own process, the first of those it runs. */
export const processOf = (app: App): number => {
  const found = ELECTRON.get(app)?.electronApp.process().pid
  if (found !== undefined) return found
  // Each spec has one running at a time.
  return Number(
    process.platform === 'win32'
      ? powershell('(Get-Process althar-native | Sort-Object StartTime | Select-Object -Last 1).Id')
      : execFileSync('pgrep', ['-n', '-x', 'althar-native'], { encoding: 'utf8' }),
  )
}

/** Where Windows has the app's window, in the screen's pixels, and its scale. */
export const windowsWindow = (pid: number): string =>
  windows(`
    Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class Where { [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w, int[] r); [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr w); [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c); }'
    [void][Where]::SetProcessDpiAwarenessContext([IntPtr](-4))
    $script:window = [IntPtr]::Zero; $script:most = 0; $script:found = $null
    [void][Althar]::EnumWindows({ param($one, $with)
      $of = 0; [void][Althar]::GetWindowThreadProcessId($one, [ref]$of); $at = New-Object int[] 4; [void][Where]::GetWindowRect($one, $at)
      $size = ($at[2] - $at[0]) * ($at[3] - $at[1]); if ($of -eq ${pid} -and $size -gt $script:most) { $script:most = $size; $script:window = $one; $script:found = $at }; $true }, [IntPtr]::Zero)
    "$script:found $([Where]::GetDpiForWindow($script:window))"`)

/** Keeps a Mac's clock so many hours on until it is told to stop: a runner's own host puts it right within the minute. */
export const clockHeld = (hours: number): (() => void) => {
  const holds = spawn(
    'sudo',
    [
      '-n',
      'sh',
      '-c',
      `off=$(( ${hours} * 3600 )); began=$(date +%s); up() { sysctl -n kern.monotonicclock_usecs | awk '{ printf "%d", $1 / 1000000 }'; }; from=$(up); for i in $(seq 130); do date -u $(date -u -r $(( began + off + $(up) - from )) +%m%d%H%M%Y.%S) > /dev/null; sleep 1; done`,
    ],
    { detached: true, stdio: 'ignore' },
  )
  return () => {
    asRoot('kill', '--', `-${holds.pid}`)
    clockMoves(-hours)
  }
}

/** Windows' adapters but the one it goes out by, which the runner is heard through: virtual ones, as Docker's. */
export const otherAdapters = (): ReadonlyArray<string> =>
  powershell(`
    $out = (Get-NetRoute -DestinationPrefix 0.0.0.0/0).InterfaceIndex
    Get-NetAdapter -IncludeHidden:$false | Where-Object { $_.Status -eq 'Up' -and $_.Name -like 'vEthernet*' -and $out -notcontains $_.ifIndex } | ForEach-Object Name`)
    .split(/\r?\n/)
    .filter((name) => name !== '')

/** Unplugs one, giving what plugs it in again. */
export const adapterGoes = (name: string): (() => void) => {
  powershell(`Disable-NetAdapter -Name '${name}' -Confirm:$false`)
  return () => void powershell(`Enable-NetAdapter -Name '${name}' -Confirm:$false`)
}

/**
 * Puts a stand-in before Windows' list of networks for what the person opens from here on (apps/native/scripts/standIns/networks.rs),
 * giving what takes it away: a runner keeps its own network, and only what asks the stand-in hears that there is none.
 */
export const standInNetworks = (library: string): (() => void) => {
  const at = 'HKCU:\\Software\\Classes\\CLSID\\{DCB00C01-570F-4A9B-8D69-199FDBA5723B}'
  powershell(`
    New-Item -Force '${at}\\InprocServer32' | Out-Null
    Set-Item '${at}\\InprocServer32' '${library}'
    Set-ItemProperty '${at}\\InprocServer32' ThreadingModel Both`)
  return () => void powershell(`Remove-Item -Recurse -Force '${at}'`)
}
