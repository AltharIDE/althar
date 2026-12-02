import { CALL_FAILED } from '@althar/runtime'
import { type LogFileOptions, logLine, openLogFile } from '@althar/runtime/logFile'
import { Logger } from 'effect'

/*
 * Where the runtime's log lines go from the command line: the terminal, and
 * the CLI's own log in the profile, beside the app's.
 */

/**
 * The runtime's lines on the terminal, as Effect's own logger writes them, but for its line about a call of the CLI's that
 * failed: the CLI says that failure itself, as the call's answer (`! reason: words`), and the line would only say it again
 * with its whole cause. The CLI's log keeps it (`logFile`).
 */
export const terminalLogger = Logger.make((options) => {
  if (!(Array.isArray(options.message) && options.message[0] === CALL_FAILED)) Logger.defaultLogger.log(options)
})

/**
 * The CLI's log, cli.log in `dir`, kept as the app keeps runtime.log (`@althar/runtime/logFile`): the runtime's lines the
 * CLI is shown, warnings and errors, each stamped, with its whole cause; the line of a call that failed among them, which the
 * terminal leaves out, where "Its log has the details" points. It starts afresh past its size, a few kept before it, for
 * about a week, and cuts a runaway line. Opening it never stops the CLI: where it can't be opened, as where a file is in the
 * way of its folder, the lines go nowhere.
 */
export const logFile = (dir: string, options: Omit<LogFileOptions, 'dir' | 'name'> = {}) => {
  const log = (() => {
    try {
      return openLogFile({ dir, name: 'cli', ...options })
    } catch {
      return undefined
    }
  })()
  return {
    logger: Logger.make((line) => log?.raw(logLine(line))),
    /** Once what was logged so far is on disk; as the process exits, it is written at once. */
    flushed: () => log?.flushed() ?? Promise.resolve(),
  }
}
