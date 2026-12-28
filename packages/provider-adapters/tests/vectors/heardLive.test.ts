import { spawn } from 'node:child_process'
import { existsSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { externalDefinition } from '../../src/registry/catalog'
import { qualifyAcp } from '../../src/connection/qualification'
import { COMPATIBILITY_FAULTS } from '../../src/testing/compatibilityPeer'
import { CASES, type HeardCase, heardOf, startedBy } from './heardCases'

/*
 * The two clients with the same agents, each a process of its own: what the Rust one hears of every case is what the
 * TypeScript one does, and neither leaves a program behind. ALTHAR_RUST_AGENT_CLIENT names the program that plays a case
 * with the Rust client, built by `cargo build -p althar-agents --example heard`; the Rust workflow builds it and runs
 * these. Without it they are skipped, and say so.
 */

const program = process.env.ALTHAR_RUST_AGENT_CLIENT

/** What the Rust program answers. */
const asked = (question: object): Effect.Effect<unknown> =>
  Effect.promise(
    () =>
      new Promise((resolve, reject) => {
        const child = spawn(program ?? 'false', [], { stdio: ['pipe', 'pipe', 'inherit'] })
        let said = ''
        child.stdout.setEncoding('utf8').on('data', (chunk: string) => (said += chunk))
        child.once('error', reject)
        child.once('close', (code) => (code === 0 ? resolve(JSON.parse(said)) : reject(new Error(`It ended with ${code}: ${said}`))))
        child.stdin.end(JSON.stringify(question))
      }),
  )

/** What the Rust client hears of a case. */
const heardByRust = (one: HeardCase) => asked({ ...startedBy(one), cwd: process.cwd(), case: one })

/** What differs each time it is run: a pid, a time and the name of a temporary folder. */
const plain = (heard: unknown): string =>
  JSON.stringify(heard, null, 1)
    .replaceAll(/\/tmp\/[^"\\\s]+/g, '<path>')
    .replaceAll(/\d+/g, '#')

/** The programs an agent says it left running. */
const leftIn = (heard: unknown): ReadonlyArray<number> => {
  const said = JSON.stringify(heard).matchAll(/"left (\d+)"/g)
  return Array.from(said, ([, pid]) => Number(pid))
}

describe.skipIf(program === undefined)('the Rust client and the TypeScript one, with the same agent', () => {
  for (const one of CASES)
    it.live(`hear the same: ${one.name}`, () =>
      Effect.gen(function* () {
        const typescript = yield* heardOf(one)
        const rust = yield* heardByRust(one)
        if (one.live === true) assert.strictEqual(plain(rust), plain(typescript))
        else assert.strictEqual(JSON.stringify(rust), JSON.stringify(typescript))
        const left = [...leftIn(typescript), ...leftIn(rust)]
        assert.lengthOf(left, one.rude?.startsWith('child') === true ? 2 : 0)
        const running = Effect.sync(() => left.filter((pid) => existsSync(`/proc/${pid}`)))
        yield* until(running, (pids) => pids.length === 0, 'what the agent left running, stopped')
      }),
    )
})

const peerMain = fileURLToPath(new URL('../../src/testing/compatibilityAgentMain.ts', import.meta.url))

describe.skipIf(program === undefined)('an agent of the person’s own, checked by either', () => {
  for (const fault of [null, ...COMPATIBILITY_FAULTS])
    it.live(fault === null ? 'is enabled where it keeps to the contract' : `is refused for the same reason: ${fault}`, () =>
      Effect.gen(function* () {
        const started = { command: 'bun', args: fault === null ? [peerMain] : [peerMain, fault] }
        const connection = {
          id: 'acp-test',
          name: 'Test',
          ...started,
          mode: 'ask',
          readerMode: 'read',
          modeOption: 'mode',
          modelOption: 'model',
          effortOption: null,
          held: {},
          registryId: null,
          registryVersion: null,
        } as const
        const typescript = yield* qualifyAcp(externalDefinition(connection), (cwd) => ({ _tag: 'Process', spec: started, cwd })).pipe(
          Effect.map((version) => ({ version })),
          Effect.catch((failed) => Effect.succeed({ refused: failed instanceof Error ? failed.message : String(failed) })),
        )
        assert.deepStrictEqual(yield* asked({ ...started, cwd: process.cwd(), check: connection }), typescript)
        assert.property(typescript, fault === null ? 'version' : 'refused')
      }),
    )
})
