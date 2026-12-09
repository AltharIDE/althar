import { chmodSync, copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { createServer } from 'node:net'
import { randomBytes } from 'node:crypto'

import { relayHomeName, RELAY_DOMAIN } from '@althar/contracts'
import { Agents } from '@althar/runtime'
import { decodePairingCode, relayKey, selfSignedCertificate } from '@althar/transport-node'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Fiber, Layer, Schema } from 'effect'

import { runCommand } from '../../src/commands/commands'
import { initializeWorkspace, serveWorkspace, type WorkspaceReady } from '../../src/workspace/workspace'
import { configureNetwork, readNetworkConfiguration } from '../../src/network/network'
import { parseOptions } from '../../src/config/options'
import { relayFiles } from '../../src/network/relay'
import { passSigner, signedPass, testAuthority } from '../../../../packages/transport-node/tests/fakeRelay'
import { temporary } from '../support'

const signer = passSigner()
const fixtures = new URL('../../../../packages/transport-node/tests/fixtures/tls/', import.meta.url)

/** A private file of the host user's own, as the host wants each of these. */
const privately = (path: string, contents: string | Buffer) => {
  writeFileSync(path, contents, { mode: 0o600 })
  chmodSync(path, 0o600)
  return path
}

/** A profile and worktrees, TLS for configure-network, and a relay file naming a pass, a key and an authority beside them. */
const fixture = (home = `home_${'4'.repeat(32)}`) => {
  const root = temporary()
  const profile = join(root, 'profile')
  const worktrees = join(root, 'worktrees')
  const secrets = join(root, 'relay')
  mkdirSync(profile, { mode: 0o700 })
  mkdirSync(worktrees, { mode: 0o700 })
  mkdirSync(secrets, { mode: 0o700 })
  const certificate = join(root, 'certificate.pem')
  const tlsKey = join(root, 'key.pem')
  copyFileSync(new URL('certificate.pem', fixtures), certificate)
  copyFileSync(new URL('key.pem', fixtures), tlsKey)
  chmodSync(certificate, 0o600)
  chmodSync(tlsKey, 0o600)
  const seed = randomBytes(32)
  const key = relayKey(Buffer.from(seed))
  const files = {
    pass: privately(join(secrets, 'pass.json'), JSON.stringify(signedPass(signer, { home, key: key.publicKey, regions: ['eu'] }))),
    key: privately(join(secrets, 'relay.key'), seed),
    ca: privately(join(secrets, 'ca.pem'), testAuthority().certificate),
  }
  const relay = (config: Record<string, unknown>) => privately(join(secrets, 'relay.json'), JSON.stringify(config))
  const configured = relay({ version: 1, pass: files.pass, key: files.key, domain: 'relay.test', ca: files.ca })
  const options = parseOptions(
    [
      'configure-network',
      '--profile',
      profile,
      '--worktrees',
      worktrees,
      '--key-file',
      join(root, 'keys/master'),
      '--origin',
      'https://home.test:6769',
      '--tls-certificate',
      certificate,
      '--tls-key',
      tlsKey,
      '--relay',
      configured,
    ],
    {},
    root,
  )
  return { root, profile, worktrees, secrets, files, key, relay, configured, options }
}

const freePort = Effect.promise(
  () =>
    new Promise<number>((resolve, reject) => {
      const server = createServer()
      server.once('error', reject)
      server.listen(0, '127.0.0.1', () => {
        const address = server.address()
        if (address === null || typeof address === 'string') return server.close(() => reject(new Error('No fixture port')))
        server.close((error) => (error == null ? resolve(address.port) : reject(error)))
      })
    }),
)

