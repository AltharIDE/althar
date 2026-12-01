import { createWriteStream, mkdirSync, renameSync, statSync } from 'node:fs'
import { join } from 'node:path'

import { CALL_FAILED } from '@althar/runtime'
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

/** How large the CLI's log grows before it starts afresh, as it opens. */
export const LOG_BYTES = 2_000_000

/**
 * The CLI's log, cli.log in `dir`: each line the runtime logs, with its time and its whole cause, as logfmt, the line of a
 * call that failed among them, where "Its log has the details" points. Past `most` as it opens, it starts afresh, the one
 * before kept as cli.1.log. Written as it comes, off the thread; `output` is what to wait for before leaving.
 */
export const logFile = (dir: string, most = LOG_BYTES) => {
  mkdirSync(dir, { recursive: true })
  const path = join(dir, 'cli.log')
  const size = (() => {
    try {
      return statSync(path).size
    } catch {
      return 0
    }
  })()
  if (size > most) renameSync(path, join(dir, 'cli.1.log'))
  const output = createWriteStream(path, { flags: 'a' })
  // A log that can't be written says nothing of it on the terminal.
  output.on('error', () => undefined)
  return { path, output, logger: Logger.make((options) => void output.write(`${Logger.formatLogFmt.log(options)}\n`)) }
}
