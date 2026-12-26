import { execFile } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { dirname, join } from 'node:path'

import type { App } from './app'
import { PROCESS } from './native'

/*
 * What of Althar a Mac and Windows show outside its windows, found and pressed there as a person does: its notifications and its
 * mark in the menu bar or the tray. Every other spec catches a notification before the system has it, and has no tray. Only where
 * no one is at the screen (`ALTHAR_E2E_FOREGROUND`, a runner's), as with the file manager beside this (fileManager.ts).
 */

const windows = process.platform === 'win32'

/** A Mac's, by what its notification centre says to a screen reader, its own list of windows, and the pointer. */
const MAC = `
import ctypes, json, subprocess, sys, time
ask = json.loads(sys.argv[1])
cg = ctypes.CDLL('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics')
class Point(ctypes.Structure): _fields_ = [('x', ctypes.c_double), ('y', ctypes.c_double)]
cg.CGEventCreateMouseEvent.restype = ctypes.c_void_p
cg.CGEventCreateMouseEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint32, Point, ctypes.c_uint32]
cg.CGEventPost.argtypes = [ctypes.c_uint32, ctypes.c_void_p]
def script(kind, words, *given):
    done = subprocess.run(['osascript', '-l', kind, '-', *given], input=words, capture_output=True, text=True)
    if done.returncode: raise SystemExit(done.stderr)
    return done.stdout.strip()
def press(x, y):
    for kind in (5, 1, 2):
        cg.CGEventPost(0, cg.CGEventCreateMouseEvent(None, kind, Point(x, y), 0))
        time.sleep(0.2)
# Each part the notification centre shows: what it is, what it says, where it is and what may be done with it.
PARTS = '''
  on run {wanted}
    set saying to {}
    -- It is started by the first it shows.
    tell application "System Events" to if not (exists process "NotificationCenter") then return ""
    tell application "System Events" to tell process "NotificationCenter"
      repeat with aNumber from 1 to count of windows
        set allParts to entire contents of window aNumber
        repeat with aPlace from 1 to count of allParts
          try
            set aPart to item aPlace of allParts
            set mayDo to ""
            repeat with anAction in actions of aPart
              -- An action of the notification's own is described over lines, its name first.
              set mayDo to mayDo & (description of anAction) & "|"
              if wanted is not "" and ((description of anAction) is wanted or (description of anAction) starts with ("Name:" & wanted)) then
                perform anAction
                return "done"
              end if
            end repeat
            set {x, y} to position of aPart
            set {w, h} to size of aPart
            tell aPart to set theirs to {role, subrole, name, value, description}
            if wanted is not "" and item 3 of theirs is wanted then
              click aPart
              return "pressed"
            end if
            set told to {}
            repeat with one in theirs
              set end of told to (contents of one) as text
            end repeat
            set text item delimiters of AppleScript to tab
            set end of saying to (told & {mayDo, x, y, w, h}) as text
          on error why
            set end of saying to "unread: " & why
          end try
        end repeat
      end repeat
    end tell
    set text item delimiters of AppleScript to character id 30
    return saying as text
  end run'''
if ask['does'] == 'notice':
    # A runner's Mac is made with its notification centre off, which every person's has on.
    if 'com.apple.notificationcenterui' not in subprocess.run(['launchctl', 'list'], capture_output=True, text=True).stdout:
        subprocess.run(['launchctl', 'load', '-w', '/System/Library/LaunchAgents/com.apple.notificationcenterui.plist'], check=True)
    seen, until = '', time.time() + ask['seconds']
    while time.time() < until:
        now = script('AppleScript', PARTS, '')
        if now != seen: print(now, file=sys.stderr, flush=True)
        seen = now or seen
        said = [one.split(chr(9)) for one in now.split(chr(30))]
        found = [one for one in said if len(one) == 10 and ask['title'] in (one[2], one[3])]
        if found:
            subprocess.run(['screencapture', '-x', ask['picture']], check=True)
            x, y, w, h = map(float, found[0][6:])
            press(x + w / 2, y + h / 2)
            print('null')
            break
        # The system asks the person's leave for an app's first, its answers in a menu that shows with the pointer over it.
        leave = [one for one in said if len(one) == 10 and 'Notifications may include' in one[2] + one[3] + one[4]]
        if leave:
            x, y, w, h = map(float, leave[0][6:])
            cg.CGEventPost(0, cg.CGEventCreateMouseEvent(None, 5, Point(x + w / 2, y + h / 2), 0))
            time.sleep(1)
            for answer in ('Allow', 'Options'):
                subprocess.run(['screencapture', '-x', ask['picture'].replace('.png', '-leave.png')], check=True)
                did = script('AppleScript', PARTS, answer)
                print(answer + ': ' + did, file=sys.stderr, flush=True)
                if did in ('done', 'pressed'): break
        time.sleep(0.3)
    else:
        subprocess.run(['screencapture', '-x', ask['picture']], check=True)
        running = script('AppleScript', 'tell application "System Events" to return name of every process')
        why = subprocess.run(
            ['log', 'show', '--last', '3m', '--style', 'compact', '--predicate', 'process IN {"usernoted", "NotificationCenter", "Althar"} AND eventMessage CONTAINS[c] "althar"'],
            capture_output=True, text=True).stdout
        raise SystemExit(f'No notification said it. The last the centre showed: {seen}. Running: {running}. The system says: {why[-6000:]}')
elif ask['does'] == 'mark':
    # Its own item's window, on the menu bar's layer, once it has gone back there: it steps aside while Althar is in front.
    for _ in range(30):
        at = json.loads(script('JavaScript', '''
          ObjC.import('CoreGraphics')
          function run([pid]) {
            const all = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, $.kCGNullWindowID)))
            const own = all.filter((one) => one.kCGWindowOwnerPID === Number(pid) && one.kCGWindowLayer === 25).map((one) => one.kCGWindowBounds)
            return JSON.stringify(own.map((at) => [at.X, at.Y, at.Width, at.Height]))
          }''', str(ask['pid'])))
        if at: break
        time.sleep(0.5)
    subprocess.run(['screencapture', '-x', ask['picture']], check=True)
    if not at: raise SystemExit('No mark of its own in the menu bar')
    x, y, w, h = at[0]
    press(x + w / 2, y + h / 2)
    print('null')
elif ask['does'] == 'windows':
    # As the window server has them, which is what is on the screen: what an app says of its own windows may differ.
    print(script('JavaScript', '''
      ObjC.import('CoreGraphics')
      function run([pid, layer]) {
        const all = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, $.kCGNullWindowID)))
        const own = all.filter((one) => one.kCGWindowOwnerPID === Number(pid) && one.kCGWindowLayer === Number(layer)).map((one) => one.kCGWindowBounds)
        return JSON.stringify(own.map((at) => [at.X, at.Y, at.Width, at.Height]))
      }''', str(ask['pid']), str(ask['layer'])))
elif ask['does'] == 'film':
    for number in range(ask['pictures']):
        subprocess.run(['screencapture', '-x', f"{ask['to']}-{number:02}.png"], check=True)
        time.sleep(0.05)
    print('null')
elif ask['does'] == 'press':
    press(*ask['at'])
    print('null')
elif ask['does'] == 'front':
    print(script('AppleScript', 'tell application "System Events" to return unix id of first process whose frontmost is true'))
`

