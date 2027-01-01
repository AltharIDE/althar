import { AgentExited, AgentRequestFailed, AgentStartFailed, OptionUnavailable, TurnInProgress } from '@althar/provider-adapters'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Cause, Duration } from 'effect'

import { startsAgain } from '../../src/agents/installs/startAgain'
import { agentSaid, sentWords } from '../../src/store/words/words'
import {
  commandOfCall,
  exitCodeIn,
  type InHand,
  type LeftRunning,
  printedMore,
  servingAt,
  shownOf,
  stillBusy,
} from '../../src/workspace/launches/leftRunning'

/*
 * What a start that failed says and whether it is made again, and what is read of a command an agent left running, for the
 * Rust to say and read the same (apps/runtime/crates/sessions/tests/starts.rs). What this computer is called differs by
 * its system, so a vector says it as `$DEVICE`.
 */

const FILE = new URL('../../../../apps/runtime/crates/sessions/tests/vectors/starts.json', import.meta.url)
const { kept, vector } = vectors(FILE)
afterAll(kept)

type Failed = Readonly<Record<string, string>>

const errorOf = ({ of = '', ...fields }: Failed) => {
  switch (of) {
    case 'start':
      return new AgentStartFailed({ command: fields.command ?? 'codex', reason: fields.reason ?? '' })
    case 'exited':
      return new AgentExited({ code: 1, signal: null, stderr: fields.stderr ?? '' })
    case 'option':
      return new OptionUnavailable({ configId: 'model', value: 'large', available: ['small'] })
    case 'busy':
      return new TurnInProgress({ sessionId: 's1' })
    default:
      return new AgentRequestFailed({
        method: 'session/new',
        failure: of as AgentRequestFailed['failure'],
        message: fields.message ?? '',
        ...(fields.resetsAt === undefined ? {} : { resetsAt: fields.resetsAt }),
      })
  }
}

describe('what went to a worker as a task started there', () => {
  it('says how much, and what it carried', () => {
    for (const sent of [
      { bytes: 0, thin: true, keeps: true },
      { bytes: 3_565_158, thin: false, keeps: true },
      { bytes: 850_000, thin: false, keeps: false },
    ])
      vector(`sent: ${sent.bytes} bytes`, sent, sentWords(sent, 'Studio'))
  })
})

describe('a start that failed', () => {
  const says = (name: string, failed: Failed) =>
    it(name, () => {
      const error = errorOf(failed)
      const said = (bundled: boolean) => agentSaid(error, { bundled })?.replaceAll(/this (?:computer|Mac|PC)/g, '$DEVICE')
      vector(`failed: ${name}`, failed, { said: said(false), bundled: said(true), again: startsAgain(Cause.fail(error)) })
    })
  says('a command that isn’t there', { of: 'start', command: 'codex', reason: 'spawn codex ENOENT' })
  says('one with no name', { of: 'start', command: '', reason: 'spawn ENOENT' })
  says('out of reach of its sandbox', { of: 'start', command: 'flatpak-spawn', reason: 'exited' })
  says('out of reach, as its reason says', { of: 'start', command: 'codex', reason: 'org.freedesktop.Flatpak was refused' })
  says('a command that won’t run', { of: 'start', command: 'codex', reason: 'spawn EACCES' })
  says('a version its adapter can’t drive', { of: 'start', command: 'codex', reason: 'Unsupported protocol version: 2' })
  says('a module missing', { of: 'start', command: 'codex', reason: "Error: Cannot find module '@acme/core'\nRequire stack:" })
  says('it stopped, saying nothing', { of: 'exited' })
  says('it stopped, saying why', { of: 'exited', stderr: 'warming up\nError: the config is not JSON\n' })
  says('it stopped on a module missing', { of: 'exited', stderr: "Error: Cannot find package 'zod' imported from /opt/agent.js\n" })
  says('it stopped, signed out', { of: 'exited', stderr: 'Error: Not logged in. Please run codex login\n' })
  says('it stopped, its network down', { of: 'exited', stderr: 'Error: getaddrinfo ENOTFOUND api.example.com\n' })
  says('it stopped on a folder of this computer', {
    of: 'exited',
    stderr: "Error: ENOTDIR: not a directory, mkdir '/home/someone/.codex/x'\n    at Object.mkdirSync (node:fs:1)\n",
  })
  says('it crashed', { of: 'exited', stderr: 'thread main panicked at src/main.rs:1:1:\nindex out of bounds\n' })
  says('a bridge that couldn’t reach the device', { of: 'exited', stderr: 'flatpak-spawn: Portal call failed' })
  says('a database a newer one moved on', { of: 'exited', stderr: 'SQLiteError: no such column: project_id\n' })
  says('signed out, with nothing more', { of: 'auth_required', message: 'Internal error' })
  says('signed out, as it says', { of: 'auth_required', message: 'Please sign in first' })
  says('a sign-in that ended', { of: 'auth_required', message: 'OAuth token has expired' })
  says('out of usage', { of: 'usage_limit', message: 'limit' })
  says('out of usage until later', { of: 'usage_limit', message: 'limit', resetsAt: '2026-11-02T10:00:00.000Z' })
  says('its context full', { of: 'context_full', message: 'too long' })
  says('its conversation lost', { of: 'session_lost', message: 'gone' })
  says('its service down', { of: 'transient', message: 'API Error: 503 overloaded' })
  says('its service down, with no reason', { of: 'transient', message: 'Internal error' })
  says('its network down', { of: 'transient', message: 'fetch failed: ECONNREFUSED 127.0.0.1:443' })
  says('refused', { of: 'invalid_request', message: 'Invalid params: cwd must be absolute' })
  says('failed with no reason', { of: 'unknown', message: 'Internal error: ' })
  says('failed, saying why', { of: 'unknown', message: 'Something broke\nand more' })
  says('failed on a stack of its own', { of: 'unknown', message: "TypeError: Cannot read properties of undefined (reading 'x')" })
  says('a model it doesn’t offer', { of: 'option' })
  says('a turn already running', { of: 'busy' })
})

