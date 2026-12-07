import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect } from 'effect'

import {
  addressOf,
  commandOfCall,
  endingLine,
  exitCodeIn,
  type InHand,
  type LeftRunning,
  printedMore,
  readable,
  servingAt,
  shownOf,
  stillBusy,
  tailOf,
} from '../../../src/workspace/launches/leftRunning'

/*
 * What is read from a command left running: where it answers, as servers
 * print it, and how it ended, as Claude Code writes it.
 */

describe('what a command left running says', () => {
  it('says where it answers as servers print it, as a browser opens it, and nothing for an address elsewhere', () => {
    // Vite, coloured, with its port in bold.
    assert.strictEqual(
      servingAt('  \u001b[32mVITE\u001b[39m ready\n  ➜  Local:   \u001b[36mhttp://localhost:\u001b[1m5173\u001b[22m/\u001b[39m\n'),
      'http://localhost:5173/',
    )
    assert.strictEqual(servingAt('Serving HTTP on :: port 8000 (http://[::]:8000/) ...'), 'http://localhost:8000/')
    assert.strictEqual(servingAt('Serving HTTP on 0.0.0.0 port 8000 (http://0.0.0.0:8000/) ...'), 'http://localhost:8000/')
    assert.strictEqual(servingAt('* Listening on http://127.0.0.1:3000'), 'http://127.0.0.1:3000')
    assert.strictEqual(servingAt('Ready on https://app.localhost:4443/admin.'), 'https://app.localhost:4443/admin')
    assert.isNull(servingAt('  ➜  Network: http://192.168.1.20:5173/\nfetching https://registry.npmjs.org/'))
    assert.isNull(servingAt(''))
  })

  it('reads its exit code where Claude Code wrote it at the end, and nothing where it didn’t', () => {
    assert.strictEqual(exitCodeIn('error: Port 5173 is in use\n[exited with code 1]\n'), 1)
    assert.isNull(exitCodeIn('[exited with code 1]\nand then more'))
    assert.isNull(exitCodeIn('ready'))
  })

  it('names it by its tool call’s command line, else by what the agent calls it', () => {
    assert.strictEqual(
      commandOfCall({ rawInput: { command: 'bun dev', description: 'Start the dev server' } }, 'Start the dev server'),
      'bun dev',
    )
    // Codex's command as words, and its name the command.
    assert.strictEqual(commandOfCall({ rawInput: { command: ['/bin/zsh', '-lc', 'bun dev'] } }, 'bun dev'), 'bun dev')
    assert.strictEqual(commandOfCall(undefined, 'bun dev'), 'bun dev')
    assert.strictEqual(commandOfCall({ rawInput: { command: ['make', 'serve'] }, title: 'Serve' }, ''), 'make serve')
    // With no line and no name, what the call says it does; else nothing.
    assert.strictEqual(commandOfCall({ rawInput: {}, title: 'Serve the docs' }, ''), 'Serve the docs')
    assert.strictEqual(commandOfCall({ rawInput: {} }, ''), '')
  })

  it.effect('reads nothing of a file that isn’t there', () =>
    Effect.gen(function* () {
      assert.strictEqual(yield* tailOf('/nonexistent/althar/output'), '')
    }),
  )
})

describe('what a client is shown of one', () => {
  const left: LeftRunning = {
    id: 'bg1',
    command: 'cd /w/site && node_modules/.bin/vp dev --config ../../a/vite.config.ts 2>&1 | tail -20',
    name: 'Site dev server',
    toolCallId: null,
    outputPath: null,
    printed: '',
    url: null,
    inferred: false,
    startedAt: '2026-10-21T09:00:00.000Z',
    ended: null,
  }

  it('keeps what the agent calls it, and the command at a glance as `vp dev`', () => {
    const shown = shownOf(left)
    assert.strictEqual(shown.name, 'Site dev server')
    assert.strictEqual(shown.label, 'vp dev')
    assert.strictEqual(shown.command, left.command)
  })

  it('has no name where the agent only gave the command', () => {
    assert.notProperty(shownOf({ ...left, name: '' }), 'name')
    assert.notProperty(shownOf({ ...left, name: left.command }), 'name')
  })
})

describe('where one answers, from what it prints and the port found for it', () => {
  const said = 'VITE ready\n  ➜  Local:   http://localhost:5173/\n'

  it('takes a port’s address only where it has none, and marks it as worked out', () => {
    assert.deepStrictEqual(addressOf({ url: null, inferred: false }, '', 3000), { url: 'http://localhost:3000/', inferred: true })
    assert.isNull(addressOf({ url: null, inferred: false }, '', null))
    assert.isNull(addressOf({ url: 'http://localhost:3000/', inferred: true }, '', 4000))
  })

  it('lets what it prints replace the address worked out, even late', () => {
    assert.deepStrictEqual(addressOf({ url: 'http://localhost:3000/', inferred: true }, said, null), {
      url: 'http://localhost:5173/',
      inferred: false,
    })
    assert.deepStrictEqual(addressOf({ url: null, inferred: false }, said, 3000), { url: 'http://localhost:5173/', inferred: false })
  })

  it('has nothing to change once its output has said it', () => {
    assert.isNull(addressOf({ url: 'http://localhost:5173/', inferred: false }, said, 3000))
  })
})

