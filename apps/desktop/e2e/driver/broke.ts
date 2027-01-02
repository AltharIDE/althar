/*
 * How the native app says it broke, which no locator shows once a test has what it looked for (native.ts): a panic, which Althar may
 * live through (a press or a drawing that fails ends that alone), and an end that was no quit.
 */

/** Each panic in what the app wrote down, with its first line of why. */
export const panicsIn = (written: string): ReadonlyArray<string> => written.match(/^thread .* panicked at .*(\r?\n.*)?/gm) ?? []

/** Who had the app draw frame after frame five times over, which it says once of each. */
export const overdrawnIn = (written: string): ReadonlyArray<string> =>
  written.match(/^a frame drawn five times is asked for again at .*/gm) ?? []

const FAULTS: ReadonlySet<string> = new Set(['SIGSEGV', 'SIGABRT', 'SIGBUS', 'SIGILL', 'SIGFPE', 'SIGTRAP'])
/** The first of the numbers Windows ends a program that faulted with. */
const FAULTED = 0xc0000000
/** What Rust ends a program with whose main thread panicked. */
const PANICKED = 101

/** That the app was ended by a fault of its own; nothing where it quit, was told to end, or runs still. */
export const endedBy = ({
  exitCode,
  signalCode,
}: {
  readonly exitCode: number | null
  readonly signalCode: string | null
}): ReadonlyArray<string> => {
  if (signalCode !== null && FAULTS.has(signalCode)) return [`It ended by ${signalCode}`]
  return exitCode === PANICKED || (exitCode ?? 0) >= FAULTED ? [`It ended with ${exitCode}`] : []
}
