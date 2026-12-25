import { spawn } from 'node:child_process'
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

/*
 * What is on Windows' screen, and what is at work, between one Althar and the next as the first updates into the second: four times
 * a second which of Althar's processes, its installer's and their folders are there and which windows of theirs show, and the
 * whole screen once a second.
 */

export interface Glimpse {
  /** Milliseconds since 1970, by this computer's clock. */
  readonly at: number
  /** The processes there, each `name:pid`, an app under trial as `trial`. */
  readonly running: ReadonlyArray<string>
  /** The titles of their windows on the screen, each with its process, place and size. */
  readonly windows: ReadonlyArray<string>
  /** What of the installer's is on the disk: `trial.7z`, `trial`, `app.7z`, `new`, `old`, `app`. */
  readonly there: ReadonlyArray<string>
  /** The seconds of processor time Windows' scanner has taken. */
  readonly scanner: number
}

const WATCHER = `
param([string]$to, [string]$stop, [string]$place)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -TypeDefinition @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class Shown {
  delegate bool Each(IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr w, int[] r);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint p);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr w, StringBuilder t, int n);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr w, int a, out int v, int n);
  public static List<string> Of(HashSet<uint> of) {
    var found = new List<string>();
    EnumWindows((w, l) => {
      uint p; GetWindowThreadProcessId(w, out p);
      int cloaked = 0; DwmGetWindowAttribute(w, 14, out cloaked, 4);
      if (!of.Contains(p) || !IsWindowVisible(w) || cloaked != 0) return true;
      var r = new int[4]; GetWindowRect(w, r); var t = new StringBuilder(200); GetWindowText(w, t, 200);
      if (r[2] - r[0] > 8 && r[3] - r[1] > 8) found.Add(p + " \\u201c" + t + "\\u201d " + r[0] + "," + r[1] + " " + (r[2] - r[0]) + "x" + (r[3] - r[1]));
      return true;
    }, IntPtr.Zero);
    return found;
  }
}
'@
$lines = [IO.StreamWriter]::new("$to\\glimpses.jsonl"); $pictured = 0; $picture = 0
while (-not (Test-Path $stop)) {
  $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
  $of = [Collections.Generic.HashSet[uint32]]::new(); $running = @(); $scanner = 0
  foreach ($one in [Diagnostics.Process]::GetProcesses()) {
    if ($one.ProcessName -eq 'MsMpEng') { try { $scanner = [Math]::Round($one.TotalProcessorTime.TotalSeconds, 1) } catch {} }
    if ($one.ProcessName -notmatch '^(Althar|electron|althar-native)|-setup$|^old-uninstaller') { continue }
    $name = $one.ProcessName; try { if ($one.Path -match '\\\\trial\\\\|\\.new\\\\') { $name = 'trial' } } catch {}
    [void]$of.Add([uint32]$one.Id); $running += "$($name):$($one.Id)"
  }
  $there = @()
  foreach ($folder in (Get-ChildItem $env:TEMP -Filter 'ns*.tmp' -Directory -ErrorAction SilentlyContinue)) {
    foreach ($name in 'trial.7z', 'trial', 'app.7z') { if (Test-Path "$($folder.FullName)\\$name") { $there += $name } }
  }
  if (Test-Path "$place.new") { $there += 'new' }; if (Test-Path "$place.old") { $there += 'old' }; if (Test-Path "$place\\Althar.exe") { $there += 'app' }
  $lines.WriteLine((@{ at = $now; running = @($running); windows = @([Shown]::Of($of)); there = @($there); scanner = $scanner } | ConvertTo-Json -Compress)); $lines.Flush()
  if ($now - $pictured -ge 1000) {
    $pictured = $now; $all = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $shot = New-Object System.Drawing.Bitmap $all.Width, $all.Height
    $drawn = [System.Drawing.Graphics]::FromImage($shot); $drawn.CopyFromScreen($all.Location, [System.Drawing.Point]::Empty, $all.Size)
    $shot.Save(("$to\\{0:000}-$now.jpg" -f $picture), [System.Drawing.Imaging.ImageFormat]::Jpeg); $drawn.Dispose(); $shot.Dispose(); $picture += 1
  }
  Start-Sleep -Milliseconds 150
}
$lines.Close()
`

/** Watches until it is told to stop, which gives what it saw; the pictures are in `test-results/<name>`. */
export const watchGap = (name: string) => {
  const to = resolve('test-results', name)
  rmSync(to, { recursive: true, force: true })
  mkdirSync(to, { recursive: true })
  const [script, stop] = [join(to, 'watcher.ps1'), join(to, 'stop')]
  // Windows' own PowerShell reads a script as Latin but where it says otherwise.
  writeFileSync(script, `\ufeff${WATCHER}`)
  const place = join(process.env.LOCALAPPDATA ?? '', 'Programs', 'althar')
  const watcher = spawn('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', script, to, stop, place], { stdio: 'inherit' })
  const ended = new Promise<void>((done) => watcher.once('exit', () => done()))
  return {
    saw: async (): Promise<ReadonlyArray<Glimpse>> => {
      writeFileSync(stop, '')
      await ended
      return readFileSync(join(to, 'glimpses.jsonl'), 'utf8')
        .split('\n')
        .filter((line) => line.trim() !== '')
        .map((line) => JSON.parse(line) as Glimpse)
    },
  }
}
