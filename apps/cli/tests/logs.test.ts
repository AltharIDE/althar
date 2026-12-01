import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { CALL_FAILED } from '@althar/runtime'
import { removeTreeSync } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Effect, Logger } from 'effect'
import { vi } from 'vitest'

import { logFile, terminalLogger } from '../src/logs'
import { exitWhenWritten } from '../src/terminalWrite'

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

  it('keeps the line about a call that failed in the CLI’s log, with its cause, and starts it afresh once it is full', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'althar-cli-logs-'))
    try {
      const logs = join(dir, 'logs')
      const first = logFile(logs, 100)
      Effect.runSync(
        Effect.logWarning(CALL_FAILED, Cause.fail(new Error('the store is locked'))).pipe(Effect.provide(Logger.layer([first.logger]))),
      )
      await exitWhenWritten(0, [first.output], () => undefined)
      const kept = readFileSync(join(logs, 'cli.log'), 'utf8')
      assert.include(kept, 'level=WARN')
      assert.include(kept, `message="${CALL_FAILED}"`)
      assert.include(kept, 'the store is locked')
      // Past its size as it opens, it starts afresh, the one before kept beside it.
      writeFileSync(join(logs, 'cli.log'), 'x'.repeat(101))
      const second = logFile(logs, 100)
      await exitWhenWritten(0, [second.output], () => undefined)
      assert.strictEqual(readFileSync(join(logs, 'cli.1.log'), 'utf8'), 'x'.repeat(101))
      assert.strictEqual(readFileSync(join(logs, 'cli.log'), 'utf8'), '')
    } finally {
      removeTreeSync(dir)
    }
  })
})
