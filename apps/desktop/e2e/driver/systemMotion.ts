import { execFileSync } from 'node:child_process'

/*
 * The system's own word for less motion, on a Mac and on Windows, turned as a person turns it in their settings: a Mac's Reduce
 * motion and Windows' Animation effects. It is the whole computer's, so only a runner's is turned, and it is put back after. What
 * another program then reads of it is waited for first, so a failure says whether the system or the app missed it.
 */

const windows = process.platform === 'win32'

/**
 * What is asked of a Mac's own frameworks, in Python, which a runner has and which needs no build. With nothing, it reads the
 * setting. With `turn` and `0` or `1`, it turns it. With `0` or `1` alone, it is a program already running as another turns it, and
 * says whether it came to know, as the app has to.
 */
const MAC = `
import ctypes, ctypes.util, os, subprocess, sys, time
SOURCE = os.environ['ALTHAR_SOURCE']
objc = ctypes.CDLL(ctypes.util.find_library('objc'))
ctypes.CDLL('/System/Library/Frameworks/AppKit.framework/AppKit')
core = ctypes.CDLL('/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation')
objc.objc_getClass.restype = objc.sel_registerName.restype = ctypes.c_void_p
objc.objc_getClass.argtypes = objc.sel_registerName.argtypes = [ctypes.c_char_p]
def send(to, name, answer=ctypes.c_void_p):
    call = ctypes.CFUNCTYPE(answer, ctypes.c_void_p, ctypes.c_void_p)(('objc_msgSend', objc))
    return call(to, objc.sel_registerName(name))
def asked():
    return bool(send(send(objc.objc_getClass(b'NSWorkspace'), b'sharedWorkspace'), b'accessibilityDisplayShouldReduceMotion', ctypes.c_bool))
def tell(name):
    # To every program, by both of the system's ways: Darwin's, and the distributed one.
    core.CFNotificationCenterPostNotification.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_ubyte]
    for centre in ('CFNotificationCenterGetDarwinNotifyCenter', 'CFNotificationCenterGetDistributedCenter'):
        get = getattr(core, centre)
        get.restype, get.argtypes = ctypes.c_void_p, []
        core.CFNotificationCenterPostNotification(get(), name, None, None, 1)
def turn(less):
    said = subprocess.run(['defaults', 'write', 'com.apple.universalaccess', 'reduceMotion', '-bool', str(less).lower()], capture_output=True, text=True)
    tried = ['defaults: %d %s' % (said.returncode, said.stderr.strip())]
    # The setting's own switch, and its own word that it changed, which tell every program as System Settings does.
    for library in ('/usr/lib/libAccessibility.dylib', '/System/Library/PrivateFrameworks/UniversalAccess.framework/UniversalAccess'):
        try: held = ctypes.CDLL(library)
        except OSError as error:
            tried.append(str(error)); continue
        for name in ('_AXSReduceMotionSetEnabled', '_AXSSetReduceMotionEnabled', 'UAReduceMotionSetEnabled', '_UAReduceMotionSetEnabled'):
            try: switch = getattr(held, name)
            except AttributeError: continue
            switch.argtypes, switch.restype = [ctypes.c_bool], None
            switch(less)
            tried.append(name)
        for name in ('kAXSReduceMotionChangedNotification', 'kAXSReduceMotionPreferenceDidChangeNotification'):
            try: word = ctypes.c_void_p.in_dll(held, name)
            except ValueError: continue
            tell(word)
            tried.append(name)
    print(', '.join(tried), file=sys.stderr)
if len(sys.argv) > 2:
    turn(sys.argv[2] == '1')
elif len(sys.argv) > 1:
    less = sys.argv[1] == '1'
    asked()
    subprocess.run([sys.executable, '-c', SOURCE, 'turn', sys.argv[1]])
    core.CFRunLoopRunInMode.argtypes, core.CFRunLoopRunInMode.restype = [ctypes.c_void_p, ctypes.c_double, ctypes.c_ubyte], ctypes.c_int32
    mode = ctypes.c_void_p.in_dll(core, 'kCFRunLoopDefaultMode')
    until = time.time() + 10
    while asked() != less and time.time() < until:
        core.CFRunLoopRunInMode(mode, 0.1, 0)
        time.sleep(0.05)
    print('heard' if asked() == less else 'unheard')
else:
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
    return execFileSync('python3', ['-c', MAC, ...(less === '' ? [] : [less])], {
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'inherit'],
      env: { ...process.env, ALTHAR_SOURCE: MAC },
    })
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
  const told = run(less).trim()
  // Then read by a program of its own, as one that opens after has it.
  if (asksForLessMotion() === less) {
    if (told !== 'unheard') return
    throw new Error('The system took the setting, and told no program that was running: the app can’t have heard of it either.')
  }
  throw new Error(`The system was asked for ${less ? 'less motion' : 'motion'}, and says it wants ${less ? 'motion' : 'less'}`)
}
