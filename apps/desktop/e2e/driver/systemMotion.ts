import { execFileSync } from 'node:child_process'

/*
 * The system's own word for less motion, on a Mac and on Windows, turned as a person turns it in their settings: a Mac's Reduce
 * motion and Windows' Animation effects. It is the whole computer's, so only a runner's is turned, and it is put back after. What
 * another program then reads of it is waited for first, so a failure says whether the system or the app missed it.
 */

const windows = process.platform === 'win32'

/** What is asked of a Mac's own frameworks, in Python, which a runner has and which needs no build: `0`, `1` or nothing to only read. */
const MAC = `
import ctypes, ctypes.util, subprocess, sys, time
objc = ctypes.CDLL(ctypes.util.find_library('objc'))
ctypes.CDLL('/System/Library/Frameworks/AppKit.framework/AppKit')
objc.objc_getClass.restype = objc.sel_registerName.restype = ctypes.c_void_p
objc.objc_getClass.argtypes = objc.sel_registerName.argtypes = [ctypes.c_char_p]
def send(to, name, answer=ctypes.c_void_p):
    call = ctypes.CFUNCTYPE(answer, ctypes.c_void_p, ctypes.c_void_p)(('objc_msgSend', objc))
    return call(to, objc.sel_registerName(name))
def asked():
    return bool(send(send(objc.objc_getClass(b'NSWorkspace'), b'sharedWorkspace'), b'accessibilityDisplayShouldReduceMotion', ctypes.c_bool))
if len(sys.argv) > 1:
    less = sys.argv[1] == '1'
    # The setting's own switch, which tells every program as System Settings does; its preference alone tells none.
    tried = []
    for library in ('/usr/lib/libAccessibility.dylib', '/System/Library/PrivateFrameworks/UniversalAccess.framework/UniversalAccess'):
        try: held = ctypes.CDLL(library)
        except OSError as error:
            tried.append(str(error)); continue
        for name in ('_AXSReduceMotionSetEnabled', '_AXSSetReduceMotionEnabled', 'UAReduceMotionSetEnabled', '_UAReduceMotionSetEnabled'):
            try: turn = getattr(held, name)
            except AttributeError: continue
            turn.argtypes, turn.restype = [ctypes.c_bool], None
            turn(less)
            tried.append(name)
    if asked() != less:
        said = subprocess.run(['defaults', 'write', 'com.apple.universalaccess', 'reduceMotion', '-bool', str(less).lower()], capture_output=True, text=True)
        tried.append('defaults: %d %s' % (said.returncode, said.stderr.strip()))
        subprocess.run(['notifyutil', '-p', 'com.apple.accessibility.reduce.motion.status'], capture_output=True)
    print(', '.join(tried), file=sys.stderr)
    time.sleep(0.5)
print(int(asked()))
`

/** The same of Windows, by the call its Settings makes: kept in the person's profile, and told to every window. */
const WINDOWS = `
$user = Add-Type -PassThru -Name Motion -Namespace Althar -MemberDefinition @'
[DllImport("user32.dll", SetLastError = true)] public static extern bool SystemParametersInfo(uint action, uint of, IntPtr value, uint tell);
[DllImport("user32.dll", EntryPoint = "SystemParametersInfo", SetLastError = true)] public static extern bool Read(uint action, uint of, out int value, uint tell);
'@
if ($env:ALTHAR_LESS_MOTION) {
  # SPI_SETCLIENTAREAANIMATION, with SPIF_UPDATEINIFILE and SPIF_SENDCHANGE
  $animates = [IntPtr]([int]($env:ALTHAR_LESS_MOTION -eq '0'))
  if (-not $user::SystemParametersInfo(0x1043, 0, $animates, 3)) { throw "Windows took no setting: $([Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
}
$animates = 1
# SPI_GETCLIENTAREAANIMATION
[void]$user::Read(0x1042, 0, [ref]$animates, 0)
[int](-not $animates)
`

const run = (turned?: boolean): string => {
  const less = turned === undefined ? '' : turned ? '1' : '0'
  if (!windows)
    return execFileSync('python3', ['-c', MAC, ...(less === '' ? [] : [less])], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] })
  const script = Buffer.from(WINDOWS, 'utf16le').toString('base64')
  return execFileSync('powershell', ['-NoProfile', '-NonInteractive', '-EncodedCommand', script], {
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'inherit'],
    env: { ...process.env, ALTHAR_LESS_MOTION: less },
  })
}

/** Whether the system asks for less motion, as any program reads it. */
export const asksForLessMotion = () => run().trim() === '1'

/** Asks the system for less motion, or for motion again; fails where another program reads otherwise after. */
export const askForLessMotion = (less: boolean) => {
  if (process.env.CI !== 'true') throw new Error("This turns the whole computer's own setting: only a runner's.")
  run(less)
  // Read by a program of its own each time: a Mac's gives one that runs no event loop what it was first told.
  for (let tries = 0; tries < 10; tries++) if (asksForLessMotion() === less) return
  throw new Error(`The system was asked for ${less ? 'less motion' : 'motion'}, and says it wants ${less ? 'motion' : 'less'}`)
}
