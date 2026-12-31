import { X509Certificate } from 'node:crypto'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { request } from 'node:https'
import { createServer } from 'node:net'
import { join } from 'node:path'

import { assert, it } from '@effect/vitest'
import { until } from '@althar/testing/effect'
import { newKey } from '@althar/transport-node'
import type { AgentWorkerHello } from '@althar/worker-protocol'
import { ANY_PROJECT } from '@althar/worker-protocol/agent-runs'
import { Effect, Scope } from 'effect'

import { testAgentWorker } from '../../../../worker-protocol/integration/workerAgentClient'
import { SERVER_NAME } from '../../../src/api/workerWorkspace/authority'
import { workerCodeOf, type WorkerGrant } from '../../../src/api/workerWorkspace/codes'
import { workerExecution } from '../../../src/api/workerWorkspace/execution'
import { listenWorkers, openWorkers, WORKER_PORT, type WorkerListener } from '../../../src/api/workerWorkspace/network'
import { workerTestDirectory } from '../../support/workerTestFiles'

/*
 * Adding a worker as the window does it (ADR-103): the workspace, with no worker configuration, opens its worker port when
 * asked, as its own authority; it signs the worker's own key and names it; the worker reaches it by the name its
 * certificate carries, with only the workspace's authority trusted, offering its agents for any project; the projects it
 * works on are the ones picked; and a machine without SSH enrolls itself with a one-time code, once.
 */

const workspaceId = `home_${'1'.repeat(32)}`
const projectId = `proj_${'2'.repeat(32)}`
const journalId = `wjn_${'3'.repeat(32)}`

const hello = (workerId: string): AgentWorkerHello => ({
  $typeName: 'althar.worker.v1.AgentWorkerHello',
  fetchesFromCodeHost: false,
  keepsTaskFolders: false,
  tearsDown: false,
  runsMcpServers: false,
  bringsHome: false,
  sideBySide: false,
  detachedRuns: [],
  // A worker of version 1: each stream a connection of its own.
  connectionId: '',
  moreDetached: false,
  takesNamedRelease: false,
  anyProject: true,
  reportsSignIn: true,
  signedIn: ['codex'],
  release: '0.11.0',
  reserveBeforeTransfer: false,
  keepsHistory: false,
  histories: [],
  updatesOnRequest: false,
  version: 1,
  workerId,
  journalId,
  capabilities: ['codex', 'claude'].map((providerId) => ({
    $typeName: 'althar.worker.v1.AgentWorkerCapability' as const,
    projectId: ANY_PROJECT,
    providerId,
    workspaceSetup: true,
    managedCommands: true,
    managedPreview: true,
    workspaceSets: true,
    helperAgents: true,
    skillFiles: true,
    helperSkillFiles: true,
    helperCheckouts: true,
    fileReads: true,
    workspaceIndex: true,
    fileWrites: false,
    manyCommands: false,
    terminals: false,
    folderFiles: false,
    folderRuns: false,
    refPuts: false,
    keptHelpers: false,
    fileParts: false,
  })),
})

/** A worker with the grant the workspace gave it, reaching the workspace by the name the workspace's certificate carries. */
const workerWith = (root: string, grant: WorkerGrant, key: string) => {
  const folder = join(root, grant.workerId)
  mkdirSync(folder, { mode: 0o700 })
  writeFileSync(join(folder, 'home-ca.pem'), grant.authority)
  writeFileSync(join(folder, 'worker.pem'), grant.certificate)
  writeFileSync(join(folder, 'worker.key'), key, { mode: 0o600 })
  return testAgentWorker(grant.port, (file) => join(folder, file), 'worker', 10_000, grant.serverName)
}

/** What the workspace's enrollment port answers a worker asking with a code, trusting only the authority the code carries. */
const enrollWith = (code: string, publicKey: Buffer) => {
  const read = workerCodeOf(code)
  if (read === undefined) throw new Error('not a code')
  const authority = new X509Certificate(Buffer.from(read.authority, 'base64url')).toString()
  return new Promise<{ status: number; body: Record<string, unknown> }>((resolve, reject) => {
    const asked = request(
      {
        host: '127.0.0.1',
        port: read.port,
        method: 'POST',
        path: '/v1/workers/enroll',
        ca: authority,
        servername: SERVER_NAME,
        headers: { 'content-type': 'application/json' },
      },
      (response) => {
        const chunks: Buffer[] = []
        response.on('data', (chunk: Buffer) => chunks.push(chunk))
        response.on('end', () =>
          resolve({
            status: response.statusCode ?? 0,
            body: JSON.parse(Buffer.concat(chunks).toString('utf8')) as Record<string, unknown>,
          }),
        )
      },
    )
    asked.on('error', reject)
    asked.end(JSON.stringify({ token: read.token, publicKey: publicKey.toString('base64url'), name: 'laptop' }))
  })
}