describe('whether an agent that ended its turn is still at work', () => {
  const quiet = Duration.seconds(30)
  const idle: InHand = { turnRunning: false, background: [], callsOpen: 0, workedAt: null }
  const running = { ended: null, url: null }
  const ended = { ended: { at: '2026-10-12T10:00:00.000Z', code: 0 }, url: null }

  it('is done when it has nothing in hand', () => {
    assert.isFalse(stillBusy(idle, 1_000, quiet))
    // What it left running ended by itself, and long enough ago for it to have been woken and be done.
    assert.isFalse(stillBusy({ ...idle, background: [ended], workedAt: 1_000 }, 40_000, quiet))
  })

  it('is at work in a turn, with a command it left running going, or in a call it has not finished', () => {
    assert.isTrue(stillBusy({ ...idle, turnRunning: true }, 1_000, quiet))
    assert.isTrue(stillBusy({ ...idle, background: [ended, running] }, 1_000, quiet))
    assert.isTrue(stillBusy({ ...idle, callsOpen: 1 }, 1_000, quiet))
  })

  it('is not done until it has been quiet for a while since it spoke outside a turn or something it left running ended', () => {
    assert.isTrue(stillBusy({ ...idle, background: [ended], workedAt: 10_000 }, 20_000, quiet))
    assert.isTrue(stillBusy({ ...idle, background: [ended], workedAt: 10_000 }, 39_999, quiet))
    assert.isFalse(stillBusy({ ...idle, background: [ended], workedAt: 10_000 }, 40_000, quiet))
  })

  it('does not wait for a server, which says where it answers and runs on as long as the agent wants it', () => {
    assert.isFalse(stillBusy({ ...idle, background: [{ ended: null, url: 'http://localhost:5173/' }] }, 1_000, quiet))
    assert.isTrue(stillBusy({ ...idle, background: [{ ended: null, url: 'http://localhost:5173/' }, running] }, 1_000, quiet))
  })

  it('waits for a test run or a build that prints an address, which ends by itself, but not a dev server', () => {
    const url = 'http://localhost:4173/'
    assert.isTrue(stillBusy({ ...idle, background: [{ ended: null, url, command: 'bun run test:browser' }] }, 1_000, quiet))
    assert.isFalse(stillBusy({ ...idle, background: [{ ended: null, url, command: 'bun dev' }] }, 1_000, quiet))
  })

  it('waits for an agent to wake once what it left running ended, however slow, up to the wake time, then for it to be quiet', () => {
    const wake = Duration.minutes(5)
    const slow = { ...idle, background: [ended], workedAt: 10_000, wakeAt: 10_000 }
    assert.isTrue(stillBusy(slow, 200_000, quiet, wake))
    assert.isFalse(stillBusy(slow, 311_000, quiet, wake))
    // Once it has spoken, the quiet applies.
    assert.isFalse(stillBusy({ ...slow, wakeAt: null }, 200_000, quiet, wake))
  })
})

describe('the line that says why a run ended', () => {
  const vite = 'dist/assets/shared-BHOM6s1t.js   4,889.30 kB │ gzip: 1,220.43 kB │ map: 20,000 kB'
  it('lets an error line win over the noise printed after it', () => {
    assert.strictEqual(endingLine(`Error: Port 5173 is already in use\n${vite}\n`, 1), 'Error: Port 5173 is already in use')
    assert.strictEqual(endingLine('\u001b[31mError: boom\u001b[39m\nshutting down\n', 1), 'Error: boom')
  })
  it('says nothing where nothing explains it, never a build report', () => {
    assert.strictEqual(endingLine(`building…\n${vite}\n`, 1), null)
    assert.strictEqual(endingLine('', 1), null)
    assert.strictEqual(endingLine('Found 0 errors.\n', 1), null)
  })
  it('falls back to the last stderr line for a failure, and the last line for one that went well', () => {
    assert.strictEqual(endingLine(`${vite}\n`, 1, 'warning: x\nelectron exited\n'), 'electron exited')
    assert.strictEqual(endingLine(`compiling\n✓ built in 2.41s\n${vite}\n`, 0), '✓ built in 2.41s')
    assert.strictEqual(endingLine('compiling\n', null), null)
  })
})

describe('what a run printed, to read', () => {
  it('reads without colours, from its first whole line once only the end was kept', () => {
    assert.strictEqual(readable('\u001b[32mready\u001b[39m in 312 ms\n'), 'ready in 312 ms\n')
    const kept = printedMore('', `${'x'.repeat(20_000)}\nlast line\n`)
    assert.strictEqual(readable(kept), 'last line\n')
  })
})

describe('the ending line, edges', () => {
  it('does not let an earlier warning beat the last line of a run that exited 0', () => {
    assert.strictEqual(endingLine('warning: cannot find cache\nfailed to fetch, retried\n✓ ready in 1.2s\n', 0), '✓ ready in 1.2s')
  })
  it('keeps a long line to 200 characters, ending in an ellipsis', () => {
    const line = endingLine(`Error: ${'x'.repeat(500)}\n`, 1)
    assert.strictEqual(line?.length, 200)
    assert.ok(line?.endsWith('…'))
  })
  it('reads a line with non-ASCII text whole', () => {
    assert.strictEqual(endingLine('Fehler: Datei nicht gefunden – 日本語 ✗ failed\n', 1), 'Fehler: Datei nicht gefunden – 日本語 ✗ failed')
  })
})
