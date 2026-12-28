import { existsSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { externalDefinition } from '../../src/registry/catalog'
import { qualifyAcp } from '../../src/connection/qualification'
import { COMPATIBILITY_FAULTS } from '../../src/testing/compatibilityPeer'
import { CASES, heardOf } from './heardCases'
import { asked, heardByRust, plain, program } from './rustClient'

/*
 * The two clients with the same agents, each a process of its own: what the Rust one hears of every case is what the
 * TypeScript one does, and neither leaves a program behind.
 */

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
