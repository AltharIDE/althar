import { Buffer } from 'node:buffer'

import { vectors } from '@althar/testing/vectors'
import { describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { CASES, heardOf } from './heardCases'

/*
 * Whole conversations with the fake agent as a process, for the Rust client to have again
 * (apps/runtime/crates/agents/tests/agents/vectors/heard.rs): every line that crossed, in the order it did, and what the
 * TypeScript client made of it. The Rust client is given the agent's lines again, and must say each of Althar's, byte for
 * byte, and hear the same.
 */

const file = new URL('../../../../apps/runtime/crates/agents/tests/vectors/heard.json', import.meta.url)

/** The lines of a conversation, in the order each was whole: `>` Althar's, `<` the agent's. */
const lines = () => {
  const held = { to_agent: '', from_agent: '' }
  const decoders = { to_agent: new TextDecoder(), from_agent: new TextDecoder() }
  const crossed: Array<string> = []
  return {
    crossed,
    capture: (frame: { readonly direction: 'to_agent' | 'from_agent'; readonly bytes: Uint8Array }) => {
      const { direction } = frame
      const all = (held[direction] + decoders[direction].decode(Buffer.from(frame.bytes), { stream: true })).split('\n')
      held[direction] = all.pop() ?? ''
      for (const line of all) crossed.push(`${direction === 'to_agent' ? '>' : '<'}${line}`)
    },
  }
}

/**
 * The conversation with each option and mode Althar sets said just before it is answered: put back in the middle of a
 * turn, it crosses what the agent goes on saying, first or last as the computer has it.
 */
const settled = (crossed: ReadonlyArray<string>) => {
  const sets = crossed.filter((line) => /^>.*"method":"session\/set_/.test(line))
  const idOf = (line: string) => (JSON.parse(line.slice(1)) as { readonly id?: number }).id
  const asked = new Map(sets.map((line) => [idOf(line), line]))
  return crossed.flatMap((line) => {
    if (sets.includes(line)) return []
    const set = line.startsWith('<') && !line.includes('"method":') ? asked.get(idOf(line)) : undefined
    return set === undefined ? [line] : [set, line]
  })
}

// Left out on Windows, whose own paths Node would read these made-up ones by.
describe.skipIf(process.platform === 'win32')('conversations for the Rust client', () => {
  it.live('are what the TypeScript client says and hears', () =>
    Effect.gen(function* () {
      const { vector, kept } = vectors(file)
      for (const one of CASES) {
        if (one.live === true) continue
        const { capture, crossed } = lines()
        const heard = yield* heardOf(one, capture)
        const { name, ...asked } = one
        vector(name, { ...asked, crossed: settled(crossed) }, heard)
      }
      kept()
    }),
  )
})
