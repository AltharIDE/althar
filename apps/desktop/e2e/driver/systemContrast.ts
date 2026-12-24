import { execFileSync } from 'node:child_process'

/*
 * Windows' contrast theme, turned on and off as its Settings turn it, by the call they make. It is the whole computer's, so
 * only a runner's is turned, and it is put back after.
 */

const SOURCE = `
$user = Add-Type -PassThru -Name Contrast -Namespace Althar -MemberDefinition @'
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
public struct Asked { public uint Size; public uint Flags; [MarshalAs(UnmanagedType.LPWStr)] public string Scheme; }
[DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true, EntryPoint = "SystemParametersInfoW")]
public static extern bool Ask(uint what, uint size, ref Asked asked, uint tell);
[DllImport("user32.dll")] public static extern uint GetSysColor(int of);
'@ | Where-Object { $_.Name -eq 'Contrast' }
$asked = New-Object Althar.Contrast+Asked
$asked.Size = [Runtime.InteropServices.Marshal]::SizeOf($asked)
if (-not $user::Ask(0x42, $asked.Size, [ref]$asked, 0)) { throw "Windows didn't say: $([Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
if ($args.Count -gt 0) {
  $asked.Flags = if ($args[0] -eq '1') { $asked.Flags -bor 1 } else { $asked.Flags -band 0xfffffffe }
  if ($args[0] -eq '1') { $asked.Scheme = 'High Contrast Black' }
  # Kept in the person's profile, and told to every window.
  if (-not $user::Ask(0x43, $asked.Size, [ref]$asked, 3)) { throw "Windows didn't take it: $([Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
}
$hex = { param($of) $c = $user::GetSysColor($of); '#{0:x2}{1:x2}{2:x2}' -f ($c -band 255), (($c -shr 8) -band 255), (($c -shr 16) -band 255) }
ConvertTo-Json -Compress @{ on = [bool]($asked.Flags -band 1); behind = (& $hex 5); text = (& $hex 8) }
`

interface SystemColours {
  readonly on: boolean
  /** What is behind everything, and the words on it, as the system has them now. */
  readonly behind: string
  readonly text: string
}

const run = (...given: ReadonlyArray<string>): SystemColours => {
  const script = `& { ${SOURCE} } ${given.join(' ')}`
  const encoded = Buffer.from(script, 'utf16le').toString('base64')
  return JSON.parse(
    execFileSync('powershell', ['-NoProfile', '-NonInteractive', '-EncodedCommand', encoded], { encoding: 'utf8' }),
  ) as SystemColours
}

/** Whether a contrast theme is on, and the system's colours. */
export const systemColours = (): SystemColours => run()

/** Turns a contrast theme on, or off. */
export const askForContrast = (on: boolean): SystemColours => {
  if (process.env.CI !== 'true') throw new Error("This turns the whole computer's own setting: only a runner's.")
  return run(on ? '1' : '0')
}
