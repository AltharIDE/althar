import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { Secrets } from '@althar/runtime'
import { Effect } from 'effect'
import { expect, it } from 'vitest'

import { initializeVault, openVault } from '../../src/service/vault'
import { temporary } from '../support'

/*
 * A vault each program sealed, which the other opens: this one's is `vault.json`, made here with ALTHAR_WRITE_VECTORS=1 and
 * opened by apps/runtime/crates/host/tests/vault.rs, whose own, `vaultOfRust.json`, is made there the same way and opened
 * here. Their keys are theirs alone, made for the test.
 */
const VECTORS = join(import.meta.dirname, '../../../runtime/crates/host/tests/vectors')

interface Sealed {
  /** The master key, in hexadecimal. */
  readonly key: string
  /** What the profile keeps of it, each file by its path there. */
  readonly files: Readonly<Record<string, string>>
  readonly secrets: Readonly<Record<string, string>>
}

const SECRETS = { 'connection.one': 'made-up-for-a-test', _two: 'né à Genève 🌍\n', three: '' }
const at = (root: string) => ({ profile: join(root, 'profile'), keyFile: join(root, 'keys', 'master-key') })

const sealed = async (): Promise<Sealed> => {
  const where = at(temporary())
  await Effect.runPromise(initializeVault(where))
  await Effect.runPromise(
    Effect.scoped(
      Effect.gen(function* () {
        const vault = yield* openVault(where)
        yield* Effect.flatMap(Secrets, (secrets) =>
          Effect.forEach(Object.entries(SECRETS), ([name, value]) => secrets.set(name, value)),
        ).pipe(Effect.provide(vault.secrets))
      }),
    ),
  )
  const kept = ['host-vault.json', ...readdirSync(join(where.profile, 'secrets')).map((name) => `secrets/${name}`)]
  return {
    key: readFileSync(where.keyFile).toString('hex'),
    files: Object.fromEntries(kept.map((path) => [path, readFileSync(join(where.profile, path), 'utf8')])),
    secrets: SECRETS,
  }
}

it.skipIf(process.platform === 'win32').each(['vault.json', 'vaultOfRust.json'])('opens the vault kept as %s', async (name) => {
  const file = join(VECTORS, name)
  if (name === 'vault.json' && process.env.ALTHAR_WRITE_VECTORS === '1') writeFileSync(file, `${JSON.stringify(await sealed(), null, 2)}\n`)
  const { key, files, secrets } = JSON.parse(readFileSync(file, 'utf8')) as Sealed
  const where = at(temporary())
  for (const folder of [where.profile, join(where.profile, 'secrets'), join(where.keyFile, '..')])
    mkdirSync(folder, { recursive: true, mode: 0o700 })
  for (const [path, text] of Object.entries(files)) writeFileSync(join(where.profile, path), text, { mode: 0o600 })
  writeFileSync(where.keyFile, Buffer.from(key, 'hex'), { mode: 0o600 })
  const read = await Effect.runPromise(
    Effect.scoped(
      Effect.gen(function* () {
        const vault = yield* openVault(where)
        return yield* Effect.flatMap(Secrets, (kept) => Effect.forEach(Object.keys(secrets), (one) => kept.get(one))).pipe(
          Effect.provide(vault.secrets),
        )
      }),
    ),
  )
  expect(read).toEqual(Object.values(secrets))
})
