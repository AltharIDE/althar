import { spawnSync } from 'node:child_process'

/** Asks the window of a process that hears Windows end the session to close, as a program that wants the app gone does. */
const closeSession = (pid: number) => `
$user = Add-Type -PassThru -Name User -Namespace Althar -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string name, IntPtr title);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
'@
$window = [IntPtr]::Zero
while ($true) {
  $window = $user::FindWindowEx([IntPtr]::Zero, $window, 'AltharSession', [IntPtr]::Zero)
  if ($window -eq [IntPtr]::Zero) { Write-Error 'No window of Althar hears the session end'; exit 1 }
  $process = 0
  [void]$user::GetWindowThreadProcessId($window, [ref]$process)
  if ($process -eq ${pid}) { break }
}
# WM_CLOSE
if (-not $user::PostMessage($window, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)) { exit 1 }
exit 0
`

/** Quits Althar on Windows as an installer or a task manager asks it to, by its process; whether it was asked. */
export const endSession = (pid: number): boolean => {
  const script = Buffer.from(closeSession(pid), 'utf16le').toString('base64')
  return spawnSync('powershell', ['-NoProfile', '-EncodedCommand', script], { stdio: 'inherit' }).status === 0
}
