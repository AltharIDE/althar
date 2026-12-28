import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { assert, describe, it } from '@effect/vitest'

import { at, dataOf, PLACES } from './registryData'

/*
 * What the Rust reads its agents from: every entry of the registry as data, for each system Althar runs on, with the
 * agents a person can connect (registry/catalog.ts), the folders each reads in a project (failures/localCause.ts) and
 * where keys are kept (registry/secrets.ts). Written with
 * `ALTHAR_WRITE_VECTORS=1`; without it, this fails where the file isn't what the registry says now.
 */

const FILE = fileURLToPath(new URL('../../../../apps/runtime/crates/agents/src/registry/registry.json', import.meta.url))

/** One place's registry: its entries in their order, and what stands beside them. */
const registryAt = (place: (typeof PLACES)[number]) =>
  at(place, async () => {
    const { agents, PLAIN_STRATEGY, REFUSAL_META, BWRAP_TRY } = await import('../../src/registry/registry')
    const { ACP_BLOCKED, ACP_PROFILES, ACP_REGISTRY_URL } = await import('../../src/registry/catalog')
    const { CLI_SIGN_INS, SECRET_PLACES } = await import('../../src/registry/secrets')
    const { projectFolders } = await import('../../src/failures/localCause')
    return {
      agents: Object.values(agents).map((agent) => ({
        ...dataOf(agent),
        ...(projectFolders[agent.id] === undefined ? {} : { projectFolders: projectFolders[agent.id] }),
      })),
      catalog: { url: ACP_REGISTRY_URL, blocked: ACP_BLOCKED, profiles: ACP_PROFILES },
      secrets: { places: SECRET_PLACES, cliSignIns: CLI_SIGN_INS },
      plainStrategy: PLAIN_STRATEGY,
      refusalMeta: REFUSAL_META,
      bwrapTry: BWRAP_TRY,
    }
  })

type Fields = Readonly<Record<string, unknown>>

/** Each entry once, as most say the same everywhere: `on` has, for each place, the fields that are another there. */
const written = (places: ReadonlyArray<{ readonly name: string; readonly agents: ReadonlyArray<Fields> }>) => {
  const [first] = places
  if (first === undefined) throw new Error('No place')
  return first.agents.map((agent, index) => {
    const theirs = places.map(({ name, agents }) => ({ name, fields: agents[index] ?? {} }))
    const keys = [...new Set(theirs.flatMap(({ fields }) => Object.keys(fields)))]
    const same = keys.filter((key) => new Set(theirs.map(({ fields }) => JSON.stringify(fields[key]))).size === 1)
    const on = Object.fromEntries(
      theirs.map(({ name, fields }) => [name, Object.fromEntries(Object.entries(fields).filter(([key]) => !same.includes(key)))]),
    )
    return {
      ...Object.fromEntries(same.map((key) => [key, agent[key]])),
      ...(same.length === keys.length ? {} : { on }),
    }
  })
}

describe('the registry the Rust reads', () => {
  it('is what the registry says now, on each system', async () => {
    const places = []
    for (const place of PLACES) places.push({ name: place.name, ...(await registryAt(place)) })
    const [first] = places
    if (first === undefined) return assert.fail('no place')
    const beside = ({ agents: _, name: __, ...rest }: typeof first) => JSON.stringify(rest)
    for (const place of places) assert.strictEqual(beside(place), beside(first), `${place.name}: what stands beside the entries is one`)
    const { agents: _, name: __, ...rest } = first
    const text = `${JSON.stringify({ agents: written(places), ...rest }, null, 2)}\n`
    if (process.env.ALTHAR_WRITE_VECTORS === '1') writeFileSync(FILE, text)
    assert.strictEqual(
      readFileSync(FILE, 'utf8'),
      text,
      'registry.json isn’t what the registry says now: write it again with ALTHAR_WRITE_VECTORS=1, and make the Rust read it.',
    )
  })
})