it.live('opens its worker port when asked, signs a worker’s own key, and takes it for the projects picked', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const root = workerTestDirectory()
      const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
      mkdirSync(paths.profile, { mode: 0o700 })
      let listener: WorkerListener | undefined
      const scope = yield* Effect.scope
      const workspace = workerExecution(
        () => listener?.agentWorkers,
        () => listener,
        () =>
          openWorkers(paths, workspaceId).pipe(
            Effect.tap((opened) => Effect.sync(() => (listener = opened))),
            Scope.provide(scope),
            Effect.mapError((error) => error.message),
          ),
      )
      // Not listening: none, and it says so.
      assert.isNull(workspace.enrolled?.() ?? null)

      // Asked to add one, it opens its port and signs the worker's key, naming it as the person did.
      const worker = newKey()
      const grant = yield* workspace.admin!.add({ publicKey: worker.publicKey, name: 'build-box', ssh: 'root@build-box' })
      assert.strictEqual(grant.workspaceId, workspaceId)
      assert.strictEqual(grant.serverName, SERVER_NAME)
      assert.match(grant.workerId, /^wrk_[a-f0-9]{32}$/u)
      assert.isTrue(grant.addresses.length > 0)
      // A workspace with no relay on gives no names at it.
      assert.isUndefined(grant.relays)
      assert.deepStrictEqual(JSON.parse(readFileSync(join(paths.profile, 'workers.json'), 'utf8')), { version: 2, port: grant.port })
      const signed = new X509Certificate(grant.certificate)
      assert.isTrue(signed.checkIssued(new X509Certificate(grant.authority)))
      assert.strictEqual(signed.subject, `CN=${grant.workerId}`)
      // The same key again, as a setup picked up again: the same worker.
      assert.strictEqual(
        (yield* workspace.admin!.add({ publicKey: worker.publicKey, name: 'build-box', ssh: null })).workerId,
        grant.workerId,
      )

      // It reaches the workspace by the workspace's name, trusting only its authority, offering its agents for any project.
      const connected = workerWith(root, grant, worker.key)
      yield* Effect.addFinalizer(() => Effect.sync(() => connected.close()))
      assert.strictEqual((yield* Effect.promise(() => connected.hello(hello(grant.workerId))))?.case, 'hello')
      assert.deepInclude(workspace.enrolled?.()?.[0], {
        workerId: grant.workerId,
        name: 'build-box',
        ssh: 'root@build-box',
        connected: true,
        signedIn: ['codex'],
        release: '0.11.0',
        anyProject: true,
        projectIds: [],
      })
      workspace.wantAgents?.(['codex', 'claude', 'codex', 'not an agent'])
      // Signed in on it later, even while it runs a task: its next heartbeat says so.
      connected.send({
        case: 'heartbeat',
        value: {
          $typeName: 'althar.worker.v1.AgentWorkerHeartbeat',
          wantedAgents: [],
          relayNames: [],
          homeAddresses: [],
          wantedServerPrograms: [],
          sequence: 1,
          reportsSignIn: true,
          signedIn: ['codex', 'claude'],
        },
      })
      yield* until(
        Effect.sync(() => workspace.enrolled?.()?.[0]?.signedIn),
        (signedIn) => signedIn?.length === 2,
      )
      const firstInventory = yield* Effect.promise(connected.read)
      assert.deepStrictEqual(firstInventory?.case === 'heartbeat' ? firstInventory.value.wantedAgents : null, ['codex', 'claude'])
      workspace.wantAgents?.(['codex', 'claude', 'opencode'])
      connected.send({
        case: 'heartbeat',
        value: {
          $typeName: 'althar.worker.v1.AgentWorkerHeartbeat',
          wantedAgents: [],
          relayNames: [],
          homeAddresses: [],
          wantedServerPrograms: [],
          sequence: 2,
          reportsSignIn: false,
          signedIn: [],
        },
      })
      const nextInventory = yield* Effect.promise(connected.read)
      assert.deepStrictEqual(nextInventory?.case === 'heartbeat' ? nextInventory.value.wantedAgents : null, ['codex', 'claude', 'opencode'])
      // No project picked: it takes no work. Picked, it takes that project's, by its name.
      assert.deepStrictEqual(workspace.list(projectId), [])
      yield* workspace.admin!.assign(grant.workerId, [projectId])
      assert.deepInclude(workspace.list(projectId)[0], { workerId: grant.workerId, name: 'build-box', providers: ['codex', 'claude'] })
      assert.deepStrictEqual(workspace.list(`proj_${'5'.repeat(32)}`), [])
      yield* workspace.admin!.assign(grant.workerId, [])
      assert.deepStrictEqual(workspace.list(projectId), [])
      assert.strictEqual(
        yield* Effect.flip(workspace.admin!.assign(grant.workerId, ['not-a-project'])),
        'Choose projects of this workspace',
      )

      // Removed, then added again by the person, with the key it kept: a new worker; the removed one stays out.
      yield* workspace.revoke!(grant.workerId)
      const again = yield* workspace.admin!.add({ publicKey: worker.publicKey, name: 'build-box', ssh: 'root@build-box' })
      assert.notStrictEqual(again.workerId, grant.workerId)
      assert.deepStrictEqual(
        workspace.enrolled?.()?.map((one) => one.workerId),
        [again.workerId],
      )
    }),
  ),
)