describe('a command left running', () => {
  const left: LeftRunning = {
    id: 'bg1',
    command: 'bun dev',
    name: '',
    toolCallId: null,
    outputPath: null,
    printed: '',
    url: null,
    inferred: false,
    startedAt: '2026-11-02T09:00:00.000Z',
    ended: null,
  }

  it('says where it answers and how it ended', () => {
    for (const [name, output] of Object.entries({
      vite: '  \u001b[32mVITE\u001b[39m ready\n  ➜  Local:   \u001b[36mhttp://localhost:\u001b[1m5173\u001b[22m/\u001b[39m\n',
      python: 'Serving HTTP on :: port 8000 (http://[::]:8000/) ...',
      'any address': 'Serving HTTP on 0.0.0.0 port 8000 (http://0.0.0.0:8000/) ...',
      loopback: '* Listening on http://127.0.0.1:3000',
      'a name of its own': 'Ready on https://app.localhost:4443/admin.',
      elsewhere: '  ➜  Network: http://192.168.1.20:5173/\nfetching https://registry.npmjs.org/',
      nothing: '',
      ended: 'error: Port 5173 is in use\n[exited with code 1]\n',
      'ended by a signal': '[exited with code -9]',
      'said earlier': '[exited with code 1]\nand then more',
    }))
      vector(`output: ${name}`, { output }, { url: servingAt(output), code: exitCodeIn(output) })
    const more = printedMore('é'.repeat(16_380), 'and more')
    vector('output: kept to its end', { printed: '‹é×16380›', more: 'and more' }, { units: more.length, ends: more.slice(-9) })
  })

  it('is named by its command, or what is said of it', () => {
    const named = (name: string, call: Readonly<Record<string, unknown>> | undefined, called: string) =>
      vector(`command: ${name}`, { call: call ?? null, name: called }, commandOfCall(call, called))
    named('a line', { rawInput: { command: 'bun dev', description: 'Start the dev server' } }, 'Start the dev server')
    named('words, and a name', { rawInput: { command: ['/bin/zsh', '-lc', 'bun dev'] } }, 'bun dev')
    named('no call', undefined, 'bun dev')
    named('words alone', { rawInput: { command: ['make', 'serve'] }, title: 'Serve' }, '')
    named('a title alone', { rawInput: {}, title: 'Serve the docs' }, '')
    named('nothing', { rawInput: {} }, '')
    const shown = (name: string, more: Partial<LeftRunning>) => vector(`shown: ${name}`, more, shownOf({ ...left, ...more }))
    shown('by its command', {})
    shown('by its name', { name: 'Site dev server', command: 'cd /w/site && node_modules/.bin/vp dev --port 1 2>&1 | tail -20' })
    shown('named as its command', { name: 'bun dev' })
    shown('ended, where it answered', { url: 'http://localhost:5173/', ended: { at: '2026-11-02T09:01:00.000Z', code: 0 } })
    shown('ended, its code unknown', { ended: { at: '2026-11-02T09:01:00.000Z', code: null } })
  })

  it('keeps its agent at work, or not', () => {
    const idle: InHand = { turnRunning: false, background: [], callsOpen: 0, workedAt: null }
    const now = 1_000_000
    const busy = (name: string, more: Partial<InHand>) =>
      vector(`busy: ${name}`, more, stillBusy({ ...idle, ...more }, now, Duration.seconds(30), Duration.minutes(5)))
    const ended = { at: '2026-11-02T09:01:00.000Z', code: 0 }
    busy('at rest', {})
    busy('in a turn', { turnRunning: true })
    busy('in a call', { callsOpen: 1 })
    busy('a command going', { background: [{ ended: null, url: null, command: 'make deploy' }] })
    busy('a command over', { background: [{ ended, url: null, command: 'make deploy' }] })
    busy('a server', { background: [{ ended: null, url: 'http://localhost:1/', command: 'bun dev' }] })
    busy('a test run that serves', { background: [{ ended: null, url: 'http://localhost:1/', command: 'bunx Playwright test' }] })
    busy('spoke just now', { workedAt: now - 29_999 })
    busy('spoke a while ago', { workedAt: now - 30_000 })
    busy('on its way to wake', { wakeAt: now - 299_999 })
    busy('never woke', { wakeAt: now - 300_000 })
  })
})