/** Windows', by what its shell says of itself to a screen reader, and the pointer. */
const WINDOWS = `
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$ask = $env:ALTHAR_ASKED | ConvertFrom-Json
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
$user = Add-Type -PassThru -Name Beside -Namespace Althar -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint what, int x, int y, uint data, UIntPtr more);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string kind, string title);
[DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint how, UIntPtr more);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
'@
[void]$user::SetProcessDPIAware()
$element = [System.Windows.Automation.AutomationElement]
$scope = [System.Windows.Automation.TreeScope]
function Is($what, $value) { New-Object System.Windows.Automation.PropertyCondition($what, $value) }
function Press($x, $y) {
  [void]$user::SetCursorPos($x, $y); $user::mouse_event(1, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 200
  $user::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 100
  $user::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
}
function Press-Part($part) {
  $at = $part.Current.BoundingRectangle
  Press ($at.X + $at.Width / 2) ($at.Y + $at.Height / 2)
}
function Picture($to) {
  $all = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $picture = New-Object System.Drawing.Bitmap $all.Width, $all.Height
  [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen($all.Location, [System.Drawing.Point]::Empty, $all.Size)
  $picture.Save((Join-Path (Get-Location) $to))
}
function Tops { @($element::RootElement.FindAll($scope::Children, [System.Windows.Automation.Condition]::TrueCondition)) }
switch ($ask.does) {
  'notice' {
    $asks = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
    $until = (Get-Date).AddSeconds($ask.seconds)
    $found = $null
    $taken = $null
    while (-not $found -and (Get-Date) -lt $until) {
      # The shell's own, a banner or the notification centre: left out of the screen's parts, and found by their kind.
      $one = [IntPtr]::Zero
      while (-not $found -and ($one = $user::FindWindowEx([IntPtr]::Zero, $one, 'Windows.UI.Core.CoreWindow', [NullString]::Value)) -ne [IntPtr]::Zero) {
        if (-not $user::IsWindowVisible($one)) { continue }
        $found = try { $element::FromHandle($one).FindFirst($scope::Descendants, (Is $element::NameProperty $ask.title)) } catch { $null }
        if ($found -and $found.Current.IsOffscreen) { $found = $null }
      }
      # Taken with no banner over the screen, as one is not disturbed: it waits in the notification centre, which a person opens.
      if (-not $taken -and @($asks::History.GetHistory($ask.app)).Count) {
        $taken = Get-Date
        Picture $ask.picture
        [Console]::Error.WriteLine('Windows took it, with these on the screen: ' + ((Tops | ForEach-Object { $_.Current.ClassName + ' ' + $_.Current.Name }) -join '; '))
      }
      if ($taken -and -not $found -and ((Get-Date) - $taken).TotalSeconds -gt 8) {
        [Console]::Error.WriteLine('No banner of it: the notification centre is opened')
        foreach ($key in 0x5B, 0x4E) { $user::keybd_event($key, 0, 0, [UIntPtr]::Zero) }
        foreach ($key in 0x4E, 0x5B) { $user::keybd_event($key, 0, 2, [UIntPtr]::Zero) }
        $taken = (Get-Date).AddSeconds(20)
        Start-Sleep -Milliseconds 1500
      }
      Start-Sleep -Milliseconds 100
    }
    if (-not $found) {
      Picture $ask.picture
      # What Windows itself says of the app's: whether it may show any, and how many it took.
      $setting = $asks::CreateToastNotifier($ask.app).Setting
      $kept = @($asks::History.GetHistory($ask.app)).Count
      throw ("No notification said it. May show: $setting. Kept: $kept. On the screen: " + ((Tops | ForEach-Object { $_.Current.ClassName + ' ' + $_.Current.Name }) -join '; '))
    }
    # Its banner slides in, and is pressed where it comes to rest.
    Start-Sleep -Milliseconds 1000
    Picture $ask.picture.Replace('.png', '-pressed.png')
    Press-Part $found
    'null'
  }
  'mark' {
    # Windows puts a new one behind its arrow, whose own press would put the sheet away: shown on the taskbar, as a person keeps
    # one there. The window's own button there is no mark.
    $program = (Get-Process -Id $ask.pid).Path
    $until = (Get-Date).AddSeconds(30)
    $mark = $null
    while (-not $mark -and (Get-Date) -lt $until) {
      Get-ChildItem 'HKCU:\\Control Panel\\NotifyIconSettings' -ErrorAction SilentlyContinue |
        Where-Object { $_.GetValue('ExecutablePath') -like ('*' + (Split-Path $program -Leaf)) -and $_.GetValue('IsPromoted') -ne 1 } |
        ForEach-Object { Set-ItemProperty $_.PSPath IsPromoted 1 -Type DWord }
      $bar = $element::RootElement.FindFirst($scope::Children, (Is $element::ClassNameProperty 'Shell_TrayWnd'))
      foreach ($one in $bar.FindAll($scope::Descendants, (Is $element::AutomationIdProperty 'NotifyItemIcon'))) {
        if ($one.Current.Name -like 'Althar*') { $mark = $one }
      }
      Start-Sleep -Milliseconds 300
    }
    Picture $ask.picture
    if (-not $mark) {
      $said = @($bar.FindAll($scope::Descendants, [System.Windows.Automation.Condition]::TrueCondition) |
        ForEach-Object { $_.Current.AutomationId + ' ' + $_.Current.Name })
      $kept = @(Get-ChildItem 'HKCU:\\Control Panel\\NotifyIconSettings' | ForEach-Object { "$($_.GetValue('ExecutablePath')) $($_.GetValue('IsPromoted'))" })
      throw ('No mark on the taskbar: ' + ($said -join '; ') + '. Kept: ' + ($kept -join '; '))
    }
    Press-Part $mark
    'null'
  }
  'film' {
    for ($number = 0; $number -lt $ask.pictures; $number++) {
      Picture ('{0}-{1:00}.png' -f $ask.to, $number)
      Start-Sleep -Milliseconds 50
    }
    'null'
  }
  'press' { Press $ask.at[0] $ask.at[1]; 'null' }
  'front' {
    $process = [uint32]0
    [void]$user::GetWindowThreadProcessId($user::GetForegroundWindow(), [ref]$process)
    "$process"
  }
}
`

