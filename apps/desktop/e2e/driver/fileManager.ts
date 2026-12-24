import { execFileSync } from 'node:child_process'

import type { App } from './app'
import { PROCESS } from './native'

/*
 * The system's own file manager beside the app's window, Finder or Explorer, and the pointer of the screen itself, which both
 * hear as a person's: what is dragged from one to the other goes through the system alone. Only where no one is at the screen
 * (`ALTHAR_E2E_FOREGROUND`, a runner's): it takes the pointer.
 */

type Point = readonly [x: number, y: number]

const windows = process.platform === 'win32'

/** A Mac's, by its own frameworks from Python and Finder's own scripting: where windows are, and the pointer. */
const MAC = `
import ctypes, json, subprocess, sys, time
ask = json.loads(sys.argv[1])
cg = ctypes.CDLL('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics')
class Point(ctypes.Structure): _fields_ = [('x', ctypes.c_double), ('y', ctypes.c_double)]
cg.CGEventCreateMouseEvent.restype = ctypes.c_void_p
cg.CGEventCreateMouseEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint32, Point, ctypes.c_uint32]
cg.CGEventPost.argtypes = [ctypes.c_uint32, ctypes.c_void_p]
cg.CGPreflightPostEventAccess.restype = ctypes.c_bool
def script(kind, words, *given):
    done = subprocess.run(['osascript', '-l', kind, '-', *given], input=words, capture_output=True, text=True)
    if done.returncode: raise SystemExit(done.stderr)
    return done.stdout.strip()
def post(kind, x, y):
    cg.CGEventPost(0, cg.CGEventCreateMouseEvent(None, kind, Point(x, y), 0))
if ask['does'] == 'window':
    # The largest of the app's own, on the screen: in points, from its top left.
    print(script('JavaScript', '''
      ObjC.import('CoreGraphics')
      function run([pid]) {
        const all = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, $.kCGNullWindowID)))
        const own = all.filter((one) => one.kCGWindowOwnerPID === Number(pid)).map((one) => one.kCGWindowBounds)
        const [at] = own.sort((a, b) => b.Width * b.Height - a.Width * a.Height)
        return JSON.stringify([at.X, at.Y, at.Width, at.Height])
      }''', str(ask['pid'])))
elif ask['does'] == 'open':
    # Its files as icons, large and where they are put, with nothing else in the window.
    x, y, width, height = ask['at']
    script('AppleScript', '''
      on run {itsPath, itsLeft, itsTop, itsWidth, itsHeight, itsFile}
        tell application "Finder"
          activate
          set itsWindow to make new Finder window to (POSIX file itsPath as alias)
          set toolbar visible of itsWindow to false
          set statusbar visible of itsWindow to false
          set current view of itsWindow to icon view
          set bounds of itsWindow to {itsLeft as integer, itsTop as integer, (itsLeft as integer) + (itsWidth as integer), (itsTop as integer) + (itsHeight as integer)}
          set arrangement of icon view options of itsWindow to not arranged
          set icon size of icon view options of itsWindow to 96
          delay 1
          set position of item itsFile of itsWindow to {100, 80}
          delay 1
        end tell
      end run''', ask['folder'], *(str(round(one)) for one in (x, y, width, height)), ask['item'])
    print(json.dumps({'item': [x + 100, y + 80], 'empty': [x + width / 2, y + height - 60]}))
elif ask['does'] == 'drag':
    print(json.dumps(cg.CGPreflightPostEventAccess()))
    points = ask['points']
    x, y = points[0]
    post(5, x, y); time.sleep(0.2)
    post(1, x, y); time.sleep(0.3)
    for to_x, to_y in points[1:]:
        for step in range(1, 21):
            post(6, x + (to_x - x) * step / 20, y + (to_y - y) * step / 20)
            time.sleep(0.03)
        x, y = to_x, to_y
        time.sleep(0.3)
    time.sleep(0.5)
    post(2, x, y)
elif ask['does'] == 'picture':
    subprocess.run(['screencapture', '-x', ask['to']], check=True)
    print('null')
`