it.live('tells its workers its names for them at Althar’s relay with each heartbeat, from when its port opens, and none without', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const root = workerTestDirectory()
      const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
      mkdirSync(paths.profile, { mode: 0o700 })
      let listener: WorkerListener | undefined
      const scope = yield* Effect.scope
      const workspace = workerExecution(
        () => listener?.agentWorkers,
        () => listener,
        () =>
          openWorkers(paths, workspaceId).pipe(
            Effect.tap((opened) => Effect.sync(() => (listener = opened))),
            Scope.provide(scope),
            Effect.mapError((error) => error.message),
          ),
      )
      // Its relay's door opened before its worker port: the port is given its names as it opens.
      const hex = workspaceId.slice('home_'.length)
      workspace.relayNames?.([`h-${hex}.eu.althar-relay.net`, `h-${hex}.na.althar-relay.net`])
      const worker = newKey()
      const grant = yield* workspace.admin!.add({ publicKey: worker.publicKey, name: 'laptop', ssh: null })
      // Its grant says them too, its workers' door's, so a worker set up away from the workspace's network reaches it first time.
      assert.deepStrictEqual(grant.relays, [`w-${hex}.eu.althar-relay.net`, `w-${hex}.na.althar-relay.net`])
      const connected = workerWith(root, grant, worker.key)
      yield* Effect.addFinalizer(() => Effect.sync(() => connected.close()))
      assert.strictEqual((yield* Effect.promise(() => connected.hello(hello(grant.workerId))))?.case, 'hello')
      const heartbeat = (sequence: number) =>
        Effect.promise(async () => {
          connected.send({
            case: 'heartbeat',
            value: {
              $typeName: 'althar.worker.v1.AgentWorkerHeartbeat',
              wantedAgents: [],
              relayNames: [],
              homeAddresses: [],
              wantedServerPrograms: [],
              sequence,
              reportsSignIn: false,
              signedIn: [],
            },
          })
          const reply = await connected.read()
          return reply?.case === 'heartbeat' ? reply.value.relayNames : null
        })

      // Its API's names at the relay, one for each region, in order: its workers hear their own door's, `w-` for `h-`.
      assert.deepStrictEqual(yield* heartbeat(1), [`w-${hex}.eu.althar-relay.net`, `w-${hex}.na.althar-relay.net`])
      assert.deepStrictEqual(yield* heartbeat(2), [`w-${hex}.eu.althar-relay.net`, `w-${hex}.na.althar-relay.net`])
      // Its relay closed: none.
      workspace.relayNames?.([])
      assert.deepStrictEqual(yield* heartbeat(3), [])
      // Open again in one region: that one.
      workspace.relayNames?.([`h-${hex}.na.althar-relay.net`])
      assert.deepStrictEqual(yield* heartbeat(4), [`w-${hex}.na.althar-relay.net`])
    }),
  ),
)

it.live('enrolls nothing for a key that isn’t one', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const root = workerTestDirectory()
      const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
      mkdirSync(paths.profile, { mode: 0o700 })
      const listener = yield* openWorkers(paths, workspaceId)
      assert.throws(() => listener.managed!.enroll({ publicKey: Buffer.from('no key'), name: 'box', ssh: null }))
      // Else it would be listed for good, with nothing to connect as it.
      assert.deepStrictEqual(listener.workers(), [])
    }),
  ),
)

