import { execFileSync, spawn } from 'node:child_process'
import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { delimiter, join } from 'node:path'
import { fileURLToPath } from 'node:url'

import type { AgentId } from '../../src/registry/registry'
import { program } from './rustClient'

/*
 * The same question put to each client, each in a program of its own given the same environment: the TypeScript's
 * (`nodeClient.ts`) on Node, as the app starts it, and the Rust's.
 */

type Home = Readonly<Record<string, string>>

export type UsageQuestion =
  | { readonly what: 'channel'; readonly agent: AgentId; readonly home?: Home; readonly within: number }
  | { readonly what: 'credentials'; readonly agent: AgentId; readonly home?: Home }
  | { readonly what: 'limits'; readonly home?: Home }
  | {
      readonly what: 'endpoint'
      readonly source: string
      readonly agent: AgentId
      readonly provider: string
      readonly home: string
      readonly times: number
    }

export interface Question {
  readonly usage: UsageQuestion
}

const answered = (command: string, args: ReadonlyArray<string>, question: Question, env: Record<string, string>): Promise<unknown> =>
  new Promise((resolve, reject) => {
    const child = spawn(command, args, { env, stdio: ['pipe', 'pipe', 'inherit'] })
    let said = ''
    child.stdout.setEncoding('utf8').on('data', (chunk: string) => (said += chunk))
    child.once('error', reject)
    child.once('close', (code) => (code === 0 ? resolve(JSON.parse(said)) : reject(new Error(`${command} ended with ${code}: ${said}`))))
    child.stdin.end(JSON.stringify(question))
  })

/** The clients, by name, with a folder of the test's own: each answers a question in an environment. */
export const clients = () => {
  const folder = mkdtempSync(join(tmpdir(), 'althar-both-'))
  const main = join(folder, 'nodeClient.mjs')
  execFileSync('bun', ['build', fileURLToPath(new URL('nodeClient.ts', import.meta.url)), '--target', 'node', '--outfile', main], {
    stdio: 'pipe',
  })
  const started = (env: Record<string, string>) => ({ PATH: process.env.PATH ?? '', HOME: folder, TMPDIR: tmpdir(), ...env })
  const typescript = (question: Question, env: Record<string, string> = {}) =>
    answered(process.execPath, ['--no-warnings', '--use-system-ca', '--use-env-proxy', main], question, started(env))
  const rust = (question: Question, env: Record<string, string> = {}) => answered(program ?? 'false', [], question, started(env))
  return { folder, typescript, rust }
}

/** A folder with a program of this name in it, first on the path, that runs this script. */
export const pathWith = (folder: string, name: string, script: string): Record<string, string> => {
  const own = mkdtempSync(join(folder, `${name}-`))
  writeFileSync(join(own, 'main.cjs'), script)
  writeFileSync(join(own, name), `#!/bin/sh\nexec ${JSON.stringify(process.execPath)} ${JSON.stringify(join(own, 'main.cjs'))} "$@"\n`)
  chmodSync(join(own, name), 0o755)
  return { PATH: `${own}${delimiter}${process.env.PATH ?? ''}` }
}

/** What an answer says, but for the times in it. */
export const timeless = (answer: unknown): unknown =>
  JSON.parse(JSON.stringify(answer).replaceAll(/\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z/g, '<time>'))
