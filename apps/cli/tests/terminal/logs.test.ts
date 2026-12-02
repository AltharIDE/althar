import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { CALL_FAILED } from '@althar/runtime'
import { removeTreeSync } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Effect, Logger } from 'effect'
import { vi } from 'vitest'

import { logFile, terminalLogger } from '../../src/terminal/logs'

describe('the runtime’s log lines', () => {
  it('leaves the line about a call that failed off the terminal, and writes the rest as before', () => {
    const written: Array<unknown> = []
    const spies = (['log', 'warn', 'error'] as const).map((method) =>
      vi.spyOn(console, method).mockImplementation((...args) => void written.push(args)),
    )
    try {
      const logged = (log: Effect.Effect<void>) => Effect.runSync(log.pipe(Effect.provide(Logger.layer([terminalLogger]))))
      logged(Effect.logWarning(CALL_FAILED, 'its whole cause'))
      assert.lengthOf(written, 0)
      logged(Effect.logWarning('Event loop ran late'))
      assert.lengthOf(written, 1)
    } finally {
      for (const spy of spies) spy.mockRestore()
    }
  })

  it('keeps the line about a call that failed in the CLI’s log, with its cause, stamped', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'althar-cli-logs-'))
    try {
      const log = logFile(join(dir, 'logs'), { atExit: () => () => undefined })
      Effect.runSync(
        Effect.logWarning(CALL_FAILED, Cause.fail(new Error('the store is locked'))).pipe(Effect.provide(Logger.layer([log.logger]))),
      )
      await log.flushed()
      const kept = readFileSync(join(dir, 'logs', 'cli.log'), 'utf8')
      assert.match(kept, /^\d{4}-\d\d-\d\dT[\d:.]+Z level=WARN message="A call from the window did not succeed" cause=/)
      assert.include(kept, 'the store is locked')
    } finally {
      removeTreeSync(dir)
    }
  })

  it('starts the log afresh past its size while the CLI runs, and cuts a runaway line', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'althar-cli-logs-'))
    try {
      const logs = join(dir, 'logs')
      const log = logFile(logs, { maxBytes: 300, atExit: () => () => undefined })
      const logged = (message: string) => Effect.runSync(Effect.logWarning(message).pipe(Effect.provide(Logger.layer([log.logger]))))
      for (let at = 0; at < 6; at++) {
        logged(`line ${at}`)
        await log.flushed()
      }
      assert.isTrue(existsSync(join(logs, 'cli.1.log')))
      logged('x'.repeat(10_000))
      await log.flushed()
      const longest = Math.max(
        ...readFileSync(join(logs, 'cli.log'), 'utf8')
          .split('\n')
          .map((line) => line.length),
      )
      assert.isBelow(longest, 4_100)
    } finally {
      removeTreeSync(dir)
    }
  })

  it('never stops the CLI where its log can’t be opened', () => {
    const dir = mkdtempSync(join(tmpdir(), 'althar-cli-logs-'))
    try {
      // A file where its folder would be.
      writeFileSync(join(dir, 'logs'), '')
      const log = logFile(join(dir, 'logs'))
      Effect.runSync(Effect.logWarning('Event loop ran late').pipe(Effect.provide(Logger.layer([log.logger]))))
    } finally {
      removeTreeSync(dir)
    }
  })
})