/** Asks the system, while the app and its driver go on: a notification is waited for before it is there. */
const ask = async <T>(asked: { readonly does: string } & Record<string, unknown>): Promise<T> =>
  new Promise((done, fail) => {
    const said = JSON.stringify(asked)
    const child = windows
      ? execFile(
          'powershell',
          ['-NoProfile', '-NonInteractive', '-STA', '-EncodedCommand', Buffer.from(WINDOWS, 'utf16le').toString('base64')],
          { env: { ...process.env, ALTHAR_ASKED: said } },
          heard,
        )
      : execFile('python3', ['-', said], heard)
    if (!windows) child.stdin?.end(MAC)
    function heard(error: Error | null, out: string, why: string) {
      process.stderr.write(why)
      if (error === null) done(JSON.parse(out.trim()) as T)
      else fail(new Error(why === '' ? error.message : why))
    }
  })

const pidOf = (app: App) => {
  const pid = PROCESS.get(app)
  if (pid === undefined) throw new Error('Not a native app of the driver')
  return pid()
}

/** Waits for the notification headed `title`, and presses it: asked for before what it tells of, as it goes by itself. */
export const pressNotice = (title: string, picture: string): Promise<void> =>
  ask({ does: 'notice', title, picture, seconds: 90, app: 'dev.althar.app' })