describe('phones in through Althar’s relay, on the host', () => {
  it('takes --relay with configure-network alone', () => {
    const { options, configured } = fixture()
    assert.strictEqual(options.network?.relay, configured)
    assert.throws(() => parseOptions(['serve', '--relay', configured], {}, '/tmp'), /--relay requires configure-network/)
    assert.throws(() => parseOptions(['configure-workers', '--relay', configured], {}, '/tmp'))
  })

  it.live('reads the relay file, the pass, the key and the authority it names', () =>
    Effect.gen(function* () {
      const { options, configured, files, key } = fixture()
      const read = yield* relayFiles(options, configured, Date.now())
      assert.strictEqual(read.domain, 'relay.test')
      assert.strictEqual(read.passPath, files.pass)
      assert.deepStrictEqual(read.pass, JSON.parse(readFileSync(files.pass, 'utf8')))
      assert.strictEqual(read.key.publicKey, key.publicKey)
      assert.isTrue(read.ca?.equals(readFileSync(files.ca)))
    }),
  )

  it.live('takes Althar’s own relay where the file names no domain or authority', () =>
    Effect.gen(function* () {
      const { options, files, relay } = fixture()
      const read = yield* relayFiles(options, relay({ version: 1, pass: files.pass, key: files.key }), Date.now())
      assert.strictEqual(read.domain, RELAY_DOMAIN)
      assert.isUndefined(read.ca)
    }),
  )

  it.live('refuses a relay file with anything it doesn’t read, or a domain that isn’t one', () =>
    Effect.gen(function* () {
      const { options, files, relay } = fixture()
      for (const config of [
        { version: 1, pass: files.pass, key: files.key, port: 443 },
        { version: 2, pass: files.pass, key: files.key },
        { version: 1, pass: files.pass },
        { version: 1, pass: files.pass, key: files.key, domain: 'Relay Test' },
        { version: 1, pass: 'pass.json', key: files.key },
      ])
        assert.strictEqual((yield* Effect.flip(relayFiles(options, relay(config)))).code, 'InvalidConfig', JSON.stringify(config))
    }),
  )

  it.live('refuses files others can read, a key of the wrong size or inside the profile, and files in project storage', () =>
    Effect.gen(function* () {
      const { options, files, relay, configured, profile, worktrees } = fixture()
      chmodSync(configured, 0o644)
      assert.strictEqual((yield* Effect.flip(relayFiles(options, configured))).code, 'UnsafePermissions')
      chmodSync(configured, 0o600)
      chmodSync(files.key, 0o640)
      assert.strictEqual((yield* Effect.flip(relayFiles(options, configured))).code, 'UnsafePermissions')
      chmodSync(files.key, 0o600)
      const short = privately(join(options.profile, '..', 'relay', 'short.key'), randomBytes(31))
      assert.include((yield* Effect.flip(relayFiles(options, relay({ version: 1, pass: files.pass, key: short })))).message, '32 raw bytes')
      const kept = privately(join(profile, 'relay.key'), randomBytes(32))
      assert.include(
        (yield* Effect.flip(relayFiles(options, relay({ version: 1, pass: files.pass, key: kept })))).message,
        'outside the host profile',
      )
      const inProject = privately(join(worktrees, 'relay.json'), readFileSync(configured))
      assert.strictEqual((yield* Effect.flip(relayFiles(options, inProject))).code, 'InvalidConfig')
      assert.strictEqual((yield* Effect.flip(relayFiles(options, join(options.profile, 'missing.json')))).code, 'InvalidConfig')
    }),
  )

  it.live('refuses a pass that isn’t one, is for another relay key, or has ended, and an authority that isn’t one', () =>
    Effect.gen(function* () {
      const { options, files, relay, configured, secrets } = fixture()
      privately(files.pass, '{ not json')
      assert.include((yield* Effect.flip(relayFiles(options, configured))).message, 'isn’t JSON')
      privately(files.pass, JSON.stringify({ pass: {} }))
      assert.include((yield* Effect.flip(relayFiles(options, configured))).message, 'isn’t a relay pass')
      const other = relayKey(randomBytes(32))
      privately(files.pass, JSON.stringify(signedPass(signer, { home: `home_${'4'.repeat(32)}`, key: other.publicKey, regions: ['eu'] })))
      assert.include((yield* Effect.flip(relayFiles(options, configured))).message, 'another relay key')
      const key = relayKey(readFileSync(files.key))
      const ended = signedPass(signer, {
        home: `home_${'4'.repeat(32)}`,
        key: key.publicKey,
        regions: ['eu'],
        from: -2 * 60_000,
        until: -60_000,
      })
      privately(files.pass, JSON.stringify(ended))
      assert.include((yield* Effect.flip(relayFiles(options, configured, Date.now()))).message, 'has ended')
      // A running workspace waits for the renewal of one that ended; only configuring it refuses it.
      yield* relayFiles(options, configured)
      const leaf = privately(join(secrets, 'leaf.pem'), selfSignedCertificate('A leaf', ['home.test'], Date.now()).certificate)
      assert.include(
        (yield* Effect.flip(relayFiles(options, relay({ version: 1, pass: files.pass, key: files.key, ca: leaf })))).message,
        'certificate authority',
      )
    }),
  )

  it.live('saves the relay with the network configuration, and a running workspace lets phones in by its relay names', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { root, options: given, files, key } = fixture()
        if (given.network === undefined) throw new Error('Missing fixture configuration')
        const port = yield* freePort
        const options = { ...given, network: { ...given.network, address: '127.0.0.1', port, origin: `https://127.0.0.1:${port}` } }
        const dependencies = {
          agents: Layer.succeed(Agents, Agents.from([])),
          agentConfigs: { homeDir: root, folder: join(root, 'agent-sync') },
        }
        const initialized = yield* initializeWorkspace(options, dependencies)
        // First a pass for another workspace: the workspace won't start with it.
        yield* configureNetwork(options)
        assert.strictEqual((yield* readNetworkConfiguration(options.profile))?.relay, options.network.relay)
        assert.include((yield* Effect.flip(serveWorkspace(options, () => Effect.void, dependencies))).message, 'another workspace')
        privately(
          files.pass,
          JSON.stringify(signedPass(signer, { home: initialized.workspaceId, key: key.publicKey, regions: ['eu', 'na'] })),
        )
        const ready = yield* Deferred.make<WorkspaceReady, unknown>()
        const host = yield* Effect.forkScoped(
          serveWorkspace(options, (info) => Effect.asVoid(Deferred.succeed(ready, info)), dependencies).pipe(
            Effect.catchCause((cause) => Effect.andThen(Deferred.failCause(ready, cause), Effect.failCause(cause))),
          ),
        )
        yield* Deferred.await(ready)
        const output: Array<string> = []
        yield* runCommand(
          { ...options, command: 'pair', json: true },
          { out: (line: string) => void output.push(line), node: process.execPath, entry: '/unused', path: '/bin' },
        )
        const { code } = Schema.decodeUnknownSync(Schema.Struct({ code: Schema.String }))(JSON.parse(output.at(-1) ?? ''))
        assert.deepStrictEqual(decodePairingCode(code).relays, [
          relayHomeName(initialized.workspaceId, 'eu', 'relay.test'),
          relayHomeName(initialized.workspaceId, 'na', 'relay.test'),
        ])
        yield* Fiber.interrupt(host)
      }),
    ),
  )
})
