import { deepEqual, equal, match, ok, rejects } from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { connect as connectTcp, createServer as createTcpServer, type Socket } from 'node:net'
import type { AddressInfo } from 'node:net'
import { homedir, tmpdir } from 'node:os'
import { join } from 'node:path'
import { test, type TestContext } from 'node:test'
import { fileURLToPath } from 'node:url'
import { setInterval, setTimeout as delay } from 'node:timers/promises'
import { createHash, randomBytes, X509Certificate } from 'node:crypto'
import { create, fromBinary, toBinary } from '@bufbuild/protobuf'
import { Client, credentials, status } from '@grpc/grpc-js'
import {
  isWorkerBusy,
  makeAgentWorkerPool,
  readBytes,
  runAgentMethod,
  sizeOfBytes,
  type AgentRunAssignment,
  type WorkerBytes,
} from '../src/agentRuns/agentRuns.ts'
import { agentToolsMethod } from '../src/agentRuns/agentTools.ts'
import { agentPreviewMethod } from '../src/agentRuns/agentPreviews.ts'
import { bindWorkerHandshake, workerCertificateFingerprint } from '../src/grpc/grpc.ts'
import {
  AgentHomeFrameSchema,
  AgentFileListingSchema,
  AgentFileResultSchema,
  AgentRefsResultSchema,
  AgentFileChunkSchema,
  AgentWorkerCapacitySchema,
  AgentWorkerHeartbeatSchema,
  AgentPreviewRequestSchema,
  AgentPreviewResponseSchema,
  AgentRunExitSchema,
  AgentRunOutcome,
  AgentSkillFilesSchema,
  AgentSnapshotResultSchema,
  AgentRunBytesSchema,
  AgentWorkerFrameSchema,
  AgentWorkspaceSetupResultSchema,
  type AgentPreviewRequest,
  type AgentWorkerFrame,
} from '../src/index.ts'
import {
  AgentToolsRequestSchema,
  AgentToolsResponseSchema,
  type AgentFileRef,
  type AgentToolsRequest,
} from '../src/gen/althar/worker/v1/control_pb.ts'
import { workerCertificates } from './workerCertificates.ts'

const workspaceId = 'home_' + '1'.repeat(32)
const workerId = 'wrk_' + '2'.repeat(32)
const projectId = 'proj_' + '3'.repeat(32)
const folderId = 'ws_' + '4'.repeat(32)
const journalId = 'wjn_' + '5'.repeat(32)
const providerId = 'codex'
const placement = { projectId, folderId, providerId }
/** A task's folder with no agent of its own, as a worker of version 2 runs every task: its agents run beside it, as helpers. */
const folderOnly = { ...placement, providerId: '' }

