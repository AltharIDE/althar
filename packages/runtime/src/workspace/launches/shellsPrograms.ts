import { Effect } from 'effect'

import { printed } from '../../kit/machine/ports'

/*
 * What runs in each shell on Windows. A pseudo-terminal there can't say what is in front of its shell, as one can
 * elsewhere (node-pty answers with the terminal's own kind), so it is found among the processes: what the shell started
 * and still runs.
 */

/** Each process as `pid parent started name`: started as file time, 0 where Windows won't say. */
const LISTED =
  'Get-CimInstance Win32_Process | ForEach-Object { "$($_.ProcessId) $($_.ParentProcessId) $(if ($_.CreationDate) { $_.CreationDate.ToFileTimeUtc() } else { 0 }) $($_.Name)" }'

/** What draws a console, which is no program of the person's. */
const CONSOLE = /^(conhost|openconsole)\.exe$/i

/**
 * The program each of `shells` runs, by the shell's PID: the last it started that still runs. One said to have started
 * before its shell is another's, whose PID the shell took (as `parentsOf` has it).
 */
export const programsOf = (listing: string, shells: ReadonlyArray<number>): ReadonlyMap<number, string> => {
  const listed = listing.split('\n').flatMap((line) => {
    const read = /^(\d+) (\d+) (\d+) (.+)$/.exec(line.trim())
    return read === null ? [] : [{ pid: Number(read[1]), parent: Number(read[2]), started: BigInt(read[3]!), name: read[4]! }]
  })
  const programs = new Map<number, string>()
  for (const shell of shells) {
    const born = listed.find((one) => one.pid === shell)?.started ?? 0n
    const last = listed
      .filter((one) => one.parent === shell && one.started >= born && !CONSOLE.test(one.name))
      .reduce<(typeof listed)[number] | undefined>(
        (latest, one) => (latest === undefined || one.started >= latest.started ? one : latest),
        undefined,
      )
    if (last !== undefined) programs.set(shell, last.name)
  }
  return programs
}

/** The program each of `shells` runs now; null where Windows' processes can't be read. */
export const programsIn = (shells: ReadonlyArray<number>): Effect.Effect<ReadonlyMap<number, string> | null> =>
  Effect.map(printed('powershell', ['-NoProfile', '-Command', LISTED]), (listing) =>
    listing === null ? null : programsOf(listing, shells),
  )
