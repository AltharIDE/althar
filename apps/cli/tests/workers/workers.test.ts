import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { Agents, Secrets } from '@althar/runtime'
import { startHost } from '@althar/runtime/host'
import { openWorkerStore } from '@althar/runtime/workerWorkspace'
import { removeTreeSync } from '@althar/testing'
import { assert, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'

import { workerCertificates } from '../../../../packages/worker-protocol/integration/workerCertificates'
import { attachedClient } from '../../src/attachment/attachment'
import { runWorkers, saveFetchedFile } from '../../src/workers/workers'

it.live('configures a local worker listener and grants a certificate access to a project on its running workspace', () =>
  Effect.gen(function* () {
    const root = mkdtempSync(join(tmpdir(), 'althar-cli-worker-'))
    yield* Effect.addFinalizer(() => Effect.sync(() => removeTreeSync(root)))
    const defaults = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
    mkdirSync(defaults.profile, { mode: 0o700 })
    const certificates = workerCertificates(root)
    const run = (...args: string[]) => runWorkers(args, defaults)
    assert.throws(() => run('unknown'))
    assert.throws(() => run('disable', '--worker', 'unused'), /unavailable/)
    assert.throws(() => run('enroll'), /Give --certificate a value/)
    const fetch = [
      'fetch-file',
      '--project',
      'proj_' + '1'.repeat(32),
      '--task',
      'task_' + '2'.repeat(32),
      '--path',
      'out.log',
      '--out',
      join(root, 'out.log'),
    ]
    assert.throws(() => run(...fetch, '--ssh', 'my-vps'), /requires --workspace/)
    // A script from before 0.13: its --workspace was a task's folder, which is --folder now.
    assert.throws(
      () => run(...fetch, '--ssh', 'my-vps', '--workspace', `ws_${'3'.repeat(32)}`),
      /A ws_ id is a task’s folder: give it with --folder\./,
    )
    assert.throws(() => run(...fetch, '--profile', defaults.profile, '--ssh', 'my-vps'), /exactly one/)
    assert.throws(() => run(...fetch, '--remote-profile', '/tmp/profile'), /require --ssh/)
    assert.throws(() => run(...fetch, '--thread', 'thr_' + '2'.repeat(32)), /thread ID on its own/)
    assert.throws(() => run('test-copy', '--thread', 'thr_' + '2'.repeat(32), '--into', root), /local test program after --/)
    for (const port of ['zero', '0', '65536']) assert.throws(() => run('configure', '--port', port), /Choose a port/)
    assert.include(
      yield* run(
        'configure',
        '--ca',
        certificates('home-ca.pem'),
        '--certificate',
        certificates('home.pem'),
        '--key',
        certificates('home.key'),
      ),
      'Worker listener configured',
    )
    const settings = JSON.parse(readFileSync(join(defaults.profile, 'workers.json'), 'utf8')) as { address: string; port: number }
    assert.strictEqual(settings.address, '127.0.0.1')
    assert.strictEqual(settings.port, 6770)

    const repository = join(root, 'repository')
    execFileSync('git', ['init', '--quiet', '-b', 'main', repository])
    execFileSync('git', [
      '-C',
      repository,
      '-c',
      'user.name=Test',
      '-c',
      'user.email=test@althar.test',
      'commit',
      '--allow-empty',
      '-qm',
      'Base',
    ])
    const host = yield* startHost({
      database: join(defaults.profile, 'althar.sqlite'),
      worktreeRoot: defaults.worktrees,
      accountsRoot: join(root, 'accounts'),
      agents: Layer.succeed(Agents, Agents.from([])),
      secrets: Secrets.memory(),
      appVersion: 'test',
      deviceName: 'fixture',
    })
    const project = yield* host.openProject(repository)
    const endpoint = yield* host.listenLocal(defaults.profile)
    const { api } = yield* attachedClient({ kind: 'local', profile: defaults.profile, workspaceId: endpoint.workspaceId })
    const task = yield* api.CreateTask({
      commandId: `cmd_${'8'.repeat(32)}`,
      projectId: project.projectId,
      title: 'A task without a worker',
    })
    const out = join(root, 'unavailable.log')
    const thread = ['--thread', task.threadId] as const
    const byId = ['--project', project.projectId, '--task', task.id] as const
    const byWorkspace = ['--folder', `ws_${'3'.repeat(32)}`] as const
    for (const selector of [thread, [...byId, ...byWorkspace]]) {
      const missing = yield* Effect.flip(run('fetch-file', ...selector, '--path', 'out.log', '--out', out))
      assert.propertyVal(missing, 'reason', 'NotFound')
      assert.isFalse(existsSync(out))
    }
    const into = join(root, 'unavailable-copy')
    const missingCopy = yield* Effect.flip(run('test-copy', ...thread, '--into', into, '--', process.execPath, '-e', 'process.exit(71)'))
    assert.propertyVal(missingCopy, 'reason', 'NotFound')
    assert.isFalse(existsSync(into))
    const enroll = (projectId: string) => run('enroll', '--certificate', certificates('enrolled.pem'), '--project', projectId)
    assert.include((yield* Effect.flip(enroll('proj_' + '9'.repeat(32)))).message, 'project is unavailable')
    // Printed by the key every release printed it by, as althar-host's own output.
    const enrollment = JSON.parse(yield* enroll(project.projectId)) as { homeId: string; workerId: string; projectId: string }
    assert.strictEqual(enrollment.homeId, endpoint.workspaceId)
    assert.strictEqual(enrollment.projectId, project.projectId)
    assert.strictEqual(yield* enroll(project.projectId), JSON.stringify(enrollment))
    const ledger = yield* Effect.acquireRelease(
      Effect.promise(() => openWorkerStore(defaults.profile, endpoint.workspaceId, Date.now)),
      (ledger) => Effect.sync(() => ledger.close()),
    )
    assert.isTrue(ledger.agents.permits(enrollment.workerId, project.projectId))
    assert.deepStrictEqual(JSON.parse(yield* run('revoke', '--worker', enrollment.workerId, '--project', project.projectId)), {
      workerId: enrollment.workerId,
      projectId: project.projectId,
      revoked: true,
    })
    assert.isFalse(ledger.agents.permits(enrollment.workerId, project.projectId))
    assert.strictEqual(yield* enroll(project.projectId), JSON.stringify(enrollment))
    assert.deepStrictEqual(JSON.parse(yield* run('revoke', '--worker', enrollment.workerId)), {
      workerId: enrollment.workerId,
      revoked: true,
    })
    assert.isFalse(ledger.agents.permits(enrollment.workerId, project.projectId))
    assert.include(yield* run('disable'), 'Worker listener disabled')
    assert.strictEqual(JSON.parse(readFileSync(join(defaults.profile, 'workers.json'), 'utf8')), null)
  }),
)

it.live('saves only verified worker files and leaves an existing local file alone', () =>
  Effect.gen(function* () {
    const root = mkdtempSync(join(tmpdir(), 'althar-cli-worker-file-'))
    yield* Effect.addFinalizer(() => Effect.sync(() => removeTreeSync(root)))
    const path = join(root, 'result.bin')
    const payload = Buffer.from([0, 82, 255, 7])
    const sha256 = createHash('sha256').update(payload).digest('hex')
    const file = { sha256, size: payload.length, bodyBase64: payload.toString('base64') }
    for (const mismatch of [{ size: 3 }, { sha256: '0'.repeat(64) }, { bodyBase64: file.bodyBase64.replace(/=+$/, '') }]) {
      const invalid = yield* Effect.flip(Effect.tryPromise(() => saveFetchedFile(path, { ...file, ...mismatch })))
      assert.include(String(invalid.cause), 'verified size and checksum')
      assert.isFalse(existsSync(path))
      assert.deepStrictEqual(readdirSync(root), [])
    }
    const saved = yield* Effect.promise(() => saveFetchedFile(path, file))
    assert.deepStrictEqual(JSON.parse(saved), { path, bytes: file.size, sha256 })
    const exists = yield* Effect.flip(Effect.tryPromise(() => saveFetchedFile(path, file)))
    assert.include(String(exists.cause), 'already exists')
    assert.deepStrictEqual(readFileSync(path), payload)
    assert.deepStrictEqual(readdirSync(root), ['result.bin'])
  }),
)