/** Windows', by its shell's own list of Explorer's windows, what it says of itself to a screen reader, and the pointer. */
const WINDOWS = `
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$ask = $env:ALTHAR_ASKED | ConvertFrom-Json
$user = Add-Type -PassThru -Name Screen -Namespace Althar -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct Point { public int X; public int Y; }
[StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left; public int Top; public int Right; public int Bottom; }
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref Point at);
[DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr window, out Rect size);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int w, int h, uint how);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint what, int x, int y, uint data, UIntPtr more);
'@ | Where-Object Name -eq Screen
[void]$user::SetProcessDPIAware()
switch ($ask.does) {
  'window' {
    $window = (Get-Process -Id $ask.pid).MainWindowHandle
    $at = New-Object Althar.Screen+Point
    $size = New-Object Althar.Screen+Rect
    [void]$user::ClientToScreen($window, [ref]$at)
    [void]$user::GetClientRect($window, [ref]$size)
    ConvertTo-Json -Compress @($at.X, $at.Y, $size.Right, $size.Bottom)
  }
  'open' {
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
    $folder = (Get-Item $ask.folder).FullName
    Start-Process explorer.exe ('"' + $folder + '"')
    $shell = New-Object -ComObject Shell.Application
    $until = (Get-Date).AddSeconds(30)
    do {
      Start-Sleep -Milliseconds 300
      $shown = $shell.Windows() | Where-Object { $_.Document -and $_.Document.Folder.Self.Path -eq $folder } | Select-Object -First 1
    } until ($shown -or (Get-Date) -gt $until)
    if (-not $shown) { throw 'Explorer opened no window on the folder' }
    $window = [IntPtr]$shown.HWND
    $x, $y, $w, $h = $ask.at | ForEach-Object { [int]$_ }
    # Over every other window: beside the app's, and never behind it.
    [void]$user::SetWindowPos($window, [IntPtr]-1, $x, $y, $w, $h, 0x40)
    [void]$user::SetForegroundWindow($window)
    Start-Sleep -Seconds 2
    $all = [System.Windows.Automation.TreeScope]::Descendants
    $is = { param($what, $value) New-Object System.Windows.Automation.PropertyCondition($what, $value) }
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($window)
    $kind = [System.Windows.Automation.AutomationElement]::ControlTypeProperty
    $item = $null
    foreach ($one in $root.FindAll($all, (& $is $kind ([System.Windows.Automation.ControlType]::ListItem)))) {
      if ($one.Current.Name -eq $ask.item -or $one.Current.Name -eq [IO.Path]::GetFileNameWithoutExtension($ask.item)) { $item = $one }
    }
    if (-not $item) { throw "Explorer shows no $($ask.item)" }
    $list = [System.Windows.Automation.TreeWalker]::ControlViewWalker.GetParent($item).Current.BoundingRectangle
    $its = $item.Current.BoundingRectangle
    ConvertTo-Json -Compress @{
      item = @(($its.X + [Math]::Min($its.Width / 2, 60)), ($its.Y + $its.Height / 2))
      empty = @(($list.X + $list.Width / 2), ($list.Y + $list.Height - 40))
    }
  }
  'drag' {
    $points = $ask.points
    $x, $y = $points[0]
    [void]$user::SetCursorPos($x, $y); $user::mouse_event(1, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 200
    $user::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 300
    foreach ($to in ($points | Select-Object -Skip 1)) {
      for ($step = 1; $step -le 20; $step++) {
        [void]$user::SetCursorPos($x + ($to[0] - $x) * $step / 20, $y + ($to[1] - $y) * $step / 20)
        # A move of the hardware's too: an app that drags hears no pointer only put elsewhere.
        $user::mouse_event(1, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 30
      }
      $x, $y = $to
      Start-Sleep -Milliseconds 300
    }
    Start-Sleep -Milliseconds 500
    $user::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    'true'
  }
  'picture' {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $all = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $picture = New-Object System.Drawing.Bitmap $all.Width, $all.Height
    [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen($all.Location, [System.Drawing.Point]::Empty, $all.Size)
    $picture.Save((Join-Path (Get-Location) $ask.to))
    'null'
  }
}
`

const ask = <T>(asked: { readonly does: string } & Record<string, unknown>): T => {
  const said = windows
    ? execFileSync(
        'powershell',
        ['-NoProfile', '-NonInteractive', '-STA', '-EncodedCommand', Buffer.from(WINDOWS, 'utf16le').toString('base64')],
        { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'], env: { ...process.env, ALTHAR_ASKED: JSON.stringify(asked) } },
      )
    : execFileSync('python3', ['-', JSON.stringify(asked)], { encoding: 'utf8', input: MAC, stdio: ['pipe', 'pipe', 'inherit'] })
  return JSON.parse(said.trim()) as T
}

export interface FileManager {
  /** The middle of the file it was opened for, on the screen. */
  readonly item: Point
  /** A place in the folder with no file on it. */
  readonly empty: Point
}

/** Opens the file manager on `folder`, which holds `item`, beside the app's window. */
export const openFolder = (app: App, folder: string, item: string): FileManager => {
  const [x, y, width] = ask<[number, number, number, number]>({ does: 'window', pid: pidOf(app) })
  return ask<FileManager>({ does: 'open', folder, item, at: [x + width + 12, y + 40, 420, 420] })
}

/** A place in the app's window, on the screen. */
export const onScreen = (app: App, [x, y]: Point): Point => {
  const [left, top] = ask<[number, number, number, number]>({ does: 'window', pid: pidOf(app) })
  return [left + x, top + y]
}

/** Drags by the screen's own pointer through `points`, at a hand's pace, and lets go at the last. */
export const dragOnScreen = (points: ReadonlyArray<Point>): void => {
  const may = ask<boolean>({ does: 'drag', points })
  if (!may) throw new Error('The system lets no program here move the pointer')
}

/** A picture of the whole screen: what a failure here is read by. */
export const pictureScreen = (to: string): void => {
  ask({ does: 'picture', to })
}

const pidOf = (app: App) => {
  const pid = PROCESS.get(app)
  if (pid === undefined) throw new Error('Not a native app of the driver')
  return pid()
}
