import { execFile } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, writeFileSync } from 'node:fs'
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
    tell application "System Events" to tell process "NotificationCenter"
      repeat with aWindow in windows
        repeat with part in (entire contents of aWindow)
          try
            set mayDo to ""
            repeat with anAction in actions of part
              set mayDo to mayDo & (description of anAction) & "|"
              if wanted is not "" and (description of anAction) is wanted then
                perform anAction
                return "done"
              end if
            end repeat
            set {x, y} to position of part
            set {w, h} to size of part
            set end of saying to (role of part as text) & tab & (subrole of part as text) & tab & (name of part as text) & tab & (value of part as text) & tab & (description of part as text) & tab & mayDo & tab & x & tab & y & tab & w & tab & h
          end try
        end repeat
      end repeat
    end tell
    set text item delimiters of AppleScript to linefeed
    return saying as text
  end run'''
if ask['does'] == 'notice':
    seen, until = '', time.time() + ask['seconds']
    while time.time() < until:
        now = script('AppleScript', PARTS, '')
        if now != seen: print(now, file=sys.stderr, flush=True)
        seen = now or seen
        said = [one.split(chr(9)) for one in now.splitlines()]
        found = [one for one in said if len(one) == 10 and ask['title'] in (one[2], one[3])]
        if found:
            subprocess.run(['screencapture', '-x', ask['picture']], check=True)
            x, y, w, h = map(float, found[0][6:])
            press(x + w / 2, y + h / 2)
            print('null')
            break
        # The system asks the person's leave for an app's first.
        if any('Allow' in one[5].split('|') for one in said if len(one) == 10):
            subprocess.run(['screencapture', '-x', ask['picture'].replace('.png', '-leave.png')], check=True)
            print(script('AppleScript', PARTS, 'Allow'), file=sys.stderr, flush=True)
        time.sleep(0.3)
    else:
        subprocess.run(['screencapture', '-x', ask['picture']], check=True)
        raise SystemExit('No notification said it. The last the centre showed: ' + seen)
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
    $until = (Get-Date).AddSeconds($ask.seconds)
    $found = $null
    while (-not $found -and (Get-Date) -lt $until) {
      foreach ($top in Tops) {
        if ($top.Current.ClassName -ne 'Windows.UI.Core.CoreWindow') { continue }
        $found = $top.FindFirst($scope::Descendants, (Is $element::NameProperty $ask.title))
        if ($found) { break }
      }
      Start-Sleep -Milliseconds 100
    }
    if (-not $found) {
      Picture $ask.picture
      # What Windows itself says of the app's: whether it may show any, and those it took.
      $asks = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
      $setting = try { "$($asks::CreateToastNotifier($ask.app).Setting)" } catch { "$_" }
      $kept = try { @($asks::History.GetHistory($ask.app) | ForEach-Object { $_.Content.GetXml() }) -join ' ' } catch { "$_" }
      $quiet = Get-ItemProperty HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\PushNotifications, HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings, HKLM:\\SOFTWARE\\Policies\\Microsoft\\Windows\\Explorer -ErrorAction SilentlyContinue | Out-String
      throw ("No notification said it. May show: $setting. Kept: $kept. Settings: $quiet On the screen: " + ((Tops | ForEach-Object { $_.Current.ClassName + ' ' + $_.Current.Name }) -join '; '))
    }
    # Its banner slides in, and is pressed where it comes to rest.
    Start-Sleep -Milliseconds 1000
    Picture $ask.picture
    Press-Part $found
    'null'
  }
  'mark' {
    # On the taskbar, or among those it hides behind its arrow. The window's own button there is no mark.
    $find = {
      foreach ($top in Tops) {
        if ($top.Current.ClassName -notin 'Shell_TrayWnd', 'TopLevelWindowForOverflowXamlIsland') { continue }
        foreach ($one in $top.FindAll($scope::Descendants, (Is $element::AutomationIdProperty 'NotifyItemIcon'))) {
          if ($one.Current.Name -like 'Althar*') { return $one }
        }
      }
    }
    $mark = & $find
    if (-not $mark) {
      $bar = $element::RootElement.FindFirst($scope::Children, (Is $element::ClassNameProperty 'Shell_TrayWnd'))
      $said = @($bar.FindAll($scope::Descendants, [System.Windows.Automation.Condition]::TrueCondition) |
        ForEach-Object { $_.Current.AutomationId + ' ' + $_.Current.Name })
      $arrow = $bar.FindFirst($scope::Descendants, (Is $element::NameProperty 'Show Hidden Icons'))
      if (-not $arrow) { throw ('No arrow on the taskbar: ' + ($said -join '; ')) }
      Press-Part $arrow
      Start-Sleep -Milliseconds 1500
      $mark = & $find
      if (-not $mark) { Picture $ask.picture; throw ('No mark in the tray: ' + ($said -join '; ')) }
    }
    Picture $ask.picture
    Press-Part $mark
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

/** Presses a place on the screen, in whatever is there. */
export const pressOnScreen = (at: readonly [x: number, y: number]): Promise<void> => ask({ does: 'press', at })

/** Whether the app is what the person is in. */
export const isInFront = async (app: App): Promise<boolean> => (await ask<number>({ does: 'front' })) === pidOf(app)

/** The app a build from source makes, laid out in `folder` as a Mac's: only an app may notify there. Elsewhere, the build itself. */
export const asAnApp = async (folder: string): Promise<string | undefined> => {
  const built = process.env.ALTHAR_NATIVE_APP
  if (process.platform !== 'darwin' || built === undefined) return built
  const app = join(folder, 'Althar.app')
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