const fixture = async (
  t: TestContext,
  id = workspaceId,
  {
    removed = false,
    many = false,
    takesKeptRuns = false,
    /** The workspace's own release, which it asks its workers to update to: none where a test asks no update. */
    release = undefined as string | undefined,
  } = {},
) => {
  const root = mkdtempSync(join(tmpdir(), 'althar-agent-worker-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const path = workerCertificates(root, true)
  const read = (name: string) => readFileSync(path(name))
  const fingerprint = workerCertificateFingerprint(new X509Certificate(read('enrolled.pem')).raw)
  // Removed by the person: not enrolled, and told so when it connects.
  const enrolled = new Map(removed ? [] : [[fingerprint, workerId]])
  const outstanding = new Map<string, AgentRunAssignment>()
  /** A workspace's ledger as it keeps runs side by side: each by its own id, one at a time in each folder. */
  const runs = new Map<string, AgentRunAssignment & { readonly workerId: string }>()
  const withdrawn = new Set<string>()
  const journals = new Map<string, string>()
  let granted = true
  const sideBySide = {
    permits: (id: string, project: string) => granted && id === workerId && project === projectId,
    permitsRun: (id: string, runId: string) => granted && runs.get(runId)?.workerId === id && !withdrawn.has(runId),
    bind: (id: string, bound: string) => {
      if (!journals.has(id)) journals.set(id, bound)
      return journals.get(id) === bound
    },
    outstanding: (id: string) => [...runs.values()].filter((one) => one.workerId === id),
    begin: (id: string, run: AgentRunAssignment) => {
      if ([...runs.values()].some((one) => one.folderId === run.folderId)) return false
      runs.set(run.runId, { ...run, workerId: id })
      return true
    },
    finish: (id: string, result: { readonly runId: string }) => runs.get(result.runId)?.workerId === id && runs.delete(result.runId),
  }
  const pool = makeAgentWorkerPool(
    many
      ? sideBySide
      : {
          permits: (id, project) => granted && id === workerId && project === projectId,
          permitsRun: (id, runId) => granted && outstanding.get(id)?.runId === runId && !withdrawn.has(runId),
          bind: (id, bound) => {
            if (!journals.has(id)) journals.set(id, bound)
            return journals.get(id) === bound
          },
          outstanding: (id) => {
            const one = outstanding.get(id)
            return one === undefined ? [] : [one]
          },
          begin: (id, run) => {
            if (outstanding.has(id) || [...outstanding.values()].some((current) => current.folderId === run.folderId)) return false
            outstanding.set(id, run)
            return true
          },
          finish: (id, result) => outstanding.get(id)?.runId === result.runId && outstanding.delete(id),
        },
    undefined,
    { takesKeptRuns, ...(release === undefined ? {} : { release }) },
  )
  const home = await bindWorkerHandshake('127.0.0.1:0', {
    workspaceId: id,
    certificateAuthorityPem: read('home-ca.pem'),
    certificatePem: read('home.pem'),
    privateKeyPem: read('home.key'),
    workerForCertificate: (value) => enrolled.get(value),
    workerRemoved: (value) => removed && value === fingerprint,
    agentWorkers: pool,
  })
  t.after(home.close)

  const connect = (name = 'enrolled') => {
    const tls = credentials.createSsl(read('home-ca.pem'), read(name + '.key'), read(name + '.pem'))
    const client = new Client('localhost:' + home.port, tls)
    t.after(() => client.close())
    const { path, requestSerialize, responseDeserialize } = runAgentMethod
    const call = client.makeBidiStreamRequest(path, requestSerialize, responseDeserialize, { deadline: Date.now() + 12_000 })
    const received = call[Symbol.asyncIterator]()
    return {
      call,
      send: (payload: AgentWorkerFrame['payload']) =>
        call.write(Buffer.from(toBinary(AgentWorkerFrameSchema, create(AgentWorkerFrameSchema, { payload })))),
      read: async () => {
        const next = await received.next()
        return next.done === true ? undefined : fromBinary(AgentHomeFrameSchema, next.value).payload
      },
      tools: () => {
        const { path, requestSerialize, responseDeserialize } = agentToolsMethod
        const tools = client.makeBidiStreamRequest(path, requestSerialize, responseDeserialize, { deadline: Date.now() + 12_000 })
        const frames = tools[Symbol.asyncIterator]()
        return {
          send: (payload: AgentToolsRequest['payload']) =>
            tools.write(Buffer.from(toBinary(AgentToolsRequestSchema, create(AgentToolsRequestSchema, { payload })))),
          read: async () => {
            const next = await frames.next()
            return next.done === true ? undefined : fromBinary(AgentToolsResponseSchema, next.value).data
          },
        }
      },
      preview: () => {
        const { path, requestSerialize, responseDeserialize } = agentPreviewMethod
        const call = client.makeBidiStreamRequest(path, requestSerialize, responseDeserialize, { deadline: Date.now() + 12_000 })
        const frames = call[Symbol.asyncIterator]()
        return {
          call,
          send: (payload: AgentPreviewRequest['payload']) =>
            call.write(Buffer.from(toBinary(AgentPreviewRequestSchema, create(AgentPreviewRequestSchema, { payload })))),
          read: async () => {
            const next = await frames.next()
            return next.done === true ? undefined : fromBinary(AgentPreviewResponseSchema, next.value).data
          },
        }
      },
    }
  }
  return {
    pool,
    connect,
    runs,
    home,
    root,
    path,
    revoke: () => enrolled.delete(fingerprint),
    /** Enrolled again, as before it was revoked. */
    restore: () => enrolled.set(fingerprint, workerId),
    unassign: () => {
      const run = outstanding.get(workerId)
      if (run !== undefined) withdrawn.add(run.runId)
      granted = false
    },
    reassign: () => {
      granted = true
    },
  }
}

const hello = (
  id = workerId,
  journal = journalId,
  managedCommands = false,
  helperSkillFiles = false,
  fileReads = false,
  workspaceIndex = false,
  fileWrites = false,
  /** What a newer release says of itself besides. */
  newer: {
    readonly sideBySide?: boolean
    readonly detachedRuns?: ReadonlyArray<string>
    readonly manyCommands?: boolean
    readonly terminals?: boolean
    readonly folderFiles?: boolean
    readonly folderRuns?: boolean
    readonly moreDetached?: boolean
    readonly refPuts?: boolean
    readonly bringsHome?: boolean
  } = {},
): AgentWorkerFrame['payload'] => ({
  case: 'hello',
  value: {
    $typeName: 'althar.worker.v1.AgentWorkerHello',
    sideBySide: newer.sideBySide === true,
    bringsHome: newer.bringsHome === true,
    detachedRuns: [...(newer.detachedRuns ?? [])],
    moreDetached: newer.moreDetached === true,
    anyProject: false,
    reportsSignIn: false,
    signedIn: [],
    release: '',
    reserveBeforeTransfer: false,
    updatesOnRequest: false,
    takesNamedRelease: false,
    keepsHistory: false,
    histories: [],
    workerId: id,
    // A worker of version 1, whose each stream is a connection of its own, its run's lease renewed with each heartbeat:
    // the native tests below are of version 2.
    version: 1,
    connectionId: '',
    fetchesFromCodeHost: false,
    keepsTaskFolders: false,
    tearsDown: false,
    runsMcpServers: false,
    journalId: journal,
    capabilities: [
      {
        $typeName: 'althar.worker.v1.AgentWorkerCapability',
        projectId,
        providerId,
        workspaceSetup: false,
        managedCommands,
        managedPreview: managedCommands,
        workspaceSets: false,
        helperAgents: managedCommands,
        skillFiles: false,
        helperSkillFiles,
        helperCheckouts: helperSkillFiles,
        fileReads,
        workspaceIndex,
        fileWrites,
        manyCommands: newer.manyCommands === true,
        terminals: newer.terminals === true,
        folderFiles: newer.folderFiles === true,
        folderRuns: newer.folderRuns === true,
        refPuts: newer.refPuts === true,
        keptHelpers: false,
        fileParts: false,
      },
    ],
  },
})

void test('the enrolled stream owns one project-scoped agent run and confirms stop', { timeout: 15_000 }, async (t) => {
  const { pool, connect } = await fixture(t)
  const worker = connect()
  worker.send(hello())
  const greeting = await worker.read()
  equal(greeting?.case, 'hello')
  await rejects(pool.start(workerId, placement, { setup: { directory: '', commands: ['true'] } }), /update this worker/i)
  await rejects(
    pool.start(workerId, placement, { skills: [{ path: 'skill.md', data: Buffer.from('Selected'), executable: false }] }),
    /update this worker/i,
  )
  deepEqual(
    pool.list(projectId).map(({ workerId, busy }) => ({ workerId, busy })),
    [{ workerId, busy: false }],
  )
  deepEqual(pool.list('proj_' + '9'.repeat(32)), [])
  await rejects(pool.start(workerId, { ...placement, providerId: 'other' }), /isn’t available on the worker/)

  const pending = pool.start(workerId, placement)
  // A second start is turned away as one to wait for, not as a failure.
  const refused: unknown = await pool.start(workerId, placement).catch((error: unknown) => error)
  ok(isWorkerBusy(refused))
  match(String(refused), /already running/)
  const start = await worker.read()
  ok(start?.case === 'start')
  const { runId } = start.value
  equal(start.value.workspaceId, folderId)
  worker.send({
    case: 'ready',
    value: {
      $typeName: 'althar.worker.v1.AgentRunReady',
      runId,
      workspacePath: '/private/worker/workspace',
      toolsPort: 0,
      skillsPath: '',
      mcpCommands: [],
      helpers: [],
      moreHelpers: false,
      kept: false,
      setAside: [],
    },
  })
  const agent = await pending
  equal(agent.workspacePath, '/private/worker/workspace')
  await rejects(agent.readPatch('a'.repeat(40), 'b'.repeat(40), undefined, true), /update this worker to copy its staged files/i)
  await rejects(
    agent.startCommand({ id: 'proc_' + '6'.repeat(32), directory: '', command: 'true', output: () => undefined }),
    /update this worker/i,
  )
  const input = Buffer.alloc(6000, 65)
  await agent.write(input)
  const chunks = []
  for (const _ of [1, 2, 3]) {
    const frame = await worker.read()
    ok(frame?.case === 'input')
    equal(frame.value.runId, runId)
    chunks.push(frame.value.data)
  }
  deepEqual(Buffer.concat(chunks), input)
  const output = once(agent.output, 'data')
  worker.send({ case: 'output', value: { $typeName: 'althar.worker.v1.AgentRunBytes', runId, data: Buffer.from('agent output') } })
  deepEqual(await output, [Buffer.from('agent output')])

  const stopping = agent.stop()
  const stop = await worker.read()
  ok(stop?.case === 'stop')
  equal(stop.value.runId, runId)
  worker.send({
    case: 'exit',
    value: { $typeName: 'althar.worker.v1.AgentRunExit', problem: '', workerBusy: false, runId, outcome: AgentRunOutcome.STOPPED },
  })
  equal((await stopping).outcome, AgentRunOutcome.STOPPED)
  equal(await worker.read(), undefined)
  deepEqual(pool.list(projectId), [])
})

void test('stops a run no lead holds any more, and frees the slot once the worker confirms it', { timeout: 15_000 }, async (t) => {
  const { pool, connect } = await fixture(t)
  const worker = connect()
  worker.send(hello())
  equal((await worker.read())?.case, 'hello')
  equal(pool.stopRun(workerId), false)
  const pending = pool.start(workerId, placement)
  const start = await worker.read()
  ok(start?.case === 'start')
  const { runId } = start.value
  worker.send({
    case: 'ready',
    value: {
      $typeName: 'althar.worker.v1.AgentRunReady',
      runId,
      workspacePath: '/private/worker/workspace',
      toolsPort: 0,
      skillsPath: '',
      mcpCommands: [],
      helpers: [],
      moreHelpers: false,
      kept: false,
      setAside: [],
    },
  })
  const agent = await pending
  deepEqual(
    pool.list(projectId).map(({ busy }) => busy),
    [true],
  )
  // The workspace has no use for it any more: the worker is asked to stop it, and the slot frees once it says it has.
  ok(pool.stopRun(workerId))
  const stop = await worker.read()
  ok(stop?.case === 'stop')
  equal(stop.value.runId, runId)
  worker.send({
    case: 'exit',
    value: { $typeName: 'althar.worker.v1.AgentRunExit', problem: '', workerBusy: false, runId, outcome: AgentRunOutcome.STOPPED },
  })
  equal((await agent.exit).outcome, AgentRunOutcome.STOPPED)
  equal(await worker.read(), undefined)
  deepEqual(pool.list(projectId), [])
})

void test('confirms agent stop while provider output is backpressured', { timeout: 12_000 }, async (t) => {
  const { pool, connect } = await fixture(t)
  const worker = connect()
  worker.send(hello())
  equal((await worker.read())?.case, 'hello')
  const opening = pool.start(workerId, placement)
  const start = await worker.read()
  ok(start?.case === 'start')
  const { runId } = start.value
  worker.send({
    case: 'ready',
    value: {
      $typeName: 'althar.worker.v1.AgentRunReady',
      runId,
      workspacePath: '/private/worker/workspace',
      toolsPort: 0,
      skillsPath: '',
      mcpCommands: [],
      helpers: [],
      moreHelpers: false,
      kept: false,
      setAside: [],
    },
  })
  const agent = await opening
  for (let chunk = 0; chunk < 128; chunk++) {
    worker.send({ case: 'output', value: create(AgentRunBytesSchema, { runId, data: Buffer.alloc(2048) }) })
  }
  for (let check = 0; !agent.output.writableNeedDrain && check < 100; check++) await delay(10)
  ok(agent.output.writableNeedDrain)

  const stopping = agent.stop()
  equal((await worker.read())?.case, 'stop')
  worker.send({ case: 'exit', value: create(AgentRunExitSchema, { runId, outcome: AgentRunOutcome.STOPPED }) })
  equal((await stopping).outcome, AgentRunOutcome.STOPPED)
})

void test('receives only verified files for the exact active checkout', { timeout: 15_000 }, async (t) => {
  const { pool, connect } = await fixture(t)
  const worker = connect()
  worker.send(hello(workerId, journalId, false, false, true))
  equal((await worker.read())?.case, 'hello')
  const pending = pool.start(workerId, placement)
  const start = await worker.read()
  ok(start?.case === 'start')
  const runId = start.value.runId
  worker.send({
    case: 'ready',
    value: {
      $typeName: 'althar.worker.v1.AgentRunReady',
      runId,
      workspacePath: '/private/worker/workspace',
      toolsPort: 0,
      skillsPath: '',
      mcpCommands: [],
      helpers: [],
      moreHelpers: false,
      kept: false,
      setAside: [],
    },
  })
  const agent = await pending
  ok(agent.readFile !== undefined)
  await rejects(agent.readFile('../outside'), /unavailable/)
  await rejects(agent.readFile('reports/output.bin', folderId), /does not own/)
  const downloading = agent.readFile('reports/output.bin')
  await rejects(agent.readFile('reports/busy.bin'), /unavailable/)
  const read = await worker.read()
  ok(read?.case === 'fileRequest' && read.value.file !== undefined)
  deepEqual([read.value.relativePath, read.value.file.runId, read.value.workspaceId], ['reports/output.bin', runId, ''])
  const bytes = Buffer.from([4, 7, 3, 2])
  const sha256 = createHash('sha256').update(bytes).digest()
  worker.send({ case: 'fileResult', value: create(AgentFileResultSchema, { file: read.value.file, size: bytes.length, sha256 }) })
  for (const data of [bytes.subarray(0, 2), bytes.subarray(2)])
    worker.send({ case: 'fileChunk', value: create(AgentFileChunkSchema, { file: read.value.file, data }) })
  const file = await downloading
  deepEqual(Buffer.from(file.bytes), bytes)
  equal(file.sha256, sha256.toString('hex'))
  const missing = rejects(agent.readFile('reports/missing'), /unavailable/)
  const asked = await worker.read()
  ok(asked?.case === 'fileRequest')
  worker.send({ case: 'fileResult', value: create(AgentFileResultSchema, { file: asked.value.file, unavailable: true }) })
  await missing

  const corrupt = rejects(agent.readFile('reports/corrupt'), /checksum/)
  const again = await worker.read()
  ok(again?.case === 'fileRequest')
  worker.send({
    case: 'fileResult',
    value: create(AgentFileResultSchema, {
      file: again.value.file,
      size: 0,
      sha256: Buffer.alloc(32),
    }),
  })
  await corrupt
})

void test(
  'puts verified files beneath the active checkout’s .althar folder, and hears whether each was written',
  { timeout: 15_000 },
  async (t) => {
    const { pool, connect } = await fixture(t)
    const worker = connect()
    worker.send(hello(workerId, journalId, false, false, false, false, true))
    equal((await worker.read())?.case, 'hello')
    const pending = pool.start(workerId, placement)
    const start = await worker.read()
    ok(start?.case === 'start')
    const runId = start.value.runId
    worker.send({
      case: 'ready',
      value: {
        $typeName: 'althar.worker.v1.AgentRunReady',
        runId,
        workspacePath: '/private/worker/workspace',
        toolsPort: 0,
        skillsPath: '',
        mcpCommands: [],
        helpers: [],
        moreHelpers: false,
        kept: false,
        setAside: [],
      },
    })
    const agent = await pending
    ok(agent.writeFile !== undefined)
    // Only beneath its .althar folder, and only for the checkout this run holds.
    for (const path of ['src/app.ts', '.althar/../src/app.ts', '.git/config'])
      await rejects(agent.writeFile(path, Buffer.from('x')), /can’t take this file/)
    await rejects(agent.writeFile('.althar/canvases/flow/index.html', Buffer.from('x'), folderId), /does not own/)
    const bytes = Buffer.alloc(5000, 7)
    const writing = agent.writeFile('.althar/canvases/flow/index.html', bytes)
    await rejects(agent.writeFile('.althar/canvases/flow/style.css', Buffer.from('x')), /can’t take this file/)
    const put = await worker.read()
    ok(put?.case === 'filePut' && put.value.file !== undefined)
    deepEqual(
      [put.value.relativePath, put.value.size, Buffer.from(put.value.sha256).toString('hex')],
      ['.althar/canvases/flow/index.html', bytes.length, createHash('sha256').update(bytes).digest('hex')],
    )
    const received: Buffer[] = []
    while (Buffer.concat(received).length < bytes.length) {
      const chunk = await worker.read()
      ok(chunk?.case === 'filePutChunk')
      deepEqual(chunk.value.file, put.value.file)
      received.push(Buffer.from(chunk.value.data))
    }
    deepEqual(Buffer.concat(received), bytes)
    worker.send({ case: 'filePutResult', value: create(AgentFileResultSchema, { file: put.value.file }) })
    await writing
    // One it couldn't write says so.
    const refused = rejects(agent.writeFile('.althar/canvases/flow/style.css', Buffer.from('x')), /couldn’t write/)
    const second = await worker.read()
    ok(second?.case === 'filePut')
    equal((await worker.read())?.case, 'filePutChunk')
    worker.send({ case: 'filePutResult', value: create(AgentFileResultSchema, { file: second.value.file, unavailable: true }) })
    await refused
  },
)

void test(
  'brings refs into the active checkout from a bundle sent in order, and hears whether the worker set them',
  { timeout: 15_000 },
  async (t) => {
    const { pool, connect } = await fixture(t)
    const worker = connect()
    worker.send(hello(workerId, journalId, false, false, false, false, false, { refPuts: true }))
    equal((await worker.read())?.case, 'hello')
    const pending = pool.start(workerId, placement)
    const start = await worker.read()
    ok(start?.case === 'start')
    const runId = start.value.runId
    worker.send({
      case: 'ready',
      value: {
        $typeName: 'althar.worker.v1.AgentRunReady',
        runId,
        workspacePath: '/private/worker/workspace',
        toolsPort: 0,
        skillsPath: '',
        mcpCommands: [],
        helpers: [],
        moreHelpers: false,
        kept: false,
        setAside: [],
      },
    })
    const agent = await pending
    ok(agent.bringRefs !== undefined)
    const bytes = Buffer.alloc(5000, 9)
    const bundle = {
      size: bytes.length,
      sha256: createHash('sha256').update(bytes).digest(),
      contents: async function* () {
        yield bytes.subarray(0, 3000)
        yield bytes.subarray(3000)
      },
    }
    const main = { name: 'refs/remotes/origin/main', commit: 'a'.repeat(40) }
    // Only refs a worker may set, at a commit, for the checkout this run holds.
    for (const refs of [[], [{ name: 'HEAD', commit: main.commit }], [{ ...main, commit: 'main' }], [main, main]])
      await rejects(agent.bringRefs(refs, bundle), /can’t take these refs/)
    await rejects(agent.bringRefs([main], bundle, 'ws_' + '9'.repeat(32)), /does not own/)
    const bringing = agent.bringRefs([main, { name: 'refs/tags/v1', commit: 'b'.repeat(40) }], bundle)
    const put = await worker.read()
    ok(put?.case === 'refsPut' && put.value.file !== undefined)
    deepEqual(
      [put.value.refs.map(({ name, commit }) => [name, commit]), put.value.size, Buffer.from(put.value.sha256).toString('hex')],
      [
        [
          [main.name, main.commit],
          ['refs/tags/v1', 'b'.repeat(40)],
        ],
        bytes.length,
        createHash('sha256').update(bytes).digest('hex'),
      ],
    )
    // One bring at a time.
    await rejects(agent.bringRefs([main], bundle), /can’t take these refs/)
    const received: Buffer[] = []
    while (Buffer.concat(received).length < bytes.length) {
      const chunk = await worker.read()
      ok(chunk?.case === 'refsChunk')
      deepEqual(chunk.value.file, put.value.file)
      received.push(Buffer.from(chunk.value.data))
    }
    deepEqual(Buffer.concat(received), bytes)
    worker.send({ case: 'refsResult', value: create(AgentRefsResultSchema, { file: put.value.file }) })
    await bringing
    // One the worker couldn't set says why, in its words.
    const refused = rejects(agent.bringRefs([main], bundle), /lacks 1234567890ab/)
    const second = await worker.read()
    ok(second?.case === 'refsPut')
    for (let got = 0; got < bytes.length;) {
      const chunk = await worker.read()
      ok(chunk?.case === 'refsChunk')
      got += chunk.value.data.byteLength
    }
    worker.send({
      case: 'refsResult',
      value: create(AgentRefsResultSchema, {
        file: second.value.file,
        unavailable: true,
        problem: "The worker's checkout lacks 1234567890ab, which the home's send builds on.",
      }),
    })
    await refused
  },
)

void test('verifies the staged-file digest independently of the working checkout', { timeout: 15_000 }, async (t) => {
  const { pool, connect } = await fixture(t)
  const worker = connect()
  worker.send(hello(workerId, journalId, false, false, false, true))
  equal((await worker.read())?.case, 'hello')
  const opening = pool.start(workerId, placement)
  const start = await worker.read()
  ok(start?.case === 'start')
  const { runId } = start.value
  worker.send({
    case: 'ready',
    value: {
      $typeName: 'althar.worker.v1.AgentRunReady',
      runId,
      workspacePath: '/worker/project',
      toolsPort: 0,
      skillsPath: '',
      mcpCommands: [],
      helpers: [],
      moreHelpers: false,
      kept: false,
      setAside: [],
    },
  })
  const agent = await opening
  const base = 'a'.repeat(40)
  const head = 'b'.repeat(40)
  const index = 'c'.repeat(40)
  const bytes = Buffer.from('staged files')
  const digest = (given: Uint8Array) => createHash('sha256').update(given).digest()
  const empty = digest(Buffer.alloc(0))
  const checkpoint = async (honest: boolean) => {
    const pending = agent.readPatch(base, head, undefined, true)
    const request = await worker.read()
    ok(request?.case === 'snapshot')
    equal(request.value.captureIndex, true)
    worker.send({
      case: 'snapshot',
      value: create(AgentSnapshotResultSchema, {
        runId,
        head,
        tree: base,
        size: 0,
        sha256: empty,
        commitsSize: 0,
        commitsSha256: empty,
        index: { tree: index, size: bytes.length, sha256: honest ? digest(bytes) : Buffer.alloc(32) },
      }),
    })
    worker.send({ case: 'indexPatch', value: create(AgentRunBytesSchema, { runId, data: bytes }) })
    return pending
  }
  const captured = await checkpoint(true)
  equal(captured.index?.tree, index)
  deepEqual(readBytes(captured.index?.patch ?? new Uint8Array()), bytes)
  deepEqual(readBytes(captured.patch), Buffer.alloc(0))
  captured.release?.()
  await rejects(checkpoint(false), /wrong folder transfer digest/)
  equal(agent.ownsRun(), false)
})

void test(
  'takes back a checkpoint larger than an older workspace did, through its disk, and says what a worker found too large',
  { timeout: 30_000 },
  async (t) => {
    const { pool, connect } = await fixture(t)
    const worker = connect()
    worker.send(hello(workerId, journalId))
    const greeted = await worker.read()
    ok(greeted?.case === 'hello')
    // It tells the worker it takes large checkpoints.
    equal(greeted.value.takesLargeCheckpoints, true)
    const opening = pool.start(workerId, placement)
    const start = await worker.read()
    ok(start?.case === 'start')
    const { runId } = start.value
    worker.send({
      case: 'ready',
      value: {
        $typeName: 'althar.worker.v1.AgentRunReady',
        runId,
        workspacePath: '/worker/project',
        toolsPort: 0,
        skillsPath: '',
        mcpCommands: [],
        helpers: [],
        moreHelpers: false,
        kept: false,
        setAside: [],
      },
    })
    const agent = await opening
    const base = 'a'.repeat(40)
    const digest = (given: Uint8Array) => createHash('sha256').update(given).digest()
    const empty = digest(Buffer.alloc(0))

    // More than the 16 MiB patch an older workspace took: received in full.
    const patch = randomBytes(17 * 1024 * 1024)
    const large = agent.readPatch(base, base)
    ok((await worker.read())?.case === 'snapshot')
    worker.send({
      case: 'snapshot',
      value: create(AgentSnapshotResultSchema, {
        runId,
        head: base,
        tree: 'd'.repeat(40),
        size: patch.byteLength,
        sha256: digest(patch),
        commitsSize: 0,
        commitsSha256: empty,
      }),
    })
    for (let offset = 0; offset < patch.byteLength; offset += 2_048)
      worker.send({ case: 'patch', value: create(AgentRunBytesSchema, { runId, data: patch.subarray(offset, offset + 2_048) }) })
    const received = await large
    ok(readBytes(received.patch).equals(patch))
    ok(!(received.patch instanceof Uint8Array))
    const file = received.patch.file
    ok(existsSync(file))
    received.release?.()
    ok(!existsSync(file))

    // Too large even so: the worker's own words, what is too large and what to do.
    const refused = agent.readPatch(base, base)
    ok((await worker.read())?.case === 'snapshot')
    const problem = 'The worker’s new commits come to 5 GB; a checkpoint carries at most 4 GB of them at once.'
    worker.send({ case: 'snapshot', value: create(AgentSnapshotResultSchema, { runId, unavailable: true, problem }) })
    await rejects(refused, (error: Error) => error.message === problem)
    equal(agent.ownsRun(), true)
  },
)

void test('waits for a negotiated worker reservation before reading project bytes', { timeout: 15_000 }, async (t) => {
  const { pool, connect } = await fixture(t)
  const worker = connect()
  const helloPayload = hello()
  ok(helloPayload.case === 'hello')
  worker.send({ case: 'hello', value: { ...helloPayload.value, reserveBeforeTransfer: true } })
  const greeting = await worker.read()
  ok(greeting?.case === 'hello')
  equal(greeting.value.reserveBeforeTransfer, true)
  let readFolder = false
  const bytes = Buffer.from('private project checkout')
  const pending = pool.start(workerId, placement, {
    checkout: {
      size: bytes.length,
      head: '1'.repeat(40),
      sha256: createHash('sha256').update(bytes).digest(),
      contents: async function* () {
        readFolder = true
        yield bytes
      },
    },
  })
  const start = await worker.read()
  ok(start?.case === 'start')
  worker.send({
    case: 'exit',
    value: create(AgentRunExitSchema, { runId: start.value.runId, outcome: AgentRunOutcome.START_FAILED, workerBusy: true }),
  })
  await rejects(pending, /worker account is busy/i)
  equal(readFolder, false)
})

void test('uses the associated worker’s latest authenticated capacity report', { timeout: 15_000 }, async (t) => {
  const { pool, connect } = await fixture(t)
  const worker = connect()
  const greeting = hello()
  ok(greeting?.case === 'hello')
  const capacity = create(AgentWorkerCapacitySchema, {
    platform: 'linux',
    architecture: 'arm64',
    cpuCores: 4,
    freeMemoryMib: 4096,
    freeDiskMib: 10240,
  })
  worker.send({ case: 'hello', value: { ...greeting.value, capacity } })
  equal((await worker.read())?.case, 'hello')
  equal(pool.list(projectId)[0]?.capacity?.freeMemoryMib, 4096)
  const report = (sequence: number, amount: number) =>
    worker.send({
      case: 'heartbeat',
      value: create(AgentWorkerHeartbeatSchema, { sequence, capacity: { ...capacity, freeMemoryMib: amount, accountReserved: true } }),
    })
  report(1, 3072)
  const reply = await worker.read()
  ok(reply?.case === 'heartbeat')
  equal(reply.value.capacity, undefined)
  equal(pool.list(projectId)[0]?.capacity?.freeMemoryMib, 3072)
  equal(pool.list(projectId)[0]?.busy, true)
  equal(pool.list('proj_' + 'b'.repeat(32)).length, 0)
  worker.send({
    case: 'heartbeat',
    value: create(AgentWorkerHeartbeatSchema, { sequence: 2, capacity: { ...capacity, cpuCores: 0 } }),
  })
  equal((await worker.read())?.case, 'heartbeat')
  equal(pool.list(projectId)[0]?.capacity, undefined)
  equal(pool.list(projectId)[0]?.busy, false)
})

void test('rejects worker command registrations inside a task checkout', { timeout: 15_000 }, async (t) => {
  const { pool, connect } = await fixture(t)
  const worker = connect()
  worker.send(hello())
  equal((await worker.read())?.case, 'hello')
  const pending = pool.start(workerId, placement)
  const start = await worker.read()
  ok(start?.case === 'start')
  const rejected = rejects(pending, /invalid agent readiness/)
  worker.send({
    case: 'ready',
    value: {
      $typeName: 'althar.worker.v1.AgentRunReady',
      runId: start.value.runId,
      workspacePath: '/private/worker/workspace',
      toolsPort: 0,
      skillsPath: '',
      mcpCommands: [
        {
          $typeName: 'althar.worker.v1.AgentWorkerMcpCommand',
          name: 'projectTools',
          executable: '/private/worker/workspace/script',
        },
      ],
      helpers: [],
      moreHelpers: false,
      kept: false,
      setAside: [],
    },
  })
  await rejected
})

void test('binds the selected helper skills to its own process and streams their digest', { timeout: 15_000 }, async (t) => {
  const { pool, connect } = await fixture(t)
  const worker = connect()
  worker.send(hello(workerId, journalId, true, true))
  equal((await worker.read())?.case, 'hello')
  const pending = pool.start(workerId, placement)
  const start = await worker.read()
  ok(start?.case === 'start')
  const runId = start.value.runId
  worker.send({
    case: 'ready',
    value: {
      $typeName: 'althar.worker.v1.AgentRunReady',
      runId,
      workspacePath: '/private/worker/workspace',
      toolsPort: 0,
      skillsPath: '',
      mcpCommands: [],
      helpers: [],
      moreHelpers: false,
      kept: false,
      setAside: [],
    },
  })
  const agent = await pending
  ok(agent.startHelper !== undefined)
  const commandId = 'proc_' + '8'.repeat(32)
  const file = { path: 'helper/SKILL.md', data: Buffer.alloc(4096, 92), executable: false }
  const waiting = agent.startHelper({ id: commandId, directory: '', providerId, output: () => undefined, skills: [file] })
  const started = await worker.read()
  ok(started?.case === 'helperStart' && started.value.managed !== undefined && started.value.skills !== undefined)
  const { managed, skills } = started.value
  deepEqual([managed.runId, managed.commandId], [runId, commandId])
  const pieces: Buffer[] = []
  let received = 0
  while (received < skills.size) {
    const piece = await worker.read()
    ok(piece?.case === 'helperSkillsChunk')
    deepEqual(piece.value.managed, managed)
    ok(piece.value.data.byteLength > 0 && piece.value.data.byteLength <= 2048)
    pieces.push(Buffer.from(piece.value.data))
    received += piece.value.data.byteLength
  }
  equal(received, skills.size)
  const assets = Buffer.concat(pieces)
  equal(Buffer.from(skills.sha256).toString('hex'), createHash('sha256').update(assets).digest('hex'))
  const [asset] = fromBinary(AgentSkillFilesSchema, assets).files
  ok(asset !== undefined)
  equal(asset.path, file.path)
  deepEqual(Buffer.from(asset.data), file.data)
  worker.send({ case: 'managedReady', value: managed })
  const helper = await waiting
  equal(helper.skillsPath, `/private/worker/.${runId}-${commandId}.skills`)
  const stopping = helper.stop()
  equal((await worker.read())?.case, 'managedStop')
  worker.send({ case: 'managedExit', value: { $typeName: 'althar.worker.v1.AgentManagedExit', managed, outcome: AgentRunOutcome.STOPPED } })
  await stopping
})

void test('managed output and stop stay attached to the selected task lease', { timeout: 15_000 }, async (t) => {
  const { pool, connect, unassign } = await fixture(t)
  const worker = connect()
  worker.send(hello(workerId, journalId, true))
  equal((await worker.read())?.case, 'hello')
  const opening = pool.start(workerId, placement)
  const start = await worker.read()
  ok(start?.case === 'start')
  const { runId } = start.value
  worker.send({
    case: 'ready',
    value: {
      $typeName: 'althar.worker.v1.AgentRunReady',
      runId,
      workspacePath: '/private/worker/workspace',
      toolsPort: 0,
      skillsPath: '',
      mcpCommands: [],
      helpers: [],
      moreHelpers: false,
      kept: false,
      setAside: [],
    },
  })
  const agent = await opening
  const received: string[] = []
  const pending = agent.startCommand({
    id: 'proc_' + '6'.repeat(32),
    directory: 'web app',
    command: 'bun run dev',
    output: (bytes) => {
      received.push(Buffer.from(bytes).toString())
    },
  })
  const command = await worker.read()
  ok(command?.case === 'managedStart' && command.value.managed !== undefined)
  const managed = command.value.managed
  equal(managed.runId, runId)
  equal(command.value.directory, 'web app')
  equal(command.value.command, 'bun run dev')
  worker.send({ case: 'managedReady', value: managed })
  const process = await pending
  worker.send({
    case: 'managedOutput',
    value: { $typeName: 'althar.worker.v1.AgentManagedOutput', managed, data: Buffer.from('Listening') },
  })
  ok(process.preview !== undefined)
  const openingPreview = process.preview(5173)
  const offer = await worker.read()
  ok(offer?.case === 'previewOpen')
  deepEqual(offer.value.managed, managed)
  equal(offer.value.port, 5173)
  const tunnel = worker.preview()
  tunnel.send({ case: 'tunnelId', value: offer.value.tunnelId })
  const duplex = await openingPreview
  duplex.write(Buffer.from('GET / HTTP/1.0\r\n\r\n'))
  equal(Buffer.from((await tunnel.read()) ?? []).toString(), 'GET / HTTP/1.0\r\n\r\n')
  const response = once(duplex, 'data')
  tunnel.send({ case: 'data', value: Buffer.from('HTTP preview') })
  deepEqual(await response, [Buffer.from('HTTP preview')])
  const replay = worker.preview()
  replay.send({ case: 'tunnelId', value: offer.value.tunnelId })
  await rejects(replay.read(), /no active preview/i)
  const tunnelClosed = once(duplex, 'close').catch(() => [])
  const stopping = process.stop()
  const stop = await worker.read()
  ok(stop?.case === 'managedStop')
  deepEqual(stop.value, managed)
  worker.send({ case: 'managedExit', value: { $typeName: 'althar.worker.v1.AgentManagedExit', managed, outcome: AgentRunOutcome.STOPPED } })
  await stopping
  await tunnelClosed
  deepEqual(received, ['Listening'])
  ok(agent.startHelper !== undefined)
  const helperId = 'proc_' + '8'.repeat(32)
  const options = {
    id: helperId,
    directory: 'web app',
    output: (bytes: Uint8Array) => {
      received.push(Buffer.from(bytes).toString())
    },
  }
  await rejects(agent.startHelper({ ...options, providerId: 'different' }), /doesn’t have the helper’s agent/i)
  await rejects(
    agent.startHelper({ ...options, providerId, skills: [{ path: 'SKILL.md', data: Buffer.from('Helper'), executable: false }] }),
    /Update this worker to start this helper/i,
  )
  const waitingHelper = agent.startHelper({ ...options, providerId })
  const helperStart = await worker.read()
  ok(helperStart?.case === 'helperStart' && helperStart.value.managed !== undefined)
  equal(helperStart.value.managed.commandId, helperId)
  equal(helperStart.value.providerId, providerId)
  worker.send({ case: 'managedReady', value: helperStart.value.managed })
  const helper = await waitingHelper
  ok(helper.write !== undefined)
  await helper.write(Buffer.from('helper ACP input'))
  const helperInput = await worker.read()
  ok(helperInput?.case === 'helperInput')
  deepEqual(helperInput.value.managed, helperStart.value.managed)
  equal(Buffer.from(helperInput.value.data).toString(), 'helper ACP input')
  worker.send({
    case: 'managedOutput',
    value: { $typeName: 'althar.worker.v1.AgentManagedOutput', managed: helperStart.value.managed, data: Buffer.from('helper ACP output') },
  })
  worker.send({
    case: 'managedExit',
    value: {
      $typeName: 'althar.worker.v1.AgentManagedExit',
      managed: helperStart.value.managed,
      outcome: AgentRunOutcome.EXITED,
      exitCode: 0,
    },
  })
  equal((await helper.exit).exitCode, 0)
  deepEqual(received, ['Listening', 'helper ACP output'])
  unassign()
  await rejects(
    agent.startCommand({ id: 'proc_' + '7'.repeat(32), directory: '', command: 'true', output: () => undefined }),
    /no longer owns/i,
  )
  worker.send({
    case: 'heartbeat',
    value: {
      $typeName: 'althar.worker.v1.AgentWorkerHeartbeat',
      wantedAgents: [],
      relayNames: [],
      homeAddresses: [],
      wantedServerPrograms: [],
      reportsSignIn: false,
      signedIn: [],
      sequence: 1,
    },
  })
  equal((await worker.read())?.case, 'stop')
  worker.send({
    case: 'exit',
    value: { $typeName: 'althar.worker.v1.AgentRunExit', problem: '', workerBusy: false, runId, outcome: AgentRunOutcome.STOPPED },
  })
  equal((await agent.exit).outcome, AgentRunOutcome.STOPPED)
})

void test('a claimed identity and a verified but unenrolled certificate cannot open an agent slot', { timeout: 15_000 }, async (t) => {
  const { pool, connect } = await fixture(t)
  const wrong = connect()
  wrong.send(hello('wrk_' + '9'.repeat(32)))
  await rejects(wrong.read(), { code: status.PERMISSION_DENIED })
  const unenrolled = connect('unenrolled')
  unenrolled.send(hello())
  await rejects(unenrolled.read(), { code: status.UNAUTHENTICATED })
  deepEqual(pool.list(projectId), [])
})

void test('revocation withdraws the lease and leaves the in-flight stop unconfirmed', { timeout: 15_000 }, async (t) => {
  const { pool, connect, revoke } = await fixture(t)
  const worker = connect()
  worker.send(hello())
  await worker.read()
  const pending = pool.start(workerId, placement)
  const start = await worker.read()
  ok(start?.case === 'start')
  worker.send({
    case: 'ready',
    value: {
      $typeName: 'althar.worker.v1.AgentRunReady',
      runId: start.value.runId,
      workspacePath: '/private/checkout',
      toolsPort: 0,
      skillsPath: '',
      mcpCommands: [],
      helpers: [],
      moreHelpers: false,
      kept: false,
      setAside: [],
    },
  })
  const agent = await pending
  equal(agent.ownsRun(), true)
  revoke()
  equal(agent.ownsRun(), false)
  await rejects(agent.write(Buffer.from('new input')), /no longer owns/)
  await rejects(agent.readPatch('a'.repeat(40), 'b'.repeat(40)), /cannot check/)
  const unconfirmed = rejects(agent.exit, /not enrolled/)
  worker.send({
    case: 'heartbeat',
    value: {
      $typeName: 'althar.worker.v1.AgentWorkerHeartbeat',
      wantedAgents: [],
      relayNames: [],
      homeAddresses: [],
      wantedServerPrograms: [],
      reportsSignIn: false,
      signedIn: [],
      sequence: 1,
    },
  })
  await rejects(worker.read(), { code: status.UNAUTHENTICATED })
  await unconfirmed
  deepEqual(pool.list(projectId), [])
})

void test('withdrawing one project grant rejects new work and lets the enrolled worker confirm stop', { timeout: 15_000 }, async (t) => {
  const { pool, connect, unassign, reassign } = await fixture(t)
  const received: string[] = []
  const toolServer = createTcpServer((socket) => {
    socket.on('data', (data) => {
      received.push(data.toString())
      socket.write(data)
    })
    socket.on('error', () => undefined)
  }).listen(0, '127.0.0.1')
  t.after(() => toolServer.close())
  await once(toolServer, 'listening')
  const worker = connect()
  worker.send(hello())
  await worker.read()
  const pending = pool.start(workerId, placement, { toolPort: (toolServer.address() as AddressInfo).port })
  const start = await worker.read()
  ok(start?.case === 'start')
  const runId = start.value.runId
  worker.send({
    case: 'ready',
    value: {
      $typeName: 'althar.worker.v1.AgentRunReady',
      runId,
      workspacePath: '/private/checkout',
      toolsPort: 5001,
      skillsPath: '',
      mcpCommands: [],
      helpers: [],
      moreHelpers: false,
      kept: false,
      setAside: [],
    },
  })
  const agent = await pending
  const tunnel = worker.tools()
  tunnel.send({ case: 'runId', value: runId })
  tunnel.send({ case: 'data', value: Buffer.from('granted') })
  equal(Buffer.from((await tunnel.read()) ?? []).toString(), 'granted')
  unassign()
  equal(agent.ownsRun(), false)
  equal(
    pool.openTools(workerId, runId, () => undefined),
    undefined,
  )
  await rejects(pool.start(workerId, placement), /isn’t available on the worker/)
  reassign()
  equal(agent.ownsRun(), false)
  tunnel.send({ case: 'data', value: Buffer.from('withdrawn') })
  await rejects(tunnel.read(), { code: status.PERMISSION_DENIED })
  deepEqual(received, ['granted'])
  worker.send({
    case: 'heartbeat',
    value: {
      $typeName: 'althar.worker.v1.AgentWorkerHeartbeat',
      wantedAgents: [],
      relayNames: [],
      homeAddresses: [],
      wantedServerPrograms: [],
      reportsSignIn: false,
      signedIn: [],
      sequence: 1,
    },
  })
  equal((await worker.read())?.case, 'stop')
  worker.send({
    case: 'exit',
    value: { $typeName: 'althar.worker.v1.AgentRunExit', problem: '', workerBusy: false, runId, outcome: AgentRunOutcome.STOPPED },
  })
  equal((await agent.exit).outcome, AgentRunOutcome.STOPPED)
})

const native = fileURLToPath(new URL('../../../target/debug/althar-worker', import.meta.url))

void test(
  'the native guardian completes setup on its worker’s permit before it passes ACP bytes',
  { timeout: 15_000, skip: process.platform !== 'linux' },
  async (t) => {
    const { root } = await fixture(t)
    const folder = join(root, 'project folder')
    const other = join(root, 'other')
    mkdirSync(folder)
    mkdirSync(other)
    const second = 'ws_' + '7'.repeat(32)
    const firstCommand = 'printf staged > setup.log; printf setup-finished'
    const secondCommand = 'printf second > setup.log; printf second-setup; exit 7'
    for (const grouped of [false, true]) {
      const setupArgs = grouped
        ? ['--agent-unit-with-repository-setup', '2', folderId, folder, '1', firstCommand, second, other, '1', secondCommand]
        : ['--agent-unit-with-setup', folder, '1', firstCommand]
      const child = spawn('/bin/sh', ['-c', 'cat | "$@"', 'setup-test', native, ...setupArgs, '/usr/bin/cat'], {
        cwd: root,
        stdio: ['pipe', 'pipe', 'pipe'],
      })
      t.after(() => child.kill())
      const stopped = once(child, 'exit')
      const output = child.stdout[Symbol.asyncIterator]()
      equal((await output.next()).value?.[0], 1)
      // Its worker's permit to start, once it recorded the unit's group.
      child.stdin.write(Buffer.from([0]))
      let setup = Buffer.alloc(0)
      while (setup.length < 2 || setup.length < setup.readUInt16LE(0) + 2) {
        const chunk = await output.next()
        ok(!chunk.done)
        setup = Buffer.concat([setup, chunk.value])
      }
      equal(setup.length, setup.readUInt16LE(0) + 2)
      const result = fromBinary(AgentWorkspaceSetupResultSchema, setup.subarray(2))
      if (grouped) {
        deepEqual(
          result.repositories.map(({ workspaceId, exitCode, outputTail }) => [workspaceId, exitCode, Buffer.from(outputTail).toString()]),
          [
            [folderId, 0, 'setup-finished'],
            [second, 7, 'second-setup'],
          ],
        )
        equal(readFileSync(join(other, 'setup.log'), 'utf8'), 'second')
      } else {
        equal(result.exitCode, 0)
        equal(Buffer.from(result.outputTail).toString(), 'setup-finished')
      }
      equal(readFileSync(join(folder, 'setup.log'), 'utf8'), 'staged')
      child.stdin.write(Buffer.from([1, 5, 0, 104, 101, 108, 108, 111]))
      deepEqual((await output.next()).value, Buffer.from('hello'))
      child.stdin.end()
      deepEqual(await stopped, [243, null])
    }
  },
)

void test(
  'the native guardian gives the provider only its ACP data and exits once its worker lets go',
  { timeout: 15_000, skip: process.platform !== 'linux' },
  async (t) => {
    const { root } = await fixture(t)
    // Node uses a socketpair for spawned stdio. The systemd launcher hands the guardian a Linux pipe.
    const child = spawn('/bin/sh', ['-c', 'cat | "$@"', 'agent-test', native, '--agent-unit', '/usr/bin/cat'], {
      cwd: root,
      stdio: ['pipe', 'pipe', 'pipe'],
    })
    t.after(() => child.kill())
    const stopped = once(child, 'exit')
    const output = child.stdout[Symbol.asyncIterator]()
    equal((await output.next()).value?.[0], 1)
    child.stdin.write(Buffer.from([0]))
    const frame = Buffer.from([1, 5, 0, 104, 101, 108, 108, 111])
    child.stdin.write(frame)
    deepEqual((await output.next()).value, Buffer.from('hello'))
    child.stdin.end()
    deepEqual(await stopped, [243, null])
  },
)

void test(
  'the native worker sweeps what a crash left, and a worker set up by hand stops once its workspace says it was removed',
  { timeout: 15_000, skip: process.platform !== 'linux' },
  async (t) => {
    const { root, path, home } = await fixture(t, workspaceId, { removed: true })
    const project = join(root, 'workspaces', projectId)
    mkdirSync(project, { recursive: true, mode: 0o700 })
    const run = 'war_' + '6'.repeat(32)
    // A crash's leftovers: a checkout whose run the journal has no record of, and its import.
    const leftovers = [join(project, `${folderId}-${run}`), join(project, `.${run}.import`)]
    for (const folder of leftovers) mkdirSync(folder)
    // Set up by its operator: never the worker's to remove.
    const kept = join(project, folderId)
    mkdirSync(kept)
    const config = join(root, 'agent-config')
    writeFileSync(config, [join(root, 'workspaces'), [projectId, providerId, '/usr/bin/cat'].join('\t'), ''].join('\n'), { mode: 0o600 })
    const child = spawn(
      native,
      [
        'https://localhost:' + home.port,
        workspaceId,
        workerId,
        path('home-ca.pem'),
        path('enrolled.pem'),
        path('enrolled.key'),
        join(root, 'journal'),
        '--agent-config',
        config,
        '--watch',
      ],
      { env: { ...process.env, HOME: root }, stdio: ['ignore', 'ignore', 'pipe'] },
    )
    t.after(() => child.kill())
    let stderr = ''
    child.stderr.on('data', (chunk: Buffer) => (stderr += chunk.toString()))
    deepEqual(await once(child, 'exit'), [0, null])
    ok(stderr.includes('The home removed this worker.'), stderr)
    for (const folder of leftovers) equal(existsSync(folder), false, folder)
    ok(existsSync(kept))
  },
)

void test(
  'the native worker checks out one repository and a repository set under systemd',
  { timeout: 25_000, skip: process.platform !== 'linux' || process.env.ALTHAR_TEST_SYSTEMD !== '1' },
  async (t) => {
    const { root, pool, home, path } = await fixture(t)
    const folders = join(root, 'workspaces')
    mkdirSync(folders, { mode: 0o700 })
    const repo = join(root, 'repo')
    mkdirSync(repo)
    const git = (...args: string[]) =>
      execFileSync('/usr/bin/git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd: repo })
        .toString()
        .trim()
    git('init', '--quiet', '-b', 'main')
    writeFileSync(join(repo, 'README.md'), 'Home source\n')
    git('add', 'README.md')
    git('commit', '--quiet', '-m', 'Base')
    const head = git('rev-parse', 'HEAD')
    const tree = git('rev-parse', 'HEAD^{tree}')
    const snapshot = git('commit-tree', tree, '-p', head, '-m', 'Snapshot')
    git('update-ref', 'refs/althar/worker-snapshot', snapshot)
    const archive = join(root, 'checkout.bundle')
    git('bundle', 'create', archive, 'refs/althar/worker-snapshot')
    const bundle = readFileSync(archive)
    const checkout = {
      size: bundle.length,
      head,
      sha256: createHash('sha256').update(bundle).digest(),
      contents: async function* () {
        yield bundle
      },
    }
    // A later send, as the workspace makes it for a worker that holds HEAD: the task's files alone, without the history.
    const again = git('commit-tree', tree, '-p', head, '-m', 'Snapshot again')
    git('update-ref', 'refs/althar/worker-snapshot', again)
    const thinArchive = join(root, 'thin.bundle')
    git('bundle', 'create', thinArchive, 'refs/althar/worker-snapshot', '^' + head)
    const thinBundle = readFileSync(thinArchive)
    ok(thinBundle.length < bundle.length)
    const thin = {
      size: thinBundle.length,
      head,
      sha256: createHash('sha256').update(thinBundle).digest(),
      contents: async function* () {
        yield thinBundle
      },
    }
    const provider = join(root, 'agent.sh')
    writeFileSync(
      provider,
      '#!/bin/sh\nif [ -d api ]; then cd api; fi\nwhile IFS= read -r line; do printf \'%s\\n\' "$line" >> README.md; cat README.md; done\n',
      {
        mode: 0o700,
      },
    )
    const previewServer = join(root, 'preview.cjs')
    writeFileSync(
      previewServer,
      `
      const server = require('node:http').createServer((_request, response) => response.end('native preview'));
      server.listen(0, '127.0.0.1', () => require('node:fs').writeFileSync('preview.port', String(server.address().port)));
    `,
    )
    const quote = (value: string) => `'${value.replaceAll("'", `'\\''`)}'`
    const tools = createServer((request, response) => {
      equal(request.headers.authorization, 'Bearer tool-token')
      response.end('workspace tools')
    })
    tools.listen(0, '127.0.0.1')
    await once(tools, 'listening')
    const toolPort = (tools.address() as AddressInfo).port
    t.after(() => {
      tools.close()
      tools.closeAllConnections()
    })
    const config = join(root, 'agent-config')
    const helperProvider = 'local-helper'
    writeFileSync(
      config,
      [
        folders,
        [projectId, providerId, provider].join('\t'),
        [projectId, helperProvider, '/usr/bin/cat'].join('\t'),
        ['mcp', projectId, 'projectTools', '/usr/bin/cat'].join('\t'),
        '',
      ].join('\n'),
      { mode: 0o600 },
    )
    const watch = (given: Pick<Awaited<ReturnType<typeof fixture>>, 'root' | 'path' | 'home'>, expectedHome = workspaceId) => {
      const child = spawn(
        native,
        [
          'https://localhost:' + given.home.port,
          expectedHome,
          workerId,
          given.path('home-ca.pem'),
          given.path('enrolled.pem'),
          given.path('enrolled.key'),
          join(given.root, 'journal'),
          '--agent-config',
          config,
          '--watch',
        ],
        { env: { ...process.env, HOME: root }, stdio: ['ignore', 'ignore', 'pipe'] },
      )
      let stderr = ''
      child.stderr.on('data', (chunk: Buffer) => {
        stderr = (stderr + chunk.toString()).slice(-4096)
      })
      t.after(async () => {
        if (child.exitCode !== null || child.signalCode !== null) return
        const done = once(child, 'exit')
        child.kill('SIGTERM')
        await done
      })
      return { child, stderr: () => stderr }
    }
    const { child, stderr } = watch({ home, root, path })
    const webId = 'ws_' + '7'.repeat(32)
    const open = async (grouped: boolean) => {
      for await (const _ of setInterval(30, undefined, { signal: AbortSignal.timeout(8000) })) {
        if (child.exitCode !== null) throw new Error(stderr())
        if (!pool.list(projectId).some((slot) => !slot.busy)) continue
        // Back for its next run, it says it keeps the history it was sent, and holds HEAD: that run is sent only what's new.
        if (grouped) {
          const told = pool.history(workerId, projectId)
          equal(told?.keeps, true)
          ok(told.commits.includes(head), stderr())
        }
        // A task's folder: its agents run beside it, as helpers.
        return pool.start(workerId, folderOnly, {
          ...(grouped
            ? {
                repositories: [
                  { folderId, directory: 'api', checkout: thin },
                  { folderId: webId, directory: 'web', checkout: thin },
                ],
              }
            : { checkout }),
          toolPort,
          skills: [{ path: '.agents/skills/fixture/SKILL.md', data: Buffer.from('Worker skill'), executable: false }],
          setup: grouped
            ? {
                repositories: [
                  { folderId, directory: '', commands: ['printf worker-setup > setup.log', 'printf ready'] },
                  { folderId: webId, directory: '', commands: ['printf second-setup > web-setup.log; printf web-failed; exit 7'] },
                ],
              }
            : { directory: '', commands: ['printf worker-setup > setup.log', 'printf ready'] },
        })
      }
      throw new Error(stderr() || 'The native worker did not connect')
    }

    for (const [data, grouped] of [
      ['first agent', false],
      ['next agent', true],
    ] as const) {
      const agent = await open(grouped)
      const directory = grouped ? 'api' : ''
      const leadCheckout = join(agent.workspacePath, directory)
      deepEqual(agent.localMcp, [{ name: 'projectTools', executable: '/usr/bin/cat' }])
      ok(agent.skillsPath !== undefined)
      equal(readFileSync(join(agent.skillsPath, '.agents/skills/fixture/SKILL.md'), 'utf8'), 'Worker skill')
      ok(!agent.skillsPath.startsWith(agent.workspacePath + '/'))
      ok(agent.workspacePath.startsWith(folders + '/'))
      const firstSetup = grouped ? agent.setup?.repositories.find((one) => one.workspaceId === folderId) : agent.setup
      equal(firstSetup?.exitCode, 0)
      equal(Buffer.from(firstSetup?.outputTail ?? []).toString(), 'ready')
      equal(readFileSync(join(leadCheckout, 'setup.log'), 'utf8'), 'worker-setup')
      ok(agent.readFile !== undefined)
      const output = await agent.readFile('setup.log', grouped ? folderId : undefined)
      equal(Buffer.from(output.bytes).toString('utf8'), 'worker-setup')
      await rejects(agent.readFile('missing.txt', grouped ? folderId : undefined), /unavailable/)
      equal(existsSync(join(repo, 'setup.log')), false)
      if (!grouped) {
        const secondWorkspace = 'home_' + '7'.repeat(32)
        const competing = await fixture(t, secondWorkspace)
        const second = watch(competing, secondWorkspace)
        for await (const _ of setInterval(30, undefined, { signal: AbortSignal.timeout(5000) })) {
          if (second.child.exitCode !== null) throw new Error(second.stderr())
          if (competing.pool.list(projectId).length > 0) break
        }
        // Another workspace's run goes beside this one, in a folder of its own: neither holds the account for itself.
        equal(competing.pool.list(projectId)[0]?.busy, false)
        let sentWorkspace = false
        const competed = {
          ...checkout,
          contents: async function* () {
            sentWorkspace = true
            yield bundle
          },
        }
        const beside = await competing.pool.start(workerId, folderOnly, { checkout: competed, toolPort })
        ok(sentWorkspace)
        ok(beside.workspacePath !== agent.workspacePath)
        ok(agent.ownsRun())
        equal((await beside.stop()).outcome, AgentRunOutcome.STOPPED)
      }
      ok(agent.startHelper !== undefined)
      let echoedHelper!: (bytes: Uint8Array) => void
      const helperBytes = new Promise<Uint8Array>((resolve) => {
        echoedHelper = resolve
      })
      const helper = await agent.startHelper({
        id: 'proc_' + '9'.repeat(32),
        directory,
        providerId: helperProvider,
        output: echoedHelper,
        skills: [{ path: 'helper/SKILL.md', data: Buffer.from('Only for helper'), executable: false }],
      })
      ok(helper.skillsPath !== undefined)
      equal(readFileSync(join(helper.skillsPath, 'helper/SKILL.md'), 'utf8'), 'Only for helper')
      equal(existsSync(join(agent.skillsPath, 'helper/SKILL.md')), false)
      ok(helper.write !== undefined)
      await helper.write(Buffer.from('helper ACP across the same folder'))
      equal(Buffer.from(await helperBytes).toString(), 'helper ACP across the same folder')
      await helper.stop()
      equal(existsSync(helper.skillsPath), false)
      if (!grouped) {
        const id = 'proc_' + 'c'.repeat(32)
        let heard!: (bytes: Uint8Array) => void
        const spoken = new Promise<Uint8Array>((resolve) => {
          heard = resolve
        })
        const scratch = await agent.startHelper({ id, directory: '', providerId, output: heard, checkout })
        ok(scratch.checkoutPath !== undefined && scratch.checkoutPath !== agent.workspacePath)
        ok(scratch.write !== undefined)
        await scratch.write(Buffer.from('A separate change\n'))
        equal(Buffer.from(await spoken).toString(), 'Home source\nA separate change\n')
        equal(readFileSync(join(leadCheckout, 'README.md'), 'utf8'), 'Home source\n')
        ok(readBytes((await agent.readPatch(tree, head, id)).patch).includes('+A separate change'))
        await scratch.stop()
        await rejects(agent.readPatch(tree, head, id), /does not own/)
      }
      const commandOutput: Buffer[] = []
      const build = await agent.startCommand({
        id: 'proc_' + 'a'.repeat(32),
        directory,
        command: "cat setup.log; printf 'build failed' >&2; exit 7",
        output: (bytes) => commandOutput.push(Buffer.from(bytes)),
      })
      equal((await build.exit).exitCode, 7)
      equal(Buffer.concat(commandOutput).toString(), 'worker-setupbuild failed')
      const service = await agent.startCommand({
        id: 'proc_' + 'b'.repeat(32),
        directory,
        command: `${quote(process.execPath)} ${quote(previewServer)}`,
        output: () => undefined,
      })
      const note = join(leadCheckout, 'preview.port')
      for await (const _ of setInterval(25, undefined, { signal: AbortSignal.timeout(5_000) })) {
        if (existsSync(note) && readFileSync(note, 'utf8') !== '') break
      }
      ok(service.preview !== undefined)
      const socket = await service.preview(Number(readFileSync(note, 'utf8')))
      socket.write('GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n')
      const chunks: Buffer[] = []
      for await (const chunk of socket) chunks.push(Buffer.from(chunk))
      ok(Buffer.concat(chunks).includes('native preview'))
      socket.destroy()
      await service.stop()
      equal((await service.exit).outcome, AgentRunOutcome.STOPPED)
      // Its lead, a helper in its folder.
      let echoedLead!: (bytes: Uint8Array) => void
      const leadBytes = new Promise<Uint8Array>((resolve) => {
        echoedLead = resolve
      })
      const lead = await agent.startHelper({ id: 'proc_' + 'd'.repeat(32), directory, providerId, output: echoedLead })
      ok(lead.write !== undefined)
      await lead.write(Buffer.from(data + '\n'))
      equal(Buffer.from(await leadBytes).toString(), 'Home source\n' + data + '\n')
      writeFileSync(join(leadCheckout, 'stage.txt'), 'staged on the native worker\n')
      execFileSync('git', ['add', 'stage.txt'], { cwd: leadCheckout })
      const staged = execFileSync('git', ['write-tree'], { cwd: leadCheckout }).toString().trim()
      writeFileSync(join(leadCheckout, 'stage.txt'), 'unstaged on the native worker\n')
      const change = await agent.readPatch(tree, head, grouped ? folderId : undefined, true)
      equal(change.index?.tree, staged)
      ok(readBytes(change.index?.patch ?? new Uint8Array()).includes('+staged on the native worker'))
      ok(!readBytes(change.index?.patch ?? new Uint8Array()).includes('unstaged on the native worker'))
      ok(readBytes(change.patch).includes('+unstaged on the native worker'))
      ok(readBytes(change.patch).includes('+' + data))
      if (grouped) {
        equal(readFileSync(join(agent.workspacePath, 'web/README.md'), 'utf8'), 'Home source\n')
        const secondSetup = agent.setup?.repositories.find((one) => one.workspaceId === webId)
        equal(secondSetup?.exitCode, 7)
        equal(Buffer.from(secondSetup?.outputTail ?? []).toString(), 'web-failed')
        ok(readBytes((await agent.readPatch(tree, head, webId)).patch).includes('+second-setup'))
        await rejects(agent.readPatch(tree, head, 'ws_' + '8'.repeat(32)), /does not own/)
      }
      const response = await fetch('http://127.0.0.1:' + agent.toolPort + '/mcp', {
        headers: { Authorization: 'Bearer tool-token' },
        signal: AbortSignal.timeout(5000),
      })
      equal(await response.text(), 'workspace tools')
      await lead.stop()
      equal((await agent.stop()).outcome, AgentRunOutcome.STOPPED)
      equal(existsSync(agent.skillsPath), false)
      // Its end recorded, nothing asks for the run again: the worker takes its checkout away.
      for await (const _ of setInterval(25, undefined, { signal: AbortSignal.timeout(5_000) })) {
        if (!existsSync(agent.workspacePath)) break
      }
    }
  },
)

void test(
  'a reconnect needs the same journal and a confirmed stop before the folder can be started again',
  { timeout: 15_000 },
  async (t) => {
    const { pool, connect } = await fixture(t)
    const worker = connect()
    worker.send(hello())
    await worker.read()
    const pending = pool.start(workerId, placement)
    const start = await worker.read()
    ok(start?.case === 'start')
    const { runId } = start.value
    const interrupted = rejects(pending, /closed/)
    worker.call.cancel()
    await interrupted
    const changed = connect()
    changed.send(hello(workerId, 'wjn_' + 'a'.repeat(32)))
    await rejects(changed.read(), { code: status.PERMISSION_DENIED })
    const resumed = connect()
    resumed.send(hello())
    equal((await resumed.read())?.case, 'hello')
    const recovery = await resumed.read()
    ok(recovery?.case === 'reconcile')
    equal(recovery.value.workspaceId, folderId)
    equal(recovery.value.runId, runId)
    await rejects(pool.start(workerId, placement), /already running/)
    resumed.send({
      case: 'exit',
      value: { $typeName: 'althar.worker.v1.AgentRunExit', problem: '', workerBusy: false, runId, outcome: AgentRunOutcome.STOPPED },
    })
    equal(await resumed.read(), undefined)
    const reconnected = connect()
    reconnected.send(hello())
    equal((await reconnected.read())?.case, 'hello')
    equal(pool.list(projectId)[0]?.busy, false)
    reconnected.call.cancel()
  },
)

void test(
  'the native worker keeps a task’s folder for a command after its lead stops, and takes a lead again',
  { timeout: 25_000, skip: process.platform !== 'linux' || process.env.ALTHAR_TEST_SYSTEMD !== '1' },
  async (t) => {
    const { root, pool, home, path } = await fixture(t)
    const folders = join(root, 'workspaces')
    mkdirSync(folders, { mode: 0o700 })
    const repo = join(root, 'repo')
    mkdirSync(repo)
    const git = (...args: string[]) =>
      execFileSync('/usr/bin/git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd: repo })
        .toString()
        .trim()
    git('init', '--quiet', '-b', 'main')
    writeFileSync(join(repo, 'README.md'), 'Home source\n')
    git('add', 'README.md')
    git('commit', '--quiet', '-m', 'Base')
    const head = git('rev-parse', 'HEAD')
    const tree = git('rev-parse', 'HEAD^{tree}')
    git('update-ref', 'refs/althar/worker-snapshot', git('commit-tree', tree, '-p', head, '-m', 'Snapshot'))
    const archive = join(root, 'checkout.bundle')
    git('bundle', 'create', archive, 'refs/althar/worker-snapshot')
    const bundle = readFileSync(archive)
    const checkout = {
      size: bundle.length,
      head,
      sha256: createHash('sha256').update(bundle).digest(),
      contents: async function* () {
        yield bundle
      },
    }
    const tools = createServer((_request, response) => response.end('workspace tools'))
    tools.listen(0, '127.0.0.1')
    await once(tools, 'listening')
    t.after(() => {
      tools.close()
      tools.closeAllConnections()
    })
    // Its agents echo what they're told, and say nothing until then.
    const config = join(root, 'agent-config')
    writeFileSync(config, [folders, [projectId, providerId, '/usr/bin/cat'].join('\t'), ''].join('\n'), { mode: 0o600 })
    const child = spawn(
      native,
      [
        'https://localhost:' + home.port,
        workspaceId,
        workerId,
        path('home-ca.pem'),
        path('enrolled.pem'),
        path('enrolled.key'),
        join(root, 'journal'),
        '--agent-config',
        config,
        '--watch',
      ],
      { env: { ...process.env, HOME: root }, stdio: ['ignore', 'ignore', 'pipe'] },
    )
    let stderr = ''
    child.stderr.on('data', (chunk: Buffer) => (stderr = (stderr + chunk.toString()).slice(-4096)))
    t.after(async () => {
      if (child.exitCode !== null || child.signalCode !== null) return
      const done = once(child, 'exit')
      child.kill('SIGTERM')
      await done
    })
    for await (const _ of setInterval(30, undefined, { signal: AbortSignal.timeout(8000) })) {
      if (child.exitCode !== null) throw new Error(stderr)
      if (pool.list(projectId).some((slot) => !slot.busy)) break
    }
    const run = await pool.start(workerId, folderOnly, {
      checkout,
      toolPort: (tools.address() as AddressInfo).port,
      setup: { directory: '', commands: ['printf ready'] },
    })
    run.output.resume()
    ok(run.startHelper !== undefined && run.readFile !== undefined)
    const lead = async (id: string) => {
      let heard!: (bytes: Uint8Array) => void
      const spoken = new Promise<Uint8Array>((resolve) => {
        heard = resolve
      })
      const started = await run.startHelper!({ id, directory: '', providerId, output: heard })
      await started.write!(Buffer.from('lead in the shared folder'))
      equal(Buffer.from(await spoken).toString(), 'lead in the shared folder')
      return started
    }
    // A lead in the task's folder, and a command the person runs in the same folder.
    const first = await lead('proc_' + 'a'.repeat(32))
    const command = await run.startCommand({
      id: 'proc_' + 'b'.repeat(32),
      directory: '',
      command: 'while :; do echo tick >> ticks.log; sleep 0.1; done',
      output: () => undefined,
    })
    // None until the command first ticks: the worker has no ticks.log to send before then.
    const ticks = () =>
      run.readFile!('ticks.log').then(
        (file) => Buffer.from(file.bytes).toString().split('\n').length,
        (error: unknown) => {
          if (error instanceof Error && error.message === 'The file is unavailable in this worker checkout.') return 0
          throw error
        },
      )
    for await (const _ of setInterval(50, undefined, { signal: AbortSignal.timeout(5000) })) if ((await ticks()) > 2) break
    // The lead stops: the folder stays, and the command goes on in it.
    await first.stop()
    await first.exit
    ok(run.ownsRun(), stderr)
    const before = await ticks()
    for await (const _ of setInterval(50, undefined, { signal: AbortSignal.timeout(5000) })) if ((await ticks()) > before + 2) break
    // What it did comes back while the folder is open, as at a turn's end.
    const changed = await run.readPatch(tree, head)
    ok(sizeOfBytes(changed.patch) > 0)
    changed.release?.()
    // A canvas's version goes in its folder, with what keeps it out of the lead's commits, and still comes back with
    // the folder's work (DEV-309).
    ok(run.writeFile !== undefined)
    await run.writeFile('.althar/canvases/.gitignore', Buffer.from('*\n'))
    await run.writeFile('.althar/canvases/flow/index.html', Buffer.from('<p>v1</p>'))
    await rejects(run.writeFile('README.md', Buffer.from('not under .althar')), /can’t take this file/)
    equal(Buffer.from((await run.readFile('.althar/canvases/flow/index.html')).bytes).toString(), '<p>v1</p>')
    const withCanvas = await run.readPatch(tree, head)
    ok(readBytes(withCanvas.patch).toString().includes('.althar/canvases/flow/index.html'))
    withCanvas.release?.()
    // A lead started again joins the same folder, beside the command.
    const again = await lead('proc_' + 'c'.repeat(32))
    await again.stop()
    await command.stop()
    equal((await command.exit).outcome, AgentRunOutcome.STOPPED)
    equal((await run.stop()).outcome, AgentRunOutcome.STOPPED)
  },
)

/**
 * A relay between a worker and its workspace, as a network between them: it can be cut (`drop`), or go silent (`stall`),
 * carrying nothing and closing nothing.
 */
const relayTo = async (t: { after: (done: () => void) => void }, workspacePort: number) => {
  const sockets = new Set<Socket>()
  const pairs = new Set<readonly [Socket, Socket]>()
  const relay = createTcpServer((inbound) => {
    const outbound = connectTcp(workspacePort, '127.0.0.1')
    const pair = [inbound, outbound] as const
    sockets.add(inbound)
    sockets.add(outbound)
    pairs.add(pair)
    inbound.pipe(outbound)
    outbound.pipe(inbound)
    const close = () => {
      inbound.destroy()
      outbound.destroy()
      sockets.delete(inbound)
      sockets.delete(outbound)
      pairs.delete(pair)
    }
    for (const socket of [inbound, outbound]) {
      socket.on('error', close)
      socket.on('close', close)
    }
  })
  relay.listen(0, '127.0.0.1')
  await once(relay, 'listening')
  const drop = () => {
    for (const socket of sockets) socket.destroy()
  }
  const stall = () => {
    for (const [inbound, outbound] of pairs) {
      inbound.unpipe(outbound)
      outbound.unpipe(inbound)
      inbound.pause()
      outbound.pause()
    }
    pairs.clear()
  }
  t.after(() => {
    drop()
    relay.close()
  })
  return { port: (relay.address() as AddressInfo).port, drop, stall }
}

void test(
  'the native worker keeps a lead, a command and a terminal going through a dropped connection, and the workspace takes them up again where they were',
  { timeout: 70_000, skip: process.platform !== 'linux' || process.env.ALTHAR_TEST_SYSTEMD !== '1' },
  async (t) => {
    const { root, pool, home, path } = await fixture(t)
    const folders = join(root, 'workspaces')
    mkdirSync(folders, { mode: 0o700 })
    const repo = join(root, 'repo')
    mkdirSync(repo)
    const git = (...args: string[]) =>
      execFileSync('/usr/bin/git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd: repo })
        .toString()
        .trim()
    git('init', '--quiet', '-b', 'main')
    writeFileSync(join(repo, 'README.md'), 'Home source\n')
    git('add', 'README.md')
    git('commit', '--quiet', '-m', 'Base')
    const head = git('rev-parse', 'HEAD')
    git('update-ref', 'refs/althar/worker-snapshot', git('commit-tree', git('rev-parse', 'HEAD^{tree}'), '-p', head, '-m', 'Snapshot'))
    const archive = join(root, 'checkout.bundle')
    git('bundle', 'create', archive, 'refs/althar/worker-snapshot')
    const bundle = readFileSync(archive)
    const checkout = {
      size: bundle.length,
      head,
      sha256: createHash('sha256').update(bundle).digest(),
      contents: async function* () {
        yield bundle
      },
    }
    const { port: relayPort, drop, stall } = await relayTo(t, home.port)
    // Its agents echo what they're told: the lead's conversation, as plain lines.
    const config = join(root, 'agent-config')
    writeFileSync(config, [folders, [projectId, providerId, '/usr/bin/cat'].join('\t'), ''].join('\n'), { mode: 0o600 })
    const child = spawn(
      native,
      [
        'https://localhost:' + relayPort,
        workspaceId,
        workerId,
        path('home-ca.pem'),
        path('enrolled.pem'),
        path('enrolled.key'),
        join(root, 'journal'),
        '--agent-config',
        config,
        '--watch',
      ],
      { env: { ...process.env, HOME: root }, stdio: ['ignore', 'ignore', 'pipe'] },
    )
    let stderr = ''
    child.stderr.on('data', (chunk: Buffer) => (stderr = (stderr + chunk.toString()).slice(-4096)))
    t.after(async () => {
      if (child.exitCode !== null || child.signalCode !== null) return
      const done = once(child, 'exit')
      child.kill('SIGTERM')
      await done
    })
    // Gives up saying why, with what the worker said, once `ms` has gone.
    const until = async (done: () => boolean, why: string, ms = 8000) => {
      for (const by = Date.now() + ms; Date.now() < by; await delay(30)) {
        if (child.exitCode !== null) throw new Error(stderr)
        if (done()) return
      }
      throw new Error(`${why}\n${stderr}`)
    }
    await until(() => pool.list(projectId).some((slot) => !slot.busy), 'The worker never connected')
    // The task's folder, its worker's, and its lead at work in it, a command and a terminal beside it.
    const folder = await pool.start(workerId, folderOnly, { checkout })
    folder.output.resume()
    let heard = ''
    const lead = await folder.startHelper!({
      id: 'proc_' + 'd'.repeat(32),
      directory: '',
      providerId,
      output: (bytes) => void (heard += Buffer.from(bytes).toString()),
    })
    let ended = false
    void lead.exit.then(
      () => (ended = true),
      () => (ended = true),
    )
    await lead.write!(Buffer.from('a prompt\n'))
    await until(() => heard === 'a prompt\n', 'The lead never answered')
    // A command that counts, a line each tenth of a second.
    let counted = ''
    const counter = await folder.startCommand({
      id: 'proc_' + 'e'.repeat(32),
      directory: '',
      command: 'i=0; while :; do i=$((i+1)); echo $i; sleep 0.1; done',
      output: (bytes) => void (counted += Buffer.from(bytes).toString()),
    })
    let counterEnded = false
    void counter.exit.then(
      () => (counterEnded = true),
      () => (counterEnded = true),
    )
    // A terminal, its shell echoing what it is typed.
    let shown = ''
    const fronts: string[] = []
    ok(folder.startTerminal !== undefined)
    const terminal = await folder.startTerminal({
      id: 'proc_' + 'f'.repeat(32),
      directory: '',
      cols: 80,
      rows: 24,
      output: (bytes) => void (shown += Buffer.from(bytes).toString()),
      front: (name) => void fronts.push(name),
    })
    let terminalEnded = false
    void terminal.exit.then(
      () => (terminalEnded = true),
      () => (terminalEnded = true),
    )
    await terminal.write(Buffer.from('echo before-$((6*7))\n'))
    await until(() => shown.includes('before-42'), `The terminal never answered: ${JSON.stringify(shown)}`)
    await until(() => counted.split('\n').length > 3, 'The command never counted')

    // Mid-turn, the connection drops. All three go on there; what they are told meanwhile waits for the worker.
    drop()
    await until(() => folder.away?.() === true, 'The workspace never saw the connection drop')
    const countedBefore = counted
    await lead.write!(Buffer.from('said while away\n'))
    terminal.resize(100, 30)
    await terminal.write(Buffer.from('echo away-$((6*7)) $(stty size)\n'))
    equal(ended, false)

    // The worker connects again by itself, and the workspace takes the folder up again, each in it where it was.
    await until(() => folder.away?.() === false, 'The workspace never took the folder up again', 20_000)
    await until(() => heard === 'a prompt\nsaid while away\n', `The lead lost its conversation: ${JSON.stringify(heard)}`)
    await lead.write!(Buffer.from('and after\n'))
    await until(() => heard.endsWith('and after\n'), 'The lead stopped answering after the drop')
    // What the terminal was typed while away ran at the size it was given meanwhile.
    await until(() => shown.includes('away-42 30 100'), `The terminal lost what it was typed: ${JSON.stringify(shown)}`)
    // The command counted on through the drop, with no gap in what came back.
    await until(() => counted.length > countedBefore.length + 20, 'The command stopped counting after the drop')
    const numbers = counted
      .split('\n')
      .filter((line) => line !== '')
      .map(Number)
    deepEqual(
      numbers,
      numbers.map((_, index) => index + 1),
    )
    equal(ended || counterEnded || terminalEnded, false)
    ok(folder.ownsRun())

    // The connection goes silent, nothing carried and nothing closed. The worker's heartbeat goes unanswered, and in
    // fifteen seconds it gives the connection up and connects again, before HTTP/2's own keepalive would have noticed;
    // the workspace takes the folder up again on the new connection, each in it where it was.
    // A build ends meanwhile: what it said last, and how it ended, go into the silent connection and never reach the
    // workspace. The worker keeps both until its workspace says it has them, and says them again on its next connection.
    let built = ''
    const build = await folder.startCommand({
      id: 'proc_' + '9'.repeat(32),
      directory: '',
      command: 'while [ ! -e go ]; do sleep 0.05; done; echo built; exit 7',
      output: (bytes) => void (built += Buffer.from(bytes).toString()),
    })
    const stalled = Date.now()
    const countedStalled = counted.length
    stall()
    writeFileSync(join(folder.workspacePath, 'go'), '')
    await lead.write!(Buffer.from('said while silent\n'))
    await until(() => heard.endsWith('said while silent\n'), 'The lead lost what it was told while the connection was silent', 30_000)
    const tookUp = Date.now() - stalled
    t.diagnostic(`Taken up again ${tookUp} ms after the connection went silent`)
    ok(tookUp < 24_000, `Taken up again after ${tookUp} ms`)
    ok(stderr.includes("didn't answer its worker's heartbeat"), stderr)
    await until(() => counted.length > countedStalled + 20, 'The command stopped counting after the silence')
    const counts = counted
      .split('\n')
      .filter((line) => line !== '')
      .map(Number)
    deepEqual(
      counts,
      counts.map((_, index) => index + 1),
    )
    await terminal.write(Buffer.from('echo after-$((6*7))\n'))
    await until(() => shown.includes('after-42'), `The terminal stopped answering: ${JSON.stringify(shown.slice(-200))}`)
    const result = await build.exit
    deepEqual([result.outcome, result.exitCode, built], [AgentRunOutcome.EXITED, 7, 'built\n'])
    equal(ended || counterEnded || terminalEnded, false)
    ok(folder.ownsRun())

    // Only the person stopping them stops them.
    await lead.stop()
    equal((await lead.exit).outcome, AgentRunOutcome.STOPPED)
    await counter.stop()
    equal((await counter.exit).outcome, AgentRunOutcome.STOPPED)
    await terminal.stop()
    equal((await folder.stop()).outcome, AgentRunOutcome.STOPPED)
  },
)

void test(
  'the native worker checks it can fetch a repository, and makes a task’s folder from its code host with nothing sent',
  { timeout: 25_000, skip: process.platform !== 'linux' || process.env.ALTHAR_TEST_SYSTEMD !== '1' },
  async (t) => {
    const { root, pool, home, path } = await fixture(t)
    const folders = join(root, 'workspaces')
    mkdirSync(folders, { mode: 0o700 })
    // The code host: a repository with main at a commit, which the worker reaches by its address.
    const host = join(root, 'host')
    mkdirSync(host)
    const git = (...args: string[]) =>
      execFileSync('/usr/bin/git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd: host })
        .toString()
        .trim()
    git('init', '--quiet', '-b', 'main')
    writeFileSync(join(host, 'README.md'), 'From the code host\n')
    git('add', 'README.md')
    git('commit', '--quiet', '-m', 'Published')
    const head = git('rev-parse', 'HEAD')
    const url = `file://${host}`
    const config = join(root, 'agent-config')
    writeFileSync(config, [folders, [projectId, providerId, '/usr/bin/cat'].join('\t'), ''].join('\n'), { mode: 0o600 })
    const child = spawn(
      native,
      [
        'https://localhost:' + home.port,
        workspaceId,
        workerId,
        path('home-ca.pem'),
        path('enrolled.pem'),
        path('enrolled.key'),
        join(root, 'journal'),
        '--agent-config',
        config,
        '--watch',
      ],
      { env: { ...process.env, HOME: root }, stdio: ['ignore', 'ignore', 'pipe'] },
    )
    let stderr = ''
    child.stderr.on('data', (chunk: Buffer) => (stderr = (stderr + chunk.toString()).slice(-4096)))
    t.after(async () => {
      if (child.exitCode !== null || child.signalCode !== null) return
      const done = once(child, 'exit')
      child.kill('SIGTERM')
      await done
    })
    for await (const _ of setInterval(30, undefined, { signal: AbortSignal.timeout(8000) })) {
      if (child.exitCode !== null) throw new Error(stderr)
      if (pool.list(projectId).some((slot) => !slot.busy)) break
    }
    ok(pool.history(workerId, projectId)?.fetches, stderr)
    // Its check: git ls-remote, git's words where it can't. A sign-in lent goes only to an HTTP(S) host, never to a folder
    // like this one, and takes nothing away (apps/worker's agent_remote.rs tests it against a host that asks for one).
    const lent = 'Authorization: Basic eDp5'
    deepEqual(await pool.checkRepository(workerId, url), { fetches: true })
    deepEqual(await pool.checkRepository(workerId, url, lent), { fetches: true })
    const refused = await pool.checkRepository(workerId, `file://${join(root, 'nowhere')}`)
    ok(!refused.fetches && /does not appear to be a git repository|not found/iu.test(refused.problem), JSON.stringify(refused))
    // The task's folder, from the host alone: nothing sent, its head the host's, origin there for its leads to fetch.
    const folder = await pool.start(workerId, folderOnly, {
      checkout: {
        size: 0,
        head,
        // Nothing sent: the digest of nothing.
        sha256: createHash('sha256').digest(),
        remote: { url, have: [head], header: lent },
        contents: async function* () {},
      },
    })
    folder.output.resume()
    let said = ''
    const command = await folder.startCommand({
      id: 'proc_' + 'f'.repeat(32),
      directory: '',
      // What it lent was for the fetch alone: nothing of it is kept in the folder's git.
      command:
        'cat README.md; git rev-parse HEAD; git remote get-url origin; git rev-parse origin/main; git config --get-regexp extraheader || true',
      output: (bytes) => void (said += Buffer.from(bytes).toString()),
    })
    await command.exit
    equal(said.trim(), ['From the code host', head, url, head].join('\n'), stderr)
    equal((await folder.stop()).outcome, AgentRunOutcome.STOPPED)
  },
)

void test(
  'the native worker keeps a task’s folder for the task: opened again in place, what the workspace never had set aside, its setup run until it passes, a reviewer in a copy beside it, and the branch pushed from it',
  { timeout: 60_000, skip: process.platform !== 'linux' || process.env.ALTHAR_TEST_SYSTEMD !== '1' },
  async (t) => {
    const { root, pool, home, path } = await fixture(t)
    const folders = join(root, 'workspaces')
    mkdirSync(folders, { mode: 0o700 })
    // The code host: main at a commit, which the worker fetches the task from, and pushes its branch to.
    const host = join(root, 'host')
    mkdirSync(host)
    const git = (...args: string[]) =>
      execFileSync('/usr/bin/git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd: host })
        .toString()
        .trim()
    git('init', '--quiet', '-b', 'main')
    writeFileSync(join(host, 'README.md'), 'From the code host\n')
    // What its setup counts its runs in, which Git ignores.
    writeFileSync(join(host, '.gitignore'), 'setup.log\n')
    git('add', 'README.md', '.gitignore')
    git('commit', '--quiet', '-m', 'Published')
    const head = git('rev-parse', 'HEAD')
    const url = `file://${host}`
    // Its lead echoes; its reviewer says what is in the folder it starts in.
    const config = join(root, 'agent-config')
    writeFileSync(
      config,
      [folders, [projectId, providerId, '/usr/bin/cat'].join('\t'), [projectId, 'reviewer', '/usr/bin/ls'].join('\t'), ''].join('\n'),
      { mode: 0o600 },
    )
    const child = spawn(
      native,
      [
        'https://localhost:' + home.port,
        workspaceId,
        workerId,
        path('home-ca.pem'),
        path('enrolled.pem'),
        path('enrolled.key'),
        join(root, 'journal'),
        '--agent-config',
        config,
        '--watch',
      ],
      { env: { ...process.env, HOME: root }, stdio: ['ignore', 'ignore', 'pipe'] },
    )
    let stderr = ''
    child.stderr.on('data', (chunk: Buffer) => (stderr = (stderr + chunk.toString()).slice(-4096)))
    t.after(async () => {
      if (child.exitCode !== null || child.signalCode !== null) return
      const done = once(child, 'exit')
      child.kill('SIGTERM')
      await done
    })
    for await (const _ of setInterval(30, undefined, { signal: AbortSignal.timeout(8000) })) {
      if (child.exitCode !== null) throw new Error(stderr)
      if (pool.list(projectId).some((slot) => !slot.busy)) break
    }
    ok(
      pool.connected().some((one) => one.workerId === workerId && one.keepsTaskFolders === true),
      stderr,
    )
    deepEqual(await pool.keepFolders(workerId, [projectId], [{ projectId, folderId }]), { dropped: [], torn: [] })
    const fromHost = {
      size: 0,
      head,
      sha256: createHash('sha256').digest(),
      remote: { url, have: [head] },
      contents: async function* () {},
    }
    // Its setup passes only the second time it runs.
    const setup = { directory: '', commands: ['echo ran >> setup.log; [ "$(wc -l < setup.log)" -ge 2 ]'] }
    // Its teardown says, outside the folder, where it ran and with which stack: the third start's, the latest, is the one kept.
    const torn = join(root, 'torn')
    const teardownOf = (said: string) => ({ directory: '', commands: [`echo "${said} $PWD $COMPOSE_PROJECT_NAME" > ${torn}`] })
    const open = (known?: string[]) =>
      pool.start(workerId, folderOnly, {
        checkout: { ...fromHost, ...(known === undefined ? {} : { known }) },
        keep: true,
        taskFolder: true,
        setup,
        teardown: teardownOf('earlier'),
      })
    let commands = 0
    const run = async (folder: Awaited<ReturnType<typeof open>>, command: string) => {
      let said = ''
      commands += 1
      const started = await folder.startCommand({
        id: 'proc_' + commands.toString(16).padStart(32, '0'),
        directory: '',
        command,
        output: (bytes) => void (said += Buffer.from(bytes).toString()),
      })
      const exit = await started.exit
      equal(exit.exitCode, 0, `${command}: ${said}\n${stderr}`)
      return said.trim()
    }

    // Made from the code host, the first time: its setup ran, and didn't pass.
    const first = await open()
    first.output.resume()
    ok(first.kept !== true)
    ok(first.workspacePath.endsWith(`${folderId}.task`), first.workspacePath)
    equal(first.setup?.exitCode, 1)
    // Its lead's work there that never came back, as a crash or a forced stop leaves it: a change, and a new file.
    await run(first, 'echo changed there > README.md; echo only there > lost.txt')
    equal((await first.stop()).outcome, AgentRunOutcome.STOPPED)

    // Opened again, in place: the setup that didn't pass runs again, and what the workspace never had is set aside first.
    const second = await open([head])
    second.output.resume()
    equal(second.workspacePath, first.workspacePath)
    ok(second.kept !== true)
    equal(second.setup?.exitCode, 0)
    equal(second.setAside?.length, 1, stderr)
    equal(second.setAside?.[0]?.runId, second.runId)
    const aside = second.setAside?.[0]?.commit ?? ''
    equal(
      await run(
        second,
        `cat README.md; test ! -e lost.txt && echo gone; git show ${aside}:lost.txt; git show ${aside}:README.md; git rev-parse refs/althar/set-aside/${second.runId}; wc -l < setup.log`,
      ),
      ['From the code host', 'gone', 'only there', 'changed there', aside, '2'].join('\n'),
    )
    // The workspace, once it has it, deletes it there: until then each start says it again.
    await run(second, `git update-ref -d refs/althar/set-aside/${second.runId} ${aside}`)
    // Its reviewer starts in a copy of its own beside it, of what the round reads: not the folder, which has what its
    // setup made.
    ok(second.startHelper !== undefined)
    let listed = ''
    const reviewer = await second.startHelper({
      id: 'proc_' + 'e'.repeat(32),
      directory: '',
      providerId: 'reviewer',
      checkout: fromHost,
      output: (bytes) => void (listed += Buffer.from(bytes).toString()),
    })
    await reviewer.exit
    equal(listed.trim(), 'README.md', stderr)
    equal(await run(second, 'ls'), ['README.md', 'setup.log'].join('\n'))
    // The task's branch goes up from the folder: a commit its lead made there, which only the folder has.
    const made = await run(
      second,
      'echo pushed > pushed.txt; git add pushed.txt; git -c user.name=Lead -c user.email=lead@althar.test commit -qm Pushed; git rev-parse HEAD',
    )
    ok(second.pushBranch !== undefined)
    await second.pushBranch({ url, commit: made, branch: 'althar/kept' })
    equal(git('rev-parse', 'refs/heads/althar/kept'), made)
    equal((await second.stop()).outcome, AgentRunOutcome.STOPPED)

    // Opened a third time, at its commit as the workspace has it now: set up already, so its setup doesn't run, and nothing is
    // set aside, nor still to take.
    const third = await pool.start(workerId, folderOnly, {
      checkout: { ...fromHost, head: made, remote: { url, have: [made] }, known: [made] },
      keep: true,
      taskFolder: true,
      setup,
      teardown: teardownOf('latest'),
    })
    third.output.resume()
    equal(third.kept, true)
    equal(third.setup, undefined)
    deepEqual(third.setAside ?? [], [])
    equal(await run(third, 'wc -l < setup.log; cat pushed.txt'), ['2', 'pushed'].join('\n'))
    // What runs there has the folder's own Compose stack, named for it.
    equal(await run(third, 'echo "$COMPOSE_PROJECT_NAME"'), folderId)
    // Its teardown is kept beside it, never in it, where its agents reach.
    equal(await run(third, 'ls -A .. | grep teardown'), `.${folderId}.teardown`)
    const folder = realpathSync(third.workspacePath)
    equal((await third.stop()).outcome, AgentRunOutcome.STOPPED)
    ok(!existsSync(torn))

    // Let go, it is torn down first, with the teardown the latest start sent, in its folder with its stack, and says so.
    const letGo = await pool.keepFolders(workerId, [projectId], [])
    deepEqual(letGo.dropped, [{ projectId, folderId }])
    deepEqual(
      letGo.torn.map(({ folderId: folder, repositories }) => ({
        folder,
        codes: repositories.map(({ code, timedOut }) => [code, timedOut]),
      })),
      [{ folder: folderId, codes: [[0, false]] }],
    )
    equal(readFileSync(torn, 'utf8').trim(), `latest ${folder} ${folderId}`)
    ok(!existsSync(folder))
  },
)

/** A checkout of a project with one commit, as the workspace sends a task's folder: its worker snapshot's bundle. */
const snapshotCheckout = (root: string) => {
  const repo = join(root, 'repo')
  mkdirSync(repo)
  const git = (...args: string[]) =>
    execFileSync('/usr/bin/git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd: repo })
      .toString()
      .trim()
  git('init', '--quiet', '-b', 'main')
  writeFileSync(join(repo, 'README.md'), 'Home source\n')
  git('add', 'README.md')
  git('commit', '--quiet', '-m', 'Base')
  const head = git('rev-parse', 'HEAD')
  git('update-ref', 'refs/althar/worker-snapshot', git('commit-tree', git('rev-parse', 'HEAD^{tree}'), '-p', head, '-m', 'Snapshot'))
  const archive = join(root, 'checkout.bundle')
  git('bundle', 'create', archive, 'refs/althar/worker-snapshot')
  const bundle = readFileSync(archive)
  return {
    size: bundle.length,
    head,
    sha256: createHash('sha256').update(bundle).digest(),
    contents: async function* () {
      yield bundle
    },
  }
}

void test(
  'the native worker keeps an idle task’s unpushed edit through an update and the next prompt',
  { timeout: 45_000, skip: process.platform !== 'linux' || process.env.ALTHAR_TEST_SYSTEMD !== '1' },
  async (t) => {
    const { root, pool, home, path } = await fixture(t, workspaceId, { many: true, release: '1.0.0' })
    // Its workspace names 1.0.0, the release the updater's stand-in below says it is on: asked for that, it's current.
    const folders = join(root, 'workspaces')
    mkdirSync(folders, { mode: 0o700 })
    const config = join(root, 'agent-config')
    // /tmp may be mounted noexec. Check the stand-in can run before putting it first on PATH.
    const bin = mkdtempSync(join(homedir(), '.althar-test-update-'))
    t.after(() => rmSync(bin, { recursive: true, force: true }))
    const agent = join(bin, 'agent')
    writeFileSync(agent, '#!/bin/sh\nread -r prompt\necho "$prompt"\npwd\ncat README.md\n', { mode: 0o755 })
    writeFileSync(config, [folders, [projectId, providerId, agent].join('\t'), ''].join('\n'), { mode: 0o600 })
    // Let the real worker ask its updater, without touching an installed service or downloading a release.
    const units = join(root, '.config/systemd/user')
    mkdirSync(units, { recursive: true })
    writeFileSync(join(units, 'althar-worker-update.service'), '')
    writeFileSync(
      join(bin, 'systemctl'),
      `#!/bin/sh
case "$*" in
  *althar-worker-update.service*) ;;
  *) exec /usr/bin/systemctl "$@" ;;
esac
case "$2" in
  start) cat /proc/sys/kernel/random/uuid > "$HOME/checked" ;;
  show) echo ActiveState=inactive; echo Result=success
        if test -f "$HOME/checked"; then echo InvocationID="$(cat "$HOME/checked")"; fi ;;
esac
`,
      { mode: 0o755 },
    )
    execFileSync(join(bin, 'systemctl'), ['--user', 'show', 'althar-worker-update.service'], { env: { HOME: root } })
    writeFileSync(
      join(bin, 'journalctl'),
      `#!/bin/sh
echo '{"step":"update","state":"current","version":"1.0.0"}'
`,
      { mode: 0o755 },
    )
    const child = spawn(
      native,
      [
        'https://localhost:' + home.port,
        workspaceId,
        workerId,
        path('home-ca.pem'),
        path('enrolled.pem'),
        path('enrolled.key'),
        join(root, 'journal'),
        '--agent-config',
        config,
        '--watch',
      ],
      {
        env: { ...process.env, HOME: root, XDG_CONFIG_HOME: join(root, '.config'), PATH: bin + ':' + process.env.PATH },
        stdio: ['ignore', 'ignore', 'pipe'],
      },
    )
    let stderr = ''
    child.stderr.on('data', (chunk: Buffer) => (stderr = (stderr + chunk.toString()).slice(-4096)))
    t.after(async () => {
      if (child.exitCode !== null || child.signalCode !== null) return
      const done = once(child, 'exit')
      child.kill('SIGTERM')
      await done
    })
    const until = async (done: () => boolean) => {
      for (const by = Date.now() + 10_000; Date.now() < by; await delay(30)) {
        if (done()) return
      }
      throw new Error(`Worker update ${JSON.stringify(pool.updateOf(workerId))}\n${stderr}`)
    }
    await until(() => pool.list(projectId).some((slot) => !slot.busy))
    const folder = await pool.start(workerId, folderOnly, { checkout: snapshotCheckout(root), keep: true, taskFolder: true })
    folder.output.resume()
    const edit = await folder.startCommand({
      id: 'proc_' + '1'.repeat(32),
      directory: '',
      command: 'echo unpushed > README.md',
      output: () => undefined,
    })
    equal((await edit.exit).exitCode, 0)
    ok(pool.update(workerId))
    equal(pool.updateOf(workerId)?.state, 'waiting')
    folder.release!()
    ok(folder.away!())
    await until(() => pool.updateOf(workerId)?.state === 'current' && folder.ownsRun())
    let heard = ''
    const next = await folder.startHelper!({
      id: 'proc_' + '2'.repeat(32),
      directory: '',
      providerId,
      output: (bytes) => void (heard += Buffer.from(bytes).toString()),
    })
    await next.write!(Buffer.from('Read the edit\n'))
    equal((await next.exit).exitCode, 0)
    equal(heard, `Read the edit\n${folder.workspacePath}\nunpushed\n`)
    equal((await folder.stop()).outcome, AgentRunOutcome.STOPPED)
  },
)

void test(
  'the native worker takes up a folder with more commands and terminals than frames name, each where it was',
  { timeout: 180_000, skip: process.platform !== 'linux' || process.env.ALTHAR_TEST_SYSTEMD !== '1' },
  async (t) => {
    const { root, pool, home, path } = await fixture(t)
    const folders = join(root, 'workspaces')
    mkdirSync(folders, { mode: 0o700 })
    const checkout = snapshotCheckout(root)
    const { port, drop } = await relayTo(t, home.port)
    // Three MCP servers of the project's, each at a path near as long as the worker takes one: its ready says them all, in
    // most of a frame, and its taking up says them again.
    const servers = join(root, 'mcp', ...Array.from({ length: 4 }, () => 'd'.repeat(240)))
    mkdirSync(servers, { recursive: true })
    const mcp = ['one', 'two', 'six'].map((name) => {
      const executable = join(servers, `mcp-${name}`)
      writeFileSync(executable, readFileSync('/usr/bin/true'), { mode: 0o755 })
      return ['mcp', projectId, name, executable].join('\t')
    })
    const config = join(root, 'agent-config')
    writeFileSync(config, [folders, [projectId, providerId, '/usr/bin/cat'].join('\t'), ...mcp, ''].join('\n'), { mode: 0o600 })
    const child = spawn(
      native,
      [
        'https://localhost:' + port,
        workspaceId,
        workerId,
        path('home-ca.pem'),
        path('enrolled.pem'),
        path('enrolled.key'),
        join(root, 'journal'),
        '--agent-config',
        config,
        '--watch',
      ],
      { env: { ...process.env, HOME: root }, stdio: ['ignore', 'ignore', 'pipe'] },
    )
    let stderr = ''
    child.stderr.on('data', (chunk: Buffer) => (stderr = (stderr + chunk.toString()).slice(-4096)))
    t.after(async () => {
      if (child.exitCode !== null || child.signalCode !== null) return
      const done = once(child, 'exit')
      child.kill('SIGTERM')
      await done
    })
    // Gives up saying why, with what the worker said, once `ms` has gone.
    const until = async (done: () => boolean, why: string, ms = 8000) => {
      for (const by = Date.now() + ms; Date.now() < by; await delay(30)) {
        if (child.exitCode !== null) throw new Error(stderr)
        if (done()) return
      }
      throw new Error(`${why}\n${stderr}`)
    }
    await until(() => pool.list(projectId).some((slot) => !slot.busy), 'The worker never connected')
    const folder = await pool.start(workerId, folderOnly, { checkout })
    folder.output.resume()
    deepEqual(
      folder.localMcp?.map(({ name, executable }) => [name, executable.length > 1000]),
      ['one', 'two', 'six'].map((name) => [name, true]),
    )
    // A hundred and forty commands in the folder, each saying its name once it is told to, and twenty terminals, each of
    // whose size the workspace says again as it takes them up, more frames at once than gRPC holds unread: more than two frames
    // of the workspace's names, and five full frames of the worker's, the last of which once said its MCP servers too, past
    // what a frame holds. Started ten at a time, as the worker starts each's unit in turn, and a unit waits only so long.
    const ids = Array.from({ length: 140 }, (_, at) => 'proc_' + (at + 1).toString(16).padStart(32, '0'))
    const shells = Array.from({ length: 20 }, (_, at) => 'proc_e' + (at + 1).toString(16).padStart(31, '0'))
    const said = new Map<string, string>()
    const shown = new Map<string, string>()
    const failed = (error: unknown) => {
      throw new Error(`${String(error)}\n${stderr}`)
    }
    const commands = []
    for (let at = 0; at < ids.length; at += 10)
      commands.push(
        ...(await Promise.all(
          ids.slice(at, at + 10).map((id) =>
            folder.startCommand({
              id,
              directory: '',
              command: `while [ ! -e go ]; do sleep 0.2; done; echo ${id}; sleep 600`,
              output: (bytes) => void said.set(id, (said.get(id) ?? '') + Buffer.from(bytes).toString()),
            }),
          ),
        ).catch(failed)),
      )
    ok(folder.startTerminal !== undefined)
    const terminals = await Promise.all(
      shells.map((id) =>
        folder.startTerminal!({
          id,
          directory: '',
          cols: 80,
          rows: 24,
          output: (bytes) => void shown.set(id, (shown.get(id) ?? '') + Buffer.from(bytes).toString()),
          front: () => undefined,
        }),
      ),
    ).catch(failed)
    let ended = 0
    for (const one of [...commands, ...terminals])
      void one.exit.then(
        () => void ended++,
        () => void ended++,
      )
    // The connection drops; the worker connects again, and the workspace takes the folder up with all of them, in frames.
    drop()
    await until(() => folder.away?.() === true, 'The workspace never saw the connection drop')
    for (const terminal of terminals) terminal.resize(100, 30)
    await until(() => folder.away?.() === false, 'The workspace never took the folder up again', 30_000)
    writeFileSync(join(folder.workspacePath, 'go'), '')
    await until(() => ids.every((id) => said.get(id) === `${id}\n`), `Not every command spoke: ${said.size} did`, 30_000)
    await Promise.all(terminals.map((terminal, at) => terminal.write(Buffer.from(`echo shell-${at}-$((6*7))\n`))))
    await until(
      () => shells.every((id, at) => (shown.get(id) ?? '').includes(`shell-${at}-42`)),
      'Not every terminal answered after it was taken up',
      20_000,
    )
    equal(ended, 0)
    equal((await folder.stop()).outcome, AgentRunOutcome.STOPPED)
  },
)

void test(
  'the native worker restarted under a lead mid-turn sends its edits back before its folder goes',
  { timeout: 40_000, skip: process.platform !== 'linux' || process.env.ALTHAR_TEST_SYSTEMD !== '1' },
  async (t) => {
    const { root, pool, home, path } = await fixture(t)
    const folders = join(root, 'workspaces')
    mkdirSync(folders, { mode: 0o700 })
    const repo = join(root, 'repo')
    mkdirSync(repo)
    const git = (...args: string[]) =>
      execFileSync('/usr/bin/git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd: repo })
        .toString()
        .trim()
    git('init', '--quiet', '-b', 'main')
    writeFileSync(join(repo, 'README.md'), 'Home source\n')
    git('add', 'README.md')
    git('commit', '--quiet', '-m', 'Base')
    const head = git('rev-parse', 'HEAD')
    const tree = git('rev-parse', 'HEAD^{tree}')
    git('update-ref', 'refs/althar/worker-snapshot', git('commit-tree', tree, '-p', head, '-m', 'Snapshot'))
    const archive = join(root, 'checkout.bundle')
    git('bundle', 'create', archive, 'refs/althar/worker-snapshot')
    const bundle = readFileSync(archive)
    const checkout = {
      size: bundle.length,
      head,
      sha256: createHash('sha256').update(bundle).digest(),
      contents: async function* () {
        yield bundle
      },
    }
    // What the workspace kept of the folder: its checkout as sent. What came of it each time, and whether the folder was still
    // there. The first time its checkout lands (kept aside, say) but its canvases can't, as on a workspace whose disk is full:
    // the worker keeps the folder, and is asked again, for its canvases alone.
    const brought: Array<{ patches: Array<string>; heads: Array<string>; canvases: Array<string>; folderThere: boolean }> = []
    let workspacePath = ''
    pool.keepRuns({
      wants: () => undefined,
      taken: () => undefined,
      lost: () => undefined,
      bringBack: async () => ({
        asked: brought.length === 0 ? [{ folderId: '', directory: '', baseTree: tree, baseHead: head }] : [],
        canvases: true,
        take: async (came) => {
          if (came.kind !== 'whole') return false
          brought.push({
            patches: came.checkouts.map((one) => readBytes(one.patch).toString()),
            heads: came.checkouts.map((one) => one.head),
            canvases: [...(came.canvases ?? new Map<string, WorkerBytes>())].map(([at, bytes]) => `${at}: ${readBytes(bytes).toString()}`),
            folderThere: existsSync(workspacePath),
          })
          for (const one of came.checkouts) one.release()
          came.release?.()
          return brought.length > 1
        },
      }),
    })
    const config = join(root, 'agent-config')
    writeFileSync(config, [folders, [projectId, providerId, '/usr/bin/cat'].join('\t'), ''].join('\n'), { mode: 0o600 })
    const started = () => {
      const child = spawn(
        native,
        [
          'https://localhost:' + home.port,
          workspaceId,
          workerId,
          path('home-ca.pem'),
          path('enrolled.pem'),
          path('enrolled.key'),
          join(root, 'journal'),
          '--agent-config',
          config,
          '--watch',
        ],
        { env: { ...process.env, HOME: root }, stdio: ['ignore', 'ignore', 'pipe'] },
      )
      let stderr = ''
      child.stderr.on('data', (chunk: Buffer) => (stderr = (stderr + chunk.toString()).slice(-4096)))
      t.after(async () => {
        if (child.exitCode !== null || child.signalCode !== null) return
        const done = once(child, 'exit')
        child.kill('SIGTERM')
        await done
      })
      const until = async (done: () => boolean, why: string, ms = 8000) => {
        try {
          for await (const _ of setInterval(30, undefined, { signal: AbortSignal.timeout(ms) })) if (done()) return
        } catch {
          // Its time ran out: said below, with what the worker said.
        }
        throw new Error(`${why}\n${stderr}`)
      }
      return { child, until }
    }
    const first = started()
    await first.until(() => pool.list(projectId).some((slot) => !slot.busy), 'The worker never connected')
    const folder = await pool.start(workerId, { ...placement, providerId: '' }, { keep: true, checkout })
    folder.output.resume()
    workspacePath = folder.workspacePath
    let heard = ''
    const lead = await folder.startHelper!({
      id: 'proc_' + 'd'.repeat(32),
      directory: '',
      providerId,
      output: (bytes) => void (heard += Buffer.from(bytes).toString()),
    })
    await lead.write!(Buffer.from('a prompt\n'))
    await first.until(() => heard === 'a prompt\n', 'The lead never answered')
    // Mid-turn, the lead edits its checkout and draws a canvas; then the worker goes at once, as its computer restarts.
    writeFileSync(join(workspacePath, 'README.md'), 'Home source\nedited mid-turn on the worker\n')
    mkdirSync(join(workspacePath, '.althar/canvases/sketch'), { recursive: true })
    writeFileSync(join(workspacePath, '.althar/canvases/sketch/index.html'), '<p>drawn mid-turn</p>')
    const gone = once(first.child, 'exit')
    first.child.kill('SIGKILL')
    await gone
    await first.until(() => folder.away?.() === true || !folder.ownsRun(), 'The workspace never saw the worker go')
    // Back without the run: the edits come back, the folder still there. Not landed the first time, the folder stays, and
    // they come again as the worker reconnects; only once they landed does the folder go.
    const second = started()
    await second.until(() => brought.length > 0, 'Nothing came back', 20_000)
    ok(existsSync(workspacePath), 'The worker removed the folder before its changes landed')
    await second.until(() => brought.length > 1, 'The worker wasn’t asked again', 20_000)
    const [landed, retried] = brought
    equal(landed?.patches.length, 1)
    ok(landed?.patches[0]?.includes('+edited mid-turn on the worker'), landed?.patches[0])
    deepEqual(landed?.heads, [head])
    // Asked for its canvases alone, it sends them rather than a bare end, which would let them go with the folder.
    deepEqual(retried?.patches, [])
    for (const one of brought) {
      deepEqual(one.canvases, ['sketch/index.html: <p>drawn mid-turn</p>'])
      equal(one.folderThere, true)
    }
    await second.until(() => !existsSync(workspacePath), 'The worker kept the folder after its end was recorded')
    await second.until(() => pool.list(projectId).some((slot) => !slot.busy), 'The worker never came free again')
  },
)

const readyFrame = (runId: string, workspacePath = '/private/worker/workspace', toolsPort = 0): AgentWorkerFrame['payload'] => ({
  case: 'ready',
  value: {
    $typeName: 'althar.worker.v1.AgentRunReady',
    runId,
    workspacePath,
    toolsPort,
    skillsPath: '',
    mcpCommands: [],
    helpers: [],
    moreHelpers: false,
    kept: false,
    setAside: [],
  },
})
const newer = { sideBySide: true, manyCommands: true, terminals: true, folderFiles: true, folderRuns: true }

void test(
  'a worker that runs tasks side by side takes a start on each of its streams, and the next waits for its next stream',
  { timeout: 15_000 },
  async (t) => {
    const { pool, connect } = await fixture(t, workspaceId, { many: true })
    const first = connect()
    first.send(hello(workerId, journalId, true, false, false, false, false, newer))
    equal((await first.read())?.case, 'hello')
    const one = pool.start(workerId, placement)
    const started = await first.read()
    ok(started?.case === 'start')
    // It isn't busy: it takes another whenever it is asked.
    deepEqual(
      pool.list(projectId).map(({ busy, sideBySide, running }) => ({ busy, sideBySide, running })),
      [{ busy: false, sideBySide: true, running: 1 }],
    )
    // Its next stream opens as the first takes work: a start meanwhile waits for it, for another task's folder.
    const second = pool.start(workerId, { ...placement, folderId: 'ws_' + '7'.repeat(32) })
    const other = connect()
    other.send(hello(workerId, journalId, true, false, false, false, false, newer))
    equal((await other.read())?.case, 'hello')
    const alsoStarted = await other.read()
    ok(alsoStarted?.case === 'start')
    equal(alsoStarted.value.workspaceId, 'ws_' + '7'.repeat(32))
    first.send(readyFrame(started.value.runId))
    other.send(readyFrame(alsoStarted.value.runId, '/private/worker/other'))
    equal((await one).workspacePath, '/private/worker/workspace')
    equal((await second).workspacePath, '/private/worker/other')
    equal(pool.list(projectId)[0]?.running, 2)
    // One folder is still one run at a time.
    const third = connect()
    third.send(hello(workerId, journalId, true, false, false, false, false, newer))
    equal((await third.read())?.case, 'hello')
    // Its own earlier run not ended yet: the start waits for it, as for a busy worker, rather than failing.
    await rejects(pool.start(workerId, placement), (error: unknown) => {
      ok(isWorkerBusy(error))
      match((error as Error).message, /earlier run of this task there hasn’t ended yet/)
      return true
    })
    first.call.end()
    other.call.end()
    third.call.end()
  },
)

void test('an older worker keeps one stream, and runs at most eight of a task’s commands', { timeout: 15_000 }, async (t) => {
  const { pool, connect } = await fixture(t)
  const worker = connect()
  worker.send(hello(workerId, journalId, true))
  equal((await worker.read())?.case, 'hello')
  const beside = connect()
  beside.send(hello(workerId, journalId, true, false, false, false, false, { sideBySide: true }))
  await rejects(beside.read(), /already has an agent stream/i)
  const opening = pool.start(workerId, placement)
  const start = await worker.read()
  ok(start?.case === 'start')
  worker.send(readyFrame(start.value.runId))
  const agent = await opening
  for (let index = 0; index < 8; index += 1) {
    void agent
      .startCommand({ id: 'proc_' + index.toString().repeat(32), directory: '', command: 'sleep 9', output: () => undefined })
      .catch(() => undefined)
    ok((await worker.read())?.case === 'managedStart')
  }
  await rejects(
    agent.startCommand({ id: 'proc_' + '9'.repeat(32), directory: '', command: 'sleep 9', output: () => undefined }),
    /update this worker to run more than 8/i,
  )
  await rejects(
    agent.startTerminal!({
      id: 'proc_' + 'a'.repeat(32),
      directory: '',
      cols: 80,
      rows: 24,
      output: () => undefined,
      front: () => undefined,
    }),
    /update this worker to open terminals/i,
  )
  worker.call.end()
})

void test(
  'a newer worker runs as many commands as it has room for, and terminals that print, resize and hold',
  { timeout: 15_000 },
  async (t) => {
    const { pool, connect } = await fixture(t, workspaceId, { many: true })
    const worker = connect()
    worker.send(hello(workerId, journalId, true, false, false, false, false, newer))
    equal((await worker.read())?.case, 'hello')
    const opening = pool.start(workerId, placement)
    const start = await worker.read()
    ok(start?.case === 'start')
    worker.send(readyFrame(start.value.runId))
    const agent = await opening
    for (let index = 0; index < 12; index += 1) {
      void agent
        .startCommand({ id: 'proc_' + index.toString(16).repeat(32), directory: '', command: 'sleep 9', output: () => undefined })
        .catch(() => undefined)
      ok((await worker.read())?.case === 'managedStart')
    }
    const printed: string[] = []
    const fronts: string[] = []
    ok(agent.startTerminal !== undefined)
    const opened = agent.startTerminal({
      id: 'proc_' + 'f'.repeat(31) + 'e',
      directory: 'web',
      cols: 120,
      rows: 40,
      output: (bytes) => printed.push(Buffer.from(bytes).toString()),
      front: (name) => fronts.push(name),
    })
    const asked = await worker.read()
    ok(asked?.case === 'terminalStart' && asked.value.managed !== undefined)
    const managed = asked.value.managed
    deepEqual([asked.value.directory, asked.value.cols, asked.value.rows], ['web', 120, 40])
    worker.send({ case: 'managedReady', value: managed })
    const terminal = await opened
    worker.send({ case: 'managedOutput', value: { $typeName: 'althar.worker.v1.AgentManagedOutput', managed, data: Buffer.from('$ ') } })
    worker.send({ case: 'terminalFront', value: { $typeName: 'althar.worker.v1.AgentTerminalFront', managed, name: 'vim' } })
    await terminal.write(Buffer.from('ls\r'))
    const typed = await worker.read()
    ok(typed?.case === 'helperInput')
    equal(Buffer.from(typed.value.data).toString(), 'ls\r')
    terminal.resize(100, 30)
    const resized = await worker.read()
    ok(resized?.case === 'terminalSize')
    deepEqual([resized.value.cols, resized.value.rows], [100, 30])
    terminal.hold(true)
    const held = await worker.read()
    ok(held?.case === 'terminalFlow' && held.value.paused)
    worker.send({
      case: 'managedExit',
      value: { $typeName: 'althar.worker.v1.AgentManagedExit', managed, outcome: AgentRunOutcome.EXITED, exitCode: 0 },
    })
    equal((await terminal.exit).exitCode, 0)
    deepEqual(printed, ['$ '])
    deepEqual(fronts, ['vim'])
    worker.call.end()
  },
)

void test(
  'a folder opened with no agent of its own is kept through its stream’s end, and taken up on the next',
  { timeout: 15_000 },
  async (t) => {
    const { pool, connect, runs } = await fixture(t, workspaceId, { many: true })
    const taken: Array<{ runId: string; workspacePath: string }> = []
    const lost: string[] = []
    pool.keepRuns({
      wants: (_worker, run) => (run.folderId === folderId ? { toolPort: 4100 } : undefined),
      taken: (_worker, run, process) => taken.push({ runId: run.runId, workspacePath: process.workspacePath }),
      lost: (_worker, runId) => lost.push(runId),
    })
    const worker = connect()
    worker.send(hello(workerId, journalId, true, false, true, false, true, newer))
    equal((await worker.read())?.case, 'hello')
    await rejects(pool.start(workerId, placement, { keep: true }), /only a task’s folder/i)
    const folder = { ...placement, providerId: '' }
    const opening = pool.start(workerId, folder, { keep: true, toolPort: 4100 })
    const start = await worker.read()
    ok(start?.case === 'start')
    ok(start.value.keep)
    equal(start.value.providerId, '')
    const { runId } = start.value
    worker.send(readyFrame(runId, '/private/worker/workspace', 4200))
    const agent = await opening
    // Its stream ends, as when the workspace restarts: the run stays the worker's to keep, and the workspace's to take up.
    worker.call.end()
    await agent.exit.catch(() => undefined)
    ok(runs.has(runId))
    const again = connect()
    again.send(hello(workerId, journalId, true, false, true, false, true, { ...newer, detachedRuns: [runId] }))
    equal((await again.read())?.case, 'hello')
    const resume = await again.read()
    ok(resume?.case === 'resume')
    equal(resume.value.runId, runId)
    again.send({
      case: 'resumed',
      value: {
        $typeName: 'althar.worker.v1.AgentRunReady',
        runId,
        workspacePath: '/private/worker/workspace',
        toolsPort: 4300,
        skillsPath: '',
        mcpCommands: [],
        helpers: [],
        moreHelpers: false,
        kept: false,
        setAside: [],
      },
    })
    await delay(50)
    deepEqual(taken, [{ runId, workspacePath: '/private/worker/workspace' }])
    deepEqual(lost, [])
    equal(pool.list(projectId)[0]?.running, 1)
    again.call.end()
  },
)

void test('a kept run the workspace doesn’t want is reconciled: stopped, and its end recorded', { timeout: 15_000 }, async (t) => {
  const { pool, connect, runs } = await fixture(t, workspaceId, { many: true })
  pool.keepRuns({ wants: () => undefined, taken: () => undefined, lost: () => undefined })
  const worker = connect()
  worker.send(hello(workerId, journalId, true, false, false, false, false, newer))
  equal((await worker.read())?.case, 'hello')
  const opening = pool.start(workerId, { ...placement, providerId: '' }, { keep: true })
  const start = await worker.read()
  ok(start?.case === 'start')
  const { runId } = start.value
  worker.send(readyFrame(runId))
  await opening
  worker.call.end()
  await delay(50)
  const again = connect()
  again.send(hello(workerId, journalId, true, false, false, false, false, { ...newer, detachedRuns: [runId] }))
  equal((await again.read())?.case, 'hello')
  const reconcile = await again.read()
  ok(reconcile?.case === 'reconcile')
  equal(reconcile.value.runId, runId)
  again.send({ case: 'exit', value: create(AgentRunExitSchema, { runId, outcome: AgentRunOutcome.STOPPED }) })
  await delay(50)
  ok(!runs.has(runId))
})

void test(
  'a kept run its worker came back without sends its folder’s last changes back before its end is recorded',
  { timeout: 15_000 },
  async (t) => {
    const { pool, connect, runs } = await fixture(t, workspaceId, { many: true })
    const base = 'a'.repeat(40)
    const head = 'b'.repeat(40)
    const patch = Buffer.from('diff --git a/notes.md b/notes.md\n+edited on the worker before it restarted\n')
    const commits = Buffer.from('a bundle of the lead’s commit')
    const landed: Array<{ folderId: string; head: string; patch: string; commits: string; canvases: string; recorded: boolean }> = []
    const lost: string[] = []
    let landing: (() => void) | undefined
    pool.keepRuns({
      wants: () => undefined,
      taken: () => undefined,
      lost: (_worker, runId) => lost.push(runId),
      // Once the workspace has read where its own copy stands.
      bringBack: async (_worker, runId) => ({
        asked: [{ folderId: '', directory: '', baseTree: base, baseHead: base }],
        canvases: true,
        take: async (brought) => {
          ok(brought.kind === 'whole')
          for (const one of brought.checkouts)
            landed.push({
              folderId: one.folderId,
              head: one.head,
              patch: readBytes(one.patch).toString(),
              commits: readBytes(one.commits).toString(),
              canvases: [...(brought.canvases ?? new Map<string, WorkerBytes>())]
                .map(([at, bytes]) => `${at}: ${readBytes(bytes).toString()}`)
                .join(),
              // Not recorded yet: the worker keeps the folder until it is.
              recorded: !runs.has(runId),
            })
          await new Promise<void>((resolve) => {
            landing = resolve
          })
          return true
        },
      }),
    })
    const worker = connect()
    worker.send(hello(workerId, journalId, true, false, false, false, false, newer))
    equal((await worker.read())?.case, 'hello')
    const opening = pool.start(workerId, { ...placement, providerId: '' }, { keep: true })
    const start = await worker.read()
    ok(start?.case === 'start')
    const { runId } = start.value
    worker.send(readyFrame(runId))
    await opening
    worker.call.end()
    await delay(50)
    // Back without it, as after the worker restarted: the workspace asks for what its folder holds as it reconciles it.
    const again = connect()
    again.send(hello(workerId, journalId, true, false, false, false, false, { ...newer, bringsHome: true }))
    equal((await again.read())?.case, 'hello')
    const reconcile = await again.read()
    ok(reconcile?.case === 'reconcile')
    equal(reconcile.value.runId, runId)
    equal(reconcile.value.projectId, projectId)
    deepEqual(
      reconcile.value.checkouts.map(({ workspaceId, directory, baseTree, baseHead }) => ({ workspaceId, directory, baseTree, baseHead })),
      [{ workspaceId: '', directory: '', baseTree: base, baseHead: base }],
    )
    const digestOf = (bytes: Buffer) => createHash('sha256').update(bytes).digest()
    again.send({
      case: 'snapshot',
      value: create(AgentSnapshotResultSchema, {
        runId,
        workspaceId: '',
        tree: 'c'.repeat(40),
        head,
        size: patch.byteLength,
        sha256: digestOf(patch),
        commitsSize: commits.byteLength,
        commitsSha256: digestOf(commits),
      }),
    })
    again.send({ case: 'patch', value: create(AgentRunBytesSchema, { runId, data: patch }) })
    again.send({ case: 'commits', value: create(AgentRunBytesSchema, { runId, data: commits }) })
    // Then the canvases, which no checkout carries: their listing, and each file it listed.
    const file = reconcile.value.canvases
    ok(file !== undefined)
    equal(file.runId, runId)
    const canvas = Buffer.from('<h1>Drawn on the worker</h1>')
    again.send({
      case: 'fileListing',
      value: create(AgentFileListingSchema, { file, files: [{ path: 'login/index.html', size: canvas.byteLength }] }),
    })
    again.send({ case: 'fileResult', value: create(AgentFileResultSchema, { file, size: canvas.byteLength, sha256: digestOf(canvas) }) })
    again.send({ case: 'fileChunk', value: create(AgentFileChunkSchema, { file, data: canvas }) })
    again.send({ case: 'exit', value: create(AgentRunExitSchema, { runId, outcome: AgentRunOutcome.STOPPED }) })
    for await (const _ of setInterval(10, undefined, { signal: AbortSignal.timeout(5_000) })) if (landing !== undefined) break
    deepEqual(landed, [
      {
        folderId: '',
        head,
        patch: patch.toString(),
        commits: commits.toString(),
        canvases: `login/index.html: ${canvas.toString()}`,
        recorded: false,
      },
    ])
    // Its heartbeats go on while the changes land, and its end waits for them.
    again.send({ case: 'heartbeat', value: create(AgentWorkerHeartbeatSchema, { sequence: 1 }) })
    equal((await again.read())?.case, 'heartbeat')
    ok(runs.has(runId))
    landing?.()
    equal(await again.read(), undefined)
    ok(!runs.has(runId))
    deepEqual(lost, [runId])
  },
)

void test(
  'a worker of an older release reconciled so sends nothing back: its end is recorded as it says it',
  { timeout: 15_000 },
  async (t) => {
    const { pool, connect, runs } = await fixture(t, workspaceId, { many: true })
    const taken: string[] = []
    pool.keepRuns({
      wants: () => undefined,
      taken: () => undefined,
      lost: () => undefined,
      bringBack: () => ({
        asked: [{ folderId: '', directory: '', baseTree: 'a'.repeat(40), baseHead: 'a'.repeat(40) }],
        take: async (brought) => {
          taken.push(brought.kind)
          return true
        },
      }),
    })
    const worker = connect()
    worker.send(hello(workerId, journalId, true, false, false, false, false, newer))
    equal((await worker.read())?.case, 'hello')
    const opening = pool.start(workerId, { ...placement, providerId: '' }, { keep: true })
    const start = await worker.read()
    ok(start?.case === 'start')
    const { runId } = start.value
    worker.send(readyFrame(runId))
    await opening
    worker.call.end()
    await delay(50)
    const again = connect()
    again.send(hello(workerId, journalId, true, false, false, false, false, newer))
    equal((await again.read())?.case, 'hello')
    // It doesn't say it sends what a reconcile asks: asked for nothing.
    const reconcile = await again.read()
    ok(reconcile?.case === 'reconcile')
    equal(reconcile.value.checkouts.length, 0)
    equal(reconcile.value.canvases, undefined)
    again.send({ case: 'exit', value: create(AgentRunExitSchema, { runId, outcome: AgentRunOutcome.STOPPED }) })
    equal(await again.read(), undefined)
    deepEqual(taken, ['older'])
    ok(!runs.has(runId))
  },
)

void test(
  'a reconciled run whose changes or canvases come unavailable, damaged or not at all keeps its folder on the worker, its end not recorded',
  { timeout: 15_000 },
  async (t) => {
    const { pool, connect, runs } = await fixture(t, workspaceId, { many: true })
    const base = 'a'.repeat(40)
    const taken: string[] = []
    pool.keepRuns({
      wants: () => undefined,
      taken: () => undefined,
      lost: () => undefined,
      bringBack: () => ({
        asked: [{ folderId: '', directory: '', baseTree: base, baseHead: base }],
        canvases: true,
        take: async (brought) => {
          taken.push(
            brought.kind === 'short'
              ? brought.why
              : brought.kind === 'whole'
                ? `whole, ${brought.canvases === undefined ? 'its canvases left as they are' : 'with canvases'}`
                : brought.kind,
          )
          return brought.kind === 'whole'
        },
      }),
    })
    const worker = connect()
    worker.send(hello(workerId, journalId, true, false, false, false, false, newer))
    equal((await worker.read())?.case, 'hello')
    const opening = pool.start(workerId, { ...placement, providerId: '' }, { keep: true })
    const start = await worker.read()
    ok(start?.case === 'start')
    const { runId } = start.value
    worker.send(readyFrame(runId))
    await opening
    worker.call.end()
    await delay(50)
    const digestOf = (bytes: Buffer) => createHash('sha256').update(bytes).digest()
    const patch = Buffer.from('diff --git a/notes.md b/notes.md\n')
    const empty = digestOf(Buffer.alloc(0))
    const whole: ReadonlyArray<AgentWorkerFrame['payload']> = [
      {
        case: 'snapshot',
        value: create(AgentSnapshotResultSchema, {
          runId,
          tree: 'c'.repeat(40),
          head: base,
          size: patch.byteLength,
          sha256: digestOf(patch),
          commitsSize: 0,
          commitsSha256: empty,
        }),
      },
      { case: 'patch', value: create(AgentRunBytesSchema, { runId, data: patch }) },
    ]
    const listing = (file: AgentFileRef | undefined, problem: string): AgentWorkerFrame['payload'] => ({
      case: 'fileListing',
      value: create(AgentFileListingSchema, { file, unavailable: true, problem }),
    })
    const answers: ReadonlyArray<(file: AgentFileRef | undefined) => ReadonlyArray<AgentWorkerFrame['payload']>> = [
      // Unreadable there.
      () => [
        {
          case: 'snapshot',
          value: create(AgentSnapshotResultSchema, { runId, unavailable: true, problem: 'The worker’s checkout is gone.' }),
        },
      ],
      // Damaged on the way.
      () => [
        {
          case: 'snapshot',
          value: create(AgentSnapshotResultSchema, {
            runId,
            tree: 'c'.repeat(40),
            head: base,
            size: patch.byteLength,
            sha256: Buffer.alloc(32),
            commitsSize: 0,
            commitsSha256: empty,
          }),
        },
        { case: 'patch', value: create(AgentRunBytesSchema, { runId, data: patch }) },
      ],
      // Its end said before all of it came.
      () => [
        {
          case: 'snapshot',
          value: create(AgentSnapshotResultSchema, {
            runId,
            tree: 'c'.repeat(40),
            head: base,
            size: patch.byteLength,
            sha256: digestOf(patch),
            commitsSize: 0,
            commitsSha256: empty,
          }),
        },
      ],
      // Its canvases there, but too many to list whole: not taken for none, which would remove the workspace's.
      (file) => [...whole, listing(file, 'The task’s canvases there hold too many files to send at once.')],
      // Nothing at all, as where it failed before it sent any: it says it sends what it is asked, so this isn't an older
      // worker's answer, and its folder stays.
      () => [],
    ]
    const reconciled = async () => {
      const again = connect()
      again.send(hello(workerId, journalId, true, false, false, false, false, { ...newer, bringsHome: true }))
      equal((await again.read())?.case, 'hello')
      const reconcile = await again.read()
      ok(reconcile?.case === 'reconcile')
      return { again, file: reconcile.value.canvases }
    }
    for (const [at, answer] of answers.entries()) {
      const { again, file } = await reconciled()
      for (const frame of answer(file)) again.send(frame)
      again.send({ case: 'exit', value: create(AgentRunExitSchema, { runId, outcome: AgentRunOutcome.STOPPED }) })
      // The stream ends without recording it: the worker keeps the folder, and is asked again as it comes back.
      await rejects(again.read(), { code: status.UNAVAILABLE })
      ok(runs.has(runId))
      // What came is handed over as its stream ends, which may be after the worker hears it end: a stream closed first hands
      // it over once what was mid-way is let go.
      for (const by = Date.now() + 8000; taken.length <= at; await delay(20))
        if (Date.now() > by) throw new Error(`What came of answer ${at} was never handed over: ${JSON.stringify(taken)}`)
    }
    equal(taken.length, 5)
    match(taken[0]!, /checkout is gone/)
    match(taken[1]!, /damaged/)
    match(taken[2]!, /didn’t send all/)
    match(taken[3]!, /too many files/)
    match(taken[4]!, /didn’t send all/)
    // No canvases' folder there at all: whole, the workspace's canvases left as they are, and its end recorded.
    const { again, file } = await reconciled()
    for (const frame of [...whole, listing(file, '')]) again.send(frame)
    again.send({ case: 'exit', value: create(AgentRunExitSchema, { runId, outcome: AgentRunOutcome.STOPPED }) })
    equal(await again.read(), undefined)
    equal(taken[5], 'whole, its canvases left as they are')
    ok(!runs.has(runId))
  },
)

void test(
  'a reconciled run whose project no longer grants its worker the run lands nothing of it, its stop still recorded',
  { timeout: 15_000 },
  async (t) => {
    for (const when of ['before it comes back', 'as its changes come'] as const) {
      const { pool, connect, runs, unassign } = await fixture(t, workspaceId, { many: true })
      const base = 'a'.repeat(40)
      const taken: string[] = []
      pool.keepRuns({
        wants: () => undefined,
        taken: () => undefined,
        lost: () => undefined,
        bringBack: () => ({
          asked: [{ folderId: '', directory: '', baseTree: base, baseHead: base }],
          take: async (brought) => {
            taken.push(brought.kind)
            return brought.kind === 'whole'
          },
        }),
      })
      const worker = connect()
      worker.send(hello(workerId, journalId, true, false, false, false, false, newer))
      equal((await worker.read())?.case, 'hello')
      const opening = pool.start(workerId, { ...placement, providerId: '' }, { keep: true })
      const start = await worker.read()
      ok(start?.case === 'start')
      const { runId } = start.value
      worker.send(readyFrame(runId))
      await opening
      worker.call.end()
      await delay(50)
      if (when === 'before it comes back') unassign()
      const again = connect()
      again.send(hello(workerId, journalId, true, false, false, false, false, { ...newer, bringsHome: true }))
      equal((await again.read())?.case, 'hello')
      const reconcile = await again.read()
      ok(reconcile?.case === 'reconcile')
      equal(reconcile.value.checkouts.length, when === 'before it comes back' ? 0 : 1, when)
      if (when === 'as its changes come') {
        const patch = Buffer.from('diff --git a/notes.md b/notes.md\n')
        const digestOf = (bytes: Buffer) => createHash('sha256').update(bytes).digest()
        again.send({
          case: 'snapshot',
          value: create(AgentSnapshotResultSchema, {
            runId,
            tree: 'c'.repeat(40),
            head: base,
            size: patch.byteLength,
            sha256: digestOf(patch),
            commitsSize: 0,
            commitsSha256: digestOf(Buffer.alloc(0)),
          }),
        })
        await delay(20)
        unassign()
        again.send({ case: 'patch', value: create(AgentRunBytesSchema, { runId, data: patch }) })
      }
      again.send({ case: 'exit', value: create(AgentRunExitSchema, { runId, outcome: AgentRunOutcome.STOPPED }) })
      equal(await again.read(), undefined, when)
      deepEqual(taken, ['withdrawn'], when)
      ok(!runs.has(runId), when)
    }
  },
)

void test(
  'a kept run waits, neither taken up nor stopped, until the workspace has what takes kept runs up',
  { timeout: 15_000 },
  async (t) => {
    const { pool, connect, runs } = await fixture(t, workspaceId, { many: true, takesKeptRuns: true })
    const worker = connect()
    worker.send(hello(workerId, journalId, true, false, false, false, false, newer))
    equal((await worker.read())?.case, 'hello')
    const opening = pool.start(workerId, { ...placement, providerId: '' }, { keep: true })
    const start = await worker.read()
    ok(start?.case === 'start')
    const { runId } = start.value
    worker.send(readyFrame(runId))
    await opening
    worker.call.end()
    await delay(50)
    // The workspace restarted: its worker port opened before what takes kept runs up was ready.
    const again = connect()
    again.send(hello(workerId, journalId, true, false, false, false, false, { ...newer, detachedRuns: [runId] }))
    equal((await again.read())?.case, 'hello')
    const next = again.read()
    equal(await Promise.race([next, delay(150).then(() => 'waited' as const)]), 'waited')
    ok(runs.has(runId))
    const taken: string[] = []
    pool.keepRuns({ wants: () => ({}), taken: (_worker, run) => taken.push(run.runId), lost: () => undefined })
    const resume = await next
    ok(resume?.case === 'resume')
    again.send({
      case: 'resumed',
      value: {
        $typeName: 'althar.worker.v1.AgentRunReady',
        runId,
        workspacePath: '/private/worker/workspace',
        toolsPort: 0,
        skillsPath: '',
        mcpCommands: [],
        helpers: [],
        moreHelpers: false,
        kept: false,
        setAside: [],
      },
    })
    await delay(50)
    deepEqual(taken, [runId])
    again.call.end()
  },
)

void test('a run a worker keeps but doesn’t name, as it keeps more than one hello names, isn’t stopped', { timeout: 15_000 }, async (t) => {
  const { pool, connect, runs } = await fixture(t, workspaceId, { many: true })
  const lost: string[] = []
  pool.keepRuns({ wants: () => ({}), taken: () => undefined, lost: (_worker, runId) => lost.push(runId) })
  const worker = connect()
  worker.send(hello(workerId, journalId, true, false, false, false, false, newer))
  equal((await worker.read())?.case, 'hello')
  const opening = pool.start(workerId, { ...placement, providerId: '' }, { keep: true })
  const start = await worker.read()
  ok(start?.case === 'start')
  const { runId } = start.value
  worker.send(readyFrame(runId))
  await opening
  worker.call.end()
  await delay(50)
  const again = connect()
  again.send(hello(workerId, journalId, true, false, false, false, false, { ...newer, detachedRuns: [], moreDetached: true }))
  equal((await again.read())?.case, 'hello')
  const next = again.read()
  equal(await Promise.race([next, delay(150).then(() => 'waited' as const)]), 'waited')
  ok(runs.has(runId))
  deepEqual(lost, [])
  again.call.end()
  await next.catch(() => undefined)
})

void test('lists a folder of the run, and says where it has none to list', { timeout: 15_000 }, async (t) => {
  const { pool, connect } = await fixture(t, workspaceId, { many: true })
  const worker = connect()
  worker.send(hello(workerId, journalId, true, false, true, false, true, newer))
  equal((await worker.read())?.case, 'hello')
  const opening = pool.start(workerId, placement)
  const start = await worker.read()
  ok(start?.case === 'start')
  worker.send(readyFrame(start.value.runId))
  const agent = await opening
  ok(agent.listFiles !== undefined)
  const listing = agent.listFiles('.althar/canvases/flow')
  const asked = await worker.read()
  ok(asked?.case === 'fileList')
  equal(asked.value.relativePath, '.althar/canvases/flow')
  worker.send({
    case: 'fileListing',
    value: {
      $typeName: 'althar.worker.v1.AgentFileListing',
      file: asked.value.file,
      unavailable: false,
      problem: '',
      files: [
        { $typeName: 'althar.worker.v1.AgentListedFile', path: 'index.html', size: 9 },
        { $typeName: 'althar.worker.v1.AgentListedFile', path: 'parts/style.css', size: 3 },
      ],
    },
  })
  deepEqual(await listing, [
    { path: 'index.html', size: 9 },
    { path: 'parts/style.css', size: 3 },
  ])
  const refused = agent.listFiles('.althar/canvases/missing')
  const second = await worker.read()
  ok(second?.case === 'fileList')
  worker.send({
    case: 'fileListing',
    value: { $typeName: 'althar.worker.v1.AgentFileListing', file: second.value.file, unavailable: true, problem: '', files: [] },
  })
  await rejects(refused, /isn’t there on the worker/)
  worker.call.end()
})

void test(
  'the native worker runs two tasks side by side, as many commands as asked, a terminal, and keeps a folder through its workspace’s absence',
  { timeout: 150_000, skip: process.platform !== 'linux' || process.env.ALTHAR_TEST_SYSTEMD !== '1' },
  async (t) => {
    const { root, pool, home, path, revoke, restore, runs } = await fixture(t, workspaceId, { many: true })
    const folders = join(root, 'workspaces')
    mkdirSync(folders, { mode: 0o700 })
    const repo = join(root, 'repo')
    mkdirSync(repo)
    const git = (...args: string[]) =>
      execFileSync('/usr/bin/git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd: repo })
        .toString()
        .trim()
    git('init', '--quiet', '-b', 'main')
    writeFileSync(join(repo, 'README.md'), 'Home source\n')
    git('add', 'README.md')
    git('commit', '--quiet', '-m', 'Base')
    const head = git('rev-parse', 'HEAD')
    const tree = git('rev-parse', 'HEAD^{tree}')
    git('update-ref', 'refs/althar/worker-snapshot', git('commit-tree', tree, '-p', head, '-m', 'Snapshot'))
    // What the workspace has staged goes too: staged.txt is staged, and unstaged.txt isn't.
    writeFileSync(join(repo, 'staged.txt'), 'staged on the workspace\n')
    git('add', 'staged.txt')
    const stagedTree = git('write-tree')
    git('reset', '--quiet')
    const staged = git('commit-tree', stagedTree, '-p', head, '-m', 'Staged')
    git('update-ref', 'refs/althar/worker-index', staged)
    const archive = join(root, 'checkout.bundle')
    git('bundle', 'create', archive, 'refs/althar/worker-snapshot', 'refs/althar/worker-index')
    const bundle = readFileSync(archive)
    const checkout = {
      size: bundle.length,
      head,
      staged,
      sha256: createHash('sha256').update(bundle).digest(),
      contents: async function* () {
        yield bundle
      },
    }
    const tools = createServer((_request, response) => response.end('workspace tools'))
    tools.listen(0, '127.0.0.1')
    await once(tools, 'listening')
    const toolPort = (tools.address() as AddressInfo).port
    t.after(() => {
      tools.close()
      tools.closeAllConnections()
    })
    const config = join(root, 'agent-config')
    writeFileSync(config, [folders, [projectId, providerId, '/usr/bin/cat'].join('\t'), ''].join('\n'), { mode: 0o600 })
    const child = spawn(
      native,
      [
        'https://localhost:' + home.port,
        workspaceId,
        workerId,
        path('home-ca.pem'),
        path('enrolled.pem'),
        path('enrolled.key'),
        join(root, 'journal'),
        '--agent-config',
        config,
        '--watch',
      ],
      { env: { ...process.env, HOME: root }, stdio: ['ignore', 'ignore', 'pipe'] },
    )
    let stderr = ''
    child.stderr.on('data', (chunk: Buffer) => (stderr = (stderr + chunk.toString()).slice(-8192)))
    /** Each step, bounded: one that doesn't come says which, with what the worker said. */
    const within = <T>(what: string, promise: Promise<T>, ms = 15_000): Promise<T> =>
      Promise.race([
        promise,
        delay(ms).then(() => {
          throw new Error(`${what} didn't happen within ${ms} ms. The worker said:\n${stderr}`)
        }),
      ])
    t.after(async () => {
      if (child.exitCode !== null || child.signalCode !== null) return
      const done = once(child, 'exit')
      child.kill('SIGTERM')
      await done
    })
    for await (const _ of setInterval(30, undefined, { signal: AbortSignal.timeout(8000) })) {
      if (child.exitCode !== null) throw new Error(stderr)
      if (pool.list(projectId).length > 0) break
    }
    equal(pool.list(projectId)[0]?.sideBySide, true, stderr)
    // Two tasks' folders, each with no agent of its own, opened at once on the one worker.
    const other = 'ws_' + '8'.repeat(32)
    const [kept, beside] = await within(
      'two folders opening side by side',
      Promise.all([
        pool.start(workerId, { ...placement, providerId: '' }, { checkout, keep: true, toolPort }),
        pool.start(workerId, { projectId, folderId: other, providerId: '' }, { checkout, keep: true, toolPort }),
      ]),
    )
    ok(kept.workspacePath !== beside.workspacePath, stderr)
    // Staged there as it was here.
    equal(execFileSync('git', ['diff', '--cached', '--name-only'], { cwd: kept.workspacePath }).toString().trim(), 'staged.txt')
    equal(pool.list(projectId)[0]?.running, 2)
    kept.output.resume()
    beside.output.resume()
    // As many commands in one folder as asked, more than an older release's eight.
    const running = []
    for (let index = 0; index < 12; index += 1)
      running.push(
        await within(
          `command ${index} starting`,
          kept.startCommand({
            id: 'proc_' + index.toString(16).repeat(32),
            directory: '',
            command: `echo ${index} > command-${index}.txt; sleep 30`,
            output: () => undefined,
          }),
        ),
      )
    for await (const _ of setInterval(50, undefined, { signal: AbortSignal.timeout(8000) }))
      if (existsSync(join(kept.workspacePath, 'command-11.txt'))) break
    for (const one of running) await within('a command stopping', one.stop())
    // A terminal in its folder: the shell answers what it is typed, at its size, and says what runs in front of it.
    ok(kept.startTerminal !== undefined)
    let printed = ''
    const fronts: string[] = []
    const terminal = await within(
      'the terminal opening',
      kept.startTerminal({
        id: 'proc_' + 'e'.repeat(32),
        directory: '',
        cols: 100,
        rows: 30,
        output: (bytes) => (printed += Buffer.from(bytes).toString()),
        front: (name) => fronts.push(name),
      }),
    )
    await terminal.write(Buffer.from('stty size; echo "from the $TERM terminal"\n'))
    for await (const _ of setInterval(50, undefined, { signal: AbortSignal.timeout(8000) }))
      if (printed.includes('from the xterm-256color terminal')) break
    ok(printed.includes('30 100'), printed)
    terminal.resize(120, 40)
    await terminal.write(Buffer.from('stty size\n'))
    for await (const _ of setInterval(50, undefined, { signal: AbortSignal.timeout(8000) })) if (printed.includes('40 120')) break
    await terminal.write(Buffer.from('sleep 3\n'))
    for await (const _ of setInterval(50, undefined, { signal: AbortSignal.timeout(8000) })) if (fronts.includes('sleep')) break
    ok(fronts.length > 0, stderr)
    await terminal.write(Buffer.from('\u0003exit 0\n'))
    equal((await within(`the terminal ending (it printed ${JSON.stringify(printed)})`, terminal.exit)).exitCode, 0, printed)
    // Its folder's files are listed, and what it did there is kept with it.
    writeFileSync(join(kept.workspacePath, 'kept.txt'), 'still here\n')
    ok(kept.listFiles !== undefined && kept.writeFile !== undefined)
    await within('a canvas written', kept.writeFile('.althar/canvases/flow/index.html', Buffer.from('<p>v1</p>')))
    deepEqual(await within('the canvases listed', kept.listFiles('.althar/canvases')), [{ path: 'flow/index.html', size: 9 }])
    // The workspace's streams end, as when the connection drops: the worker keeps both folders going, and the workspace holds them.
    pool.keepRuns({
      wants: () => undefined,
      taken: () => ok(false, `A folder the workspace held was taken up afresh: ${stderr}`),
      lost: (_worker, runId) => ok(runId !== kept.runId, `${runId} was lost: ${stderr}`),
    })
    revoke()
    const away = async (what: string, done: () => boolean, ms = 15_000) => {
      for await (const _ of setInterval(50, undefined, { signal: AbortSignal.timeout(ms) })) if (done()) return
      throw new Error(`${what} didn't happen within ${ms} ms. The worker said:\n${stderr}`)
    }
    await away('the streams ending', () => kept.away?.() === true && beside.away?.() === true)
    // One the workspace lets go meanwhile ends here; its worker stops it as it comes back.
    await rejects(beside.stop(), /isn’t connected/)
    restore()
    // Back: the one it held is taken up again as it was, the same to the workspace, and the other is stopped.
    await away('the kept folder taken up again', () => kept.away?.() === false, 25_000)
    const again = kept
    equal(Buffer.from((await within('a file read again', again.readFile!('kept.txt'))).bytes).toString(), 'still here\n')
    for await (const _ of setInterval(50, undefined, { signal: AbortSignal.timeout(15000) })) if (!runs.has(beside.runId)) break
    ok(!runs.has(beside.runId), stderr)
    const changed = await within('its changes read again', again.readPatch(tree, head))
    ok(readBytes(changed.patch).toString().includes('kept.txt'))
    changed.release?.()
    const echo = await again.startCommand({ id: 'proc_' + 'f'.repeat(32), directory: '', command: 'cat kept.txt', output: () => undefined })
    equal((await within('a command after taking up', echo.exit)).exitCode, 0)
    equal((await within('the kept folder stopping', again.stop())).outcome, AgentRunOutcome.STOPPED)
  },
)
