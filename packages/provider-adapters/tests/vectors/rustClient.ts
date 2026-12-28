import { spawn } from 'node:child_process'

import { Effect } from 'effect'

import { type HeardCase, startedBy } from './heardCases'

/**
 * The program that plays a case with the Rust client, built by `cargo build -p althar-agents --example heard`: the Rust
 * workflow builds it and runs the tests that ask it. Without it they are skipped, and say so.
 */
export const program = process.env.ALTHAR_RUST_AGENT_CLIENT

/** What the Rust program answers. */
export const asked = (question: object): Effect.Effect<unknown> =>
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
export const heardByRust = (one: HeardCase) => asked({ ...startedBy(one), cwd: process.cwd(), case: one })

/** What differs each time it is run: a pid, a time and the name of a temporary folder. */
export const plain = (heard: unknown): string =>
  JSON.stringify(heard, null, 1)
    .replaceAll(/\/tmp\/[^"\\\s]+/g, '<path>')
    .replaceAll(/\d+/g, '#')
