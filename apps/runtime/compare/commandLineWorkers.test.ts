import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { chmodSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { connect, createServer, type Socket } from 'node:net'
import { join } from 'node:path'

import { decodeWire, encodeWire } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { workerCertificates } from '../../../packages/worker-protocol/integration/workerCertificates'
import { both, builds, type Ended, type Name, runs, windows } from './commandLine'
import { id, workspace } from './commandLineWorkspace'
import { folder } from './folders'

/*
 * `althar workers` in Rust (crates/cli, `workers`) held to apps/cli's: the operator's certificates, on a workspace that runs, and a
 * task's files from a worker, which a stand-in between the two and that workspace answers for.
 */

builds()

/** What both end as, run one after the other, each given arguments of its own where what one does stays done. */
const each = async (args: (name: Name) => ReadonlyArray<string>, tell: (ended: Ended, name: Name) => Ended = (ended) => ended) => {
  const one = async (name: Name) => tell(await runs(name, ['workers', ...args(name)]), name)
  const [typescript, inRust] = [await one('TypeScript'), await one('Rust')]
  assert.deepStrictEqual(inRust, typescript)
  return inRust
}

const git = (cwd: string, ...args: ReadonlyArray<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd })
    .toString()
    .trim()

/** A repository as its worker has it: one file, edited and staged since it was committed. */
const fromWorker = () => {
  const at = folder('cli-worker')
  git(at, 'init', '-qb', 'main')
  writeFileSync(join(at, 'input'), 'committed')
  git(at, 'add', 'input')
  git(at, 'commit', '-qm', 'Base')
  const [head, index] = [git(at, 'rev-parse', 'HEAD'), git(at, 'write-tree')]
  writeFileSync(join(at, 'input'), 'worker edit')
  git(at, 'add', 'input')
  const tree = git(at, 'write-tree')
  for (const [name, object] of [
    ['worker-index', index],
    ['worker-snapshot', tree],
  ] as const)
    git(at, 'update-ref', `refs/althar/${name}`, git(at, 'commit-tree', object, '-p', head, '-m', name))
  const bundle = join(at, 'worker.bundle')
  git(at, 'bundle', 'create', bundle, 'refs/althar/worker-index', 'refs/althar/worker-snapshot')
  const bytes = readFileSync(bundle)
  return { bytes, head, tree, index, sha256: createHash('sha256').update(bytes).digest('hex') }
}

interface Asked {
  readonly _tag: string
  readonly id: unknown
  readonly tag: string
  readonly payload: Readonly<Record<string, unknown>>
}

/** A profile whose socket passes all on to the workspace of `profile`, but for the calls `answers` has an answer to. */
const standingIn = async (profile: string, answers: (asked: Asked) => unknown) => {
  const at = folder('cli-stand-in')
  const described = JSON.parse(readFileSync(join(profile, 'api/endpoint.json'), 'utf8')) as { readonly address: string }
  const address = windows ? `\\\\.\\pipe\\althar-stand-in-${process.pid}-${Date.now()}` : join(folder('s'), 's')
  const passes = (from: Socket, to: Socket, heard: (body: Buffer) => boolean) => {
    let held = Buffer.alloc(0)
    from.on('data', (data: Buffer) => {
      held = Buffer.concat([held, data])
      while (held.length >= 4 && held.length >= 4 + held.readUInt32BE(0)) {
        const end = 4 + held.readUInt32BE(0)
        const frame = held.subarray(0, end)
        held = held.subarray(end)
        if (!heard(frame.subarray(4))) to.write(frame)
      }
    })
    from.on('close', () => void to.destroy())
    from.on('error', () => undefined)
  }
  const server = createServer((client) => {
    const workspace = connect(described.address)
    passes(workspace, client, () => false)
    passes(client, workspace, (body) => {
      // Who it is comes first, as an object; then each message, with which kind it is.
      const spoken = decodeWire(body.toString())
      const [kind, message] = (Array.isArray(spoken) ? spoken : []) as [number?, Asked?]
      const answer = kind === 0 && message?._tag === 'Request' ? answers(message) : undefined
      if (answer === undefined) return false
      const said = Buffer.from(encodeWire([1, { _tag: 'Exit', requestId: message?.id, exit: { _tag: 'Success', value: answer } }]))
      const length = Buffer.alloc(4)
      length.writeUInt32BE(said.length)
      client.write(Buffer.concat([length, said]))
      return true
    })
  })
  await new Promise<void>((resolve) => void server.listen(address, resolve))
  chmodSync(at, 0o700)
  mkdirSync(join(at, 'api'), { mode: 0o700 })
  writeFileSync(join(at, 'api/endpoint.json'), JSON.stringify({ ...described, address }), { mode: 0o600 })
  return { profile: at, close: () => void server.close() }
}