/** Presses Althar's mark, in the menu bar or the tray. */
export const pressMark = (app: App, picture: string): Promise<void> => ask({ does: 'mark', pid: pidOf(app), picture })

/** A Mac's layer for a pop-up: over the menu bar's. */
const POP_UP = 101

/** Where on the screen the app's pop-ups stand, as a Mac's window server has them: x, y, width and height. */
export const popUps = (app: App): Promise<ReadonlyArray<ReadonlyArray<number>>> => ask({ does: 'windows', pid: pidOf(app), layer: POP_UP })

/** Pictures of the whole screen, one after another, as `to`-00.png and on: what a person sees while something passes. */
export const film = (to: string, pictures: number): Promise<void> => ask({ does: 'film', to, pictures })

/** Presses a place on the screen, in whatever is there. */
export const pressOnScreen = (at: readonly [x: number, y: number]): Promise<void> => ask({ does: 'press', at })

/** Whether the app is what the person is in. */
export const isInFront = async (app: App): Promise<boolean> => (await ask<number>({ does: 'front' })) === pidOf(app)

/** The app a build from source makes, among a Mac's own: only one there may notify. Elsewhere, the build itself. */
export const asAnApp = async (): Promise<string | undefined> => {
  const built = process.env.ALTHAR_NATIVE_APP
  if (process.platform !== 'darwin' || built === undefined) return built
  const app = join(homedir(), 'Applications', 'Althar end to end.app')
  rmSync(app, { recursive: true, force: true })
  const program = join(app, 'Contents', 'MacOS', 'Althar')
  mkdirSync(dirname(program), { recursive: true })
  copyFileSync(built, program)
  const helper = join(dirname(built), 'althar-web-helper')
  if (existsSync(helper)) copyFileSync(helper, join(dirname(program), 'althar-web-helper'))
  const keys = { CFBundleIdentifier: 'dev.althar.e2e', CFBundleExecutable: 'Althar', CFBundleName: 'Althar', CFBundlePackageType: 'APPL' }
  const said = Object.entries(keys).map(([key, value]) => `<key>${key}</key><string>${value}</string>`)
  writeFileSync(
    join(app, 'Contents', 'Info.plist'),
    `<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0"><dict>${said.join('')}</dict></plist>\n`,
  )
  const run = (name: string, given: ReadonlyArray<string>) =>
    new Promise<void>((done, fail) => execFile(name, [...given], (error) => (error === null ? done() : fail(error))))
  await run('codesign', ['--force', '--deep', '--sign', '-', app])
  await run('/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister', ['-f', app])
  return program
}