it.live('enrolls a machine without SSH with a one-time code, once, and again for a lost reply', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const root = workerTestDirectory()
      const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
      mkdirSync(paths.profile, { mode: 0o700 })
      const listener = yield* openWorkers(paths, workspaceId)
      const managed = listener.managed!
      const { code, expiresAt } = yield* Effect.promise(() => managed.code('laptop'))
      assert.isTrue(code.startsWith('althar-worker1.'))
      assert.isTrue(expiresAt > Date.now())
      const read = workerCodeOf(code)!
      assert.strictEqual(read.workspaceId, workspaceId)

      const worker = newKey()
      const first = yield* Effect.promise(() => enrollWith(code, worker.publicKey))
      assert.strictEqual(first.status, 200)
      // The workspace's id under the key a host of any release reads a grant by.
      assert.strictEqual(first.body.homeId, workspaceId)
      assert.notProperty(first.body, 'workspaceId')
      assert.strictEqual(first.body.port, listener.port)
      const workerId = first.body.workerId as string
      assert.deepInclude(listener.workers()[0], { workerId, name: 'laptop' })
      // The same worker asking again gets the same; another can't use it.
      const again = yield* Effect.promise(() => enrollWith(code, worker.publicKey))
      assert.strictEqual(again.body.workerId, workerId)
      const other = yield* Effect.promise(() => enrollWith(code, newKey().publicKey))
      assert.strictEqual(other.status, 403)
      assert.strictEqual(other.body.message, 'This code was used by another worker.')
      assert.isUndefined(workerCodeOf('althar-pairing1.abc'))
    }),
  ),
)

it.live('says it adds workers itself only where it is their authority, or takes none yet', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const root = workerTestDirectory()
      const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
      mkdirSync(paths.profile, { mode: 0o700 })
      let listener: WorkerListener | undefined
      const scope = yield* Effect.scope
      const workspace = workerExecution(
        () => listener?.agentWorkers,
        () => listener,
        () =>
          openWorkers(paths, workspaceId).pipe(
            Effect.tap((opened) => Effect.sync(() => (listener = opened))),
            Scope.provide(scope),
            Effect.mapError((error) => error.message),
          ),
      )
      assert.isTrue(workspace.adds?.())
      yield* workspace.admin!.code('laptop')
      assert.isTrue(workspace.adds?.())
      // An operator's own listener: it enrolls by command, and says so.
      const { managed: _managed, ...operators } = listener!
      listener = operators
      assert.isFalse(workspace.adds?.())
      assert.strictEqual(
        yield* Effect.flip(workspace.admin!.code('laptop')),
        'This workspace takes workers by its operator’s certificates.',
      )
    }),
  ),
)

it.live('takes another port where its own is taken, and keeps it for next time', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const root = workerTestDirectory()
      const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
      mkdirSync(paths.profile, { mode: 0o700 })
      // Its own port held by something else, where nothing holds it already.
      const holder = createServer()
      yield* Effect.promise(
        () => new Promise<void>((resolve) => holder.once('error', () => resolve()).listen(WORKER_PORT, () => resolve())),
      )
      yield* Effect.addFinalizer(() => Effect.sync(() => holder.close()))
      const listener = yield* openWorkers(paths, workspaceId)
      assert.notStrictEqual(listener.port, WORKER_PORT)
      assert.deepStrictEqual(JSON.parse(readFileSync(join(paths.profile, 'workers.json'), 'utf8')), { version: 2, port: listener.port })
    }),
  ),
)

it.live('listens on another port, for this run, where its kept port is taken at a later start', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const root = workerTestDirectory()
      const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
      mkdirSync(paths.profile, { mode: 0o700 })
      const first = yield* Effect.scoped(Effect.map(openWorkers(paths, workspaceId), (listener) => listener.port))
      const holder = createServer()
      yield* Effect.promise(() => new Promise<void>((resolve) => holder.once('error', () => resolve()).listen(first, () => resolve())))
      yield* Effect.addFinalizer(() => Effect.sync(() => holder.close()))
      const later = yield* listenWorkers(paths, workspaceId)
      assert.isDefined(later)
      assert.notStrictEqual(later?.port, first)
      assert.deepStrictEqual(JSON.parse(readFileSync(join(paths.profile, 'workers.json'), 'utf8')), { version: 2, port: first })
    }),
  ),
)