describe('althar workers', () => {
  it('says what is wrong with what it is given, and ends with 2', async () => {
    const fetch = ['fetch-file', '--project', id('proj', '1'), '--task', id('task', '2'), '--path', 'out.log', '--out', '/out.log']
    for (const args of [
      [],
      ['unknown'],
      ['disable', '--worker', 'unused'],
      ['disable', 'more'],
      ['disable', '--', 'more'],
      ['disable', '-'],
      ['disable', '-p'],
      ['disable', '--nothing'],
      ['disable', '--nothing=1'],
      ['enroll'],
      ['enroll', '--certificate'],
      ['enroll', '--certificate', ' '],
      ['enroll', '--certificate', '--project', 'x'],
      ['enroll', '--certificate=a'],
      ['revoke', '--worker', 'w', '--project='],
      ['configure', '--port', 'zero'],
      ['configure', '--port=0'],
      ['configure', '--port', '65536'],
      ['configure', '--port', '6771'],
      [...fetch, '--ssh', 'my-vps'],
      [...fetch, '--ssh', 'my-vps', '--workspace', id('ws', '3')],
      [...fetch, '--profile', '/p', '--ssh', 'my-vps'],
      [...fetch, '--remote-profile', '/p'],
      [...fetch, '--thread', id('thr', '2')],
      [...fetch, '--folder='],
      fetch.slice(0, -2),
      ['fetch-file', '--thread', 'wrong'],
      ['test-copy', '--thread', id('thr', '2'), '--into', '/into'],
      ['test-copy', '--thread', id('thr', '2'), '--into', '/into', '--'],
      ['test-copy', '--thread', id('thr', '2'), '--', 'true'],
    ])
      assert.strictEqual((await both(['workers', ...args])).code, 2, args.join(' '))
  })

  it('has a workspace take an operator’s workers, or none', async () => {
    const root = folder('cli-certificates')
    const certificates = workerCertificates(root, true)
    const kept = (profile: string) => readFileSync(join(profile, 'workers.json'), 'utf8')
    const profiles = { TypeScript: join(root, 'typescript'), Rust: join(root, 'rust') }
    for (const profile of Object.values(profiles)) mkdirSync(profile, { mode: 0o700 })
    const configure = (ca: string, certificate: string, key: string, ...more: ReadonlyArray<string>) =>
      each((name) => {
        const named = ['--ca', certificates(ca), '--certificate', certificates(certificate), '--key', certificates(key)]
        return ['configure', '--profile', profiles[name], ...named, ...more]
      })
    assert.deepStrictEqual(await configure('home-ca.pem', 'home.pem', 'home.key'), {
      code: 0,
      out: 'Worker listener configured. Restart Desktop to apply it.\n',
      err: '',
    })
    assert.strictEqual(kept(profiles.Rust), kept(profiles.TypeScript))
    const before = kept(profiles.Rust)
    chmodSync(certificates('relay.pem'), 0o644)
    for (const wrong of [
      ['home.pem', 'home.pem', 'home.key'],
      ['home-ca.pem', 'home.pem', 'enrolled.key'],
      ['home-ca.pem', 'nowhere.pem', 'home.key'],
      ['home-ca.pem', 'relay.pem', 'relay.key'],
      ['home-ca.pem', 'home.pem', 'home.key', '--address', 'localhost'],
      ['home-ca.pem', 'home.pem', 'home.key', '--relay', certificates('home.cnf')],
    ] as ReadonlyArray<[string, string, string, ...ReadonlyArray<string>]>) {
      const refused = await configure(...wrong)
      assert.strictEqual(refused.code, 1, wrong.join(' '))
      assert.strictEqual(kept(profiles.Rust), before)
    }
    const all = await configure('home-ca.pem', 'home.pem', 'home.key', '--address=::1', '--port', '7001')
    assert.strictEqual(all.code, 0)
    assert.strictEqual(kept(profiles.Rust), kept(profiles.TypeScript))
    const disabled = await each((name) => ['disable', '--profile', profiles[name]])
    assert.strictEqual(disabled.out, 'Worker listener disabled. Restart Desktop to apply it.\n')
    assert.deepStrictEqual([kept(profiles.Rust), kept(profiles.TypeScript)], ['null', 'null'])
  })

  it.live('enrolls a worker by its certificate for a project of a workspace that runs, and takes it out', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { profile, projectId, workspaceId } = yield* workspace
        const certificates = workerCertificates(folder('cli-enrolled'))
        yield* Effect.promise(async () => {
          const enroll = (certificate: string, project = projectId) =>
            each(() => ['enroll', '--profile', profile, '--certificate', certificates(certificate), '--project', project])
          assert.include((await enroll('enrolled.pem', id('proj', '9'))).err, 'project is unavailable')
          assert.include((await enroll('home-ca.pem')).err, 'Choose the worker client certificate')
          assert.include((await enroll('nowhere.pem')).err, 'Choose the worker client certificate')
          // The same worker both times.
          const enrolled = await enroll('enrolled.pem')
          assert.strictEqual(enrolled.code, 0)
          const { homeId, workerId } = JSON.parse(enrolled.out) as { homeId: string; workerId: string }
          assert.strictEqual(homeId, workspaceId)
          const revoke = (...more: ReadonlyArray<string>) => each(() => ['revoke', '--profile', profile, '--worker', workerId, ...more])
          assert.strictEqual((await revoke('--project', projectId)).code, 0)
          assert.deepStrictEqual(JSON.parse((await revoke()).out), { workerId, revoked: true })
          assert.strictEqual((await enroll('enrolled.pem')).code, 1)
          assert.strictEqual((await each(() => ['revoke', '--profile', profile, '--worker', id('wrk', '9')])).code, 1)
          assert.strictEqual((await each(() => ['revoke', '--profile', join(profile, 'nowhere'), '--worker', workerId])).code, 1)
        })
      }),
    ),
  )

  it.live('brings a file, or a copy to test, of a task’s from its worker', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { profile, projectId, threadId } = yield* workspace
        yield* Effect.promise(async () => {
          const thread = await threadId()
          const at = folder('cli-copies')
          const out = (name: Name) => join(at, `${name}.log`)
          const into = (name: Name) => join(at, name)
          for (const name of ['TypeScript', 'Rust'] as const) mkdirSync(into(name))
          const ofTask = (of: string) => ['--profile', of, '--thread', thread]
          // No worker has it.
          assert.strictEqual((await each((name) => ['fetch-file', ...ofTask(profile), '--path', 'out.log', '--out', out(name)])).code, 1)
          assert.isFalse(existsSync(out('Rust')))
          const program = (script: string) => ['--', process.execPath, '-e', script]
          const missing = await each((name) => ['test-copy', ...ofTask(profile), '--into', into(name), ...program('')])
          assert.strictEqual(missing.code, 1)

          const { bytes, ...repository } = fromWorker()
          const body = Buffer.from([0, 82, 255, 7])
          const released: Array<unknown> = []
          const standing = await standingIn(profile, ({ tag, payload }) => {
            if (tag === 'ReadWorkerFile') {
              const sha256 = createHash('sha256').update(body).digest('hex')
              const size = payload.relativePath === 'short' ? 3 : body.length
              return { size, sha256, bodyBase64: body.toString('base64') }
            }
            if (tag === 'PrepareWorkerSnapshot') {
              const repositories = [{ name: 'project', folderId: id('ws', '3'), bytes: bytes.length, ...repository }]
              return { ...payload, id: id('snap', '4'), repositories }
            }
            if (tag === 'ReadWorkerSnapshotChunk')
              return { bodyBase64: bytes.subarray(Number(payload.offset)).toString('base64'), nextOffset: bytes.length, done: true }
            if (tag !== 'ReleaseWorkerSnapshot') return undefined
            released.push(payload.id)
            return null
          })
          try {
            const own = (ended: Ended, name: Name): Ended => {
              const named = (text: string) =>
                text
                  .replaceAll(JSON.stringify(out(name)), '"<out>"')
                  .replaceAll(JSON.stringify(into(name)).slice(1, -1), '<into>')
                  .replaceAll(/althar-copy-[0-9A-Za-z]+/g, 'althar-copy-*')
              return { ...ended, out: named(ended.out), err: named(ended.err) }
            }
            const fetch = (path: string) =>
              each((name) => ['fetch-file', ...ofTask(standing.profile), '--path', path, '--out', out(name)], own)
            assert.include((await fetch('short')).err, 'verified size and checksum')
            assert.strictEqual((await fetch('out.log')).code, 0)
            assert.deepStrictEqual(readFileSync(out('Rust')), body)
            assert.include((await fetch('out.log')).err, 'already exists')

            const test = (script: string, ...more: ReadonlyArray<string>) =>
              each((name) => ['test-copy', ...ofTask(standing.profile), '--into', into(name), ...more, ...program(script)], own)
            const reads = "process.stdout.write(require('node:fs').readFileSync('input', 'utf8') + ' é\\n')"
            const tested = await test(`${reads}; console.error(process.argv.length)`, '--folder', id('ws', '3'))
            assert.strictEqual(tested.code, 0)
            assert.include(tested.out, 'worker edit é\n{"path":')
            assert.include((await test('process.exit(7)')).err, 'exited with status 7')
            assert.include((await test('', '--folder', id('ws', '8'))).err, 'not part of the worker copy')
            if (!windows) assert.include((await test("process.kill(process.pid, 'SIGKILL')")).err, 'stopped by SIGKILL')
            const nothing = ['test-copy', ...ofTask(standing.profile), '--project', projectId]
            assert.strictEqual((await each(() => nothing)).code, 2)
            const notThere = (name: Name) => ['test-copy', ...ofTask(standing.profile), '--into', into(name), '--', 'no-such-program']
            assert.strictEqual((await each(notThere, own)).code, 1)
            // Kept, whatever the program came to; and the workspace let go of each.
            assert.strictEqual(readdirSync(into('Rust')).length, readdirSync(into('TypeScript')).length)
            assert.strictEqual(released.length, windows ? 8 : 10)
            if (windows) return
            const stopped = async (name: Name) => {
              const args = ['workers', 'test-copy', ...ofTask(standing.profile), '--into', into(name)]
              const waits = program("console.log('up'); setInterval(() => {}, 1000)")
              return own(await runs(name, [...args, ...waits], [{ after: 'up', signal: 'SIGINT' }]), name)
            }
            const [typescript, inRust] = [await stopped('TypeScript'), await stopped('Rust')]
            assert.deepStrictEqual(inRust, typescript)
            assert.strictEqual(inRust.code, 130)
          } finally {
            standing.close()
          }
        })
      }),
    ),
  )
})
