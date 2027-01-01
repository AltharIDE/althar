import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit } from 'effect'

import { CLOCK } from '../src/index'
import { homeOn } from '../src/process/home'
import { processRuntime } from '../src/process/processRuntime'
import { type Program, programAt, typescript } from '../src/process/programs'
import { seeded } from '../src/process/seeds'

/*
 * What the harness says where a runtime doesn't come up, answers that it couldn't, or doesn't stop as it should: a scenario
 * then fails with that, and what the runtime said last, rather than waiting for its time to run out.
 */

const folder = Effect.acquireRelease(
  Effect.sync(() => mkdtempSync(join(tmpdir(), 'althar-programs-'))),
  (made) => Effect.sync(() => rmSync(made, { recursive: true, force: true })),
)

const home = Effect.gen(function* () {
  const from = yield* Effect.promise(async () => seeded('fresh'))
  return yield* Effect.acquireRelease(
    Effect.sync(() => homeOn(from, CLOCK)),
    (made) => Effect.sync(made.remove),
  )
})

/** What both ends write a message as. */
const WIRE = pathToFileURL(join(import.meta.dirname, '../../contracts/src/protocol/wire.ts')).href

/** A program of Node's that stands in for a runtime: it has `say`, to its parent, and `hears`, each control message that comes. */
const standIn = (does: string) =>
  Effect.map(folder, (at): Program => {
    const path = join(at, 'runtime.mjs')
    writeFileSync(
      path,
      `import { Socket } from 'node:net'
import { decodeWire, encodeWire } from '${WIRE}'
const pipe = new Socket({ fd: 3, readable: true, writable: true })
const say = (message) => {
  const body = Buffer.from(encodeWire(message))
  const header = Buffer.alloc(8)
  header.writeUInt32BE(body.length, 4)
  pipe.write(Buffer.concat([header, body]))
}
let hears = () => undefined
let came = Buffer.alloc(0)
pipe.on('data', (chunk) => {
  came = Buffer.concat([came, chunk])
  while (came.length >= 8 && came.length >= 8 + came.readUInt32BE(4)) {
    const end = 8 + came.readUInt32BE(4)
    const message = decodeWire(came.subarray(8, end).toString())
    came = came.subarray(end)
    hears(message)
  }
})
${does}`,
    )
    return programAt(path)
  })

const starts = (program: Program) =>
  Effect.flatMap(home, (made) => processRuntime({ program, home: made, start: { clock: CLOCK, ids: 'bad news' } }))

/** Why it failed, in its own words. */
const why = <A, R>(work: Effect.Effect<A, Error, R>) => Effect.map(Effect.flip(work), (error) => error.message)

/** Ready, settled whenever it is asked, and gone, as it is told, with `code`. */
const comesUp = (code: number, more = '') => `
hears = (message) => {
  ${more}
  if (message.type === 'test') say({ type: 'tested', requestId: message.requestId, value: null })
  if (message.type === 'shutdown') process.exit(${code})
}
say({ type: 'runtime-ready' })`

describe('a runtime that isn’t as it should be', () => {
  it.live('is said to be gone where it never came up, with the last it said', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const nowhere = join(yield* folder, 'no-such-runtime')
        assert.match(yield* why(starts(programAt(nowhere))), /no-such-runtime exited \(.*ENOENT/)
        const ends = yield* standIn(`process.stderr.write('The store is from a newer Althar.\\n', () => process.exit(3))`)
        assert.match(yield* why(starts(ends)), / exited \(3\)\nThe store is from a newer Althar\.$/)
        const killed = yield* standIn(`process.kill(process.pid, 'SIGKILL')`)
        assert.match(yield* why(starts(killed)), / exited \(SIGKILL\)/)
      }),
    ),
  )

  it.live('is said not to serve a profile it can’t, one another runtime has too', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const failed = yield* standIn(`say({ type: 'store-failed', message: 'It is no store.' })`)
        assert.match(yield* why(starts(failed)), /can't serve the profile: .*It is no store\./)
        const made = yield* home
        const start = { clock: CLOCK, ids: 'twice' }
        const first = yield* processRuntime({ program: typescript(), home: made, start })
        const second = processRuntime({ program: typescript(), home: made, start })
        assert.match(yield* why(Effect.scoped(second)), /can't serve the profile: .*profile-in-use/)
        yield* first.stop
      }),
    ),
  )

  it.live('has what it couldn’t do said where it was asked, and answers nobody asked for let be', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const refuses = yield* standIn(
          comesUp(
            0,
            `if (message.do === 'tick') return say({ type: 'tested', requestId: message.requestId, error: 'No such loop.' })
  if (message.type === 'work') {
    say({ type: 'tested', requestId: 'nobody asked', value: null })
    say({ type: 'work', requestId: 'nobody asked', value: null })
    return say({ type: 'work', requestId: message.requestId, error: 'It is stopping.' })
  }`,
          ),
        )
        const runtime = yield* starts(refuses)
        assert.strictEqual(yield* why(runtime.ask({ do: 'tick', loop: 'No.such' })), 'No such loop.')
        assert.strictEqual(yield* why(runtime.app({ type: 'work' })), 'It is stopping.')
        yield* runtime.stop
      }),
    ),
  )

  it.live('is said to have stopped badly where it ends with a failure', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* starts(yield* standIn(comesUp(2)))
        assert.match(yield* why(runtime.stop), / stopped badly \(2\)/)
        // Gone by then: what is asked of it says so.
        assert.isTrue(Exit.isFailure(yield* Effect.exit(runtime.ask({ do: 'settle' }))))
      }),
    ),
  )
})
