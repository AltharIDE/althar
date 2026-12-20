import { MessageChannel } from 'node:worker_threads'

import { assert, describe, it } from '@effect/vitest'
import { Context, Effect, Layer, Schema, SchemaAST, Stream } from 'effect'
import { RpcClient, RpcSchema, RpcServer } from 'effect/rpc'

import {
  apiLayer,
  Api,
  type ApiHandlers,
  API_VERSION,
  API_VERSION_HEADER,
  API_VERSION_MISMATCH,
  apiVersionRefusal,
  API_CALLS,
  hereOnly,
  PAGE,
  PAIRED_CALLS,
  SOCKET_CALLS,
  ownClientsOnly,
  socketCallsOf,
  socketCanCall,
} from '../../src/protocol/api'
import { HeardEvent, Load, WatchEvent } from '../../src/api/workspace'
import { NewProjectId } from '../../src/api/projects'
import { AdminOnly, ClientAuthority, HereOnly, IsCommand, Lane, SocketAllowed } from '../../src/api/rpc'
import { FOUND_MOST } from '../../src/api/search'
import { AgentsAtOnce, AtOnceCount } from '../../src/api/settings'
import { ApiError, CommandId, Product, type SentImage, SentFiles, SentImages, TaskCard, ThreadItem } from '../../src/api/shared'
import { GraphRound } from '../../src/api/threads'
import { FeedPosition, FeedPositions } from '../../src/workspaces/identities'
import { MESSAGE_FILES } from '../../src/messages/files'
import { MESSAGE_IMAGES } from '../../src/pictures/pictures'
import { clientProtocol, emitterPort, serverProtocol } from '../../src/protocol/transport'

const at = '2026-09-29T12:00:00.000Z'

/**
 * Handlers for the calls a test makes, each checked against its call, and for
 * every other call one that dies if it is made: a new call needs nothing here.
 */
const handling = (given: Partial<ApiHandlers>): ApiHandlers =>
  // Every call the API has is answered, by its own handler or by one that dies, so the proxy is the whole of ApiHandlers.
  new Proxy(given, {
    get: (target, key) => {
      if (typeof key !== 'string' || key in target) return Reflect.get(target, key)
      const rpc = Api.requests.get(key)
      if (rpc === undefined) return undefined
      return RpcSchema.isStreamSchema(rpc.successSchema) ? () => Stream.die('unused') : () => Effect.die('unused')
    },
  }) as ApiHandlers
const commandId = `cmd_${'a'.repeat(32)}`

describe('the API', () => {
  it('takes from one to sixteen agents at once, whole, and says why the default is what it is', () => {
    const count = Schema.decodeUnknownSync(AtOnceCount)
    assert.strictEqual(count(1), 1)
    assert.strictEqual(count(16), 16)
    for (const wrong of [0, 17, 2.5, '4', null]) assert.throws(() => count(wrong), undefined, undefined, String(wrong))
    const settings = Schema.decodeUnknownSync(AgentsAtOnce)
    assert.deepStrictEqual(settings({ count: 2, own: 2, machine: { count: 4, cores: 10, memory: 16 } }).machine, {
      count: 4,
      cores: 10,
      memory: 16,
    })
    assert.throws(() => settings({ count: 4, own: 0, machine: { count: 4, cores: 10, memory: 16 } }))
  })

  it('knows each kind of thread item by its content, and nothing else', () => {
    const decode = Schema.decodeUnknownSync(ThreadItem)
    const base = { id: 'i1', sequence: 1, agentId: 'codex', createdAt: at }
    assert.strictEqual(
      decode({
        ...base,
        kind: 'user_message',
        content: { text: 'Hi', links: [], pictures: [], files: [] },
        input: { state: 'queued', interrupting: false },
      }).kind,
      'user_message',
    )
    // The images the person sent with what they said, by their digests.
    const shown = decode({
      ...base,
      kind: 'user_message',
      content: {
        text: '',
        links: [],
        pictures: [{ digest: 'a'.repeat(64), mediaType: 'image/png', bytes: 68, width: 1, height: 1, name: 'shot.png', unkept: null }],
        files: [],
      },
      input: null,
    })
    assert.strictEqual(shown.kind === 'user_message' && shown.content.pictures[0]?.name, 'shot.png')
    assert.throws(() => decode({ ...base, kind: 'user_message', content: { text: 'Hi', links: [] }, input: null }))
    assert.strictEqual(decode({ ...base, kind: 'agent_thought', content: { text: 'Hmm', pictures: [], files: [] } }).kind, 'agent_thought')
    const tool = decode({
      ...base,
      kind: 'tool_call',
      content: {
        title: 'Edit a.ts',
        toolKind: 'edit',
        status: 'completed',
        command: null,
        locations: [{ path: '/w/a.ts', line: 3 }],
        declined: false,
        pictures: [],
        files: [],
        output: null,
        exit: null,
      },
    })
    assert.deepStrictEqual(tool.kind === 'tool_call' && tool.content.locations, [{ path: '/w/a.ts', line: 3 }])
    // What a command printed and the pictures it handed back come with it; a picture not kept says why.
    const ran = decode({
      ...base,
      kind: 'tool_call',
      content: {
        title: 'npm test',
        toolKind: 'execute',
        status: 'failed',
        command: 'npm test',
        locations: [],
        declined: false,
        pictures: [
          { digest: null, mediaType: 'image/png', bytes: 30_000_000, width: null, height: null, name: 'big.png', unkept: 'too_large' },
        ],
        files: [{ path: '/w/docs/plan.md', how: 'wrote', mediaType: null, bytes: null, title: null }],
        output: { kept: true, lines: 12, bytes: 420, dropped: 0, error: 'Interrupted' },
        exit: 1,
      },
    })
    assert.deepStrictEqual(ran.kind === 'tool_call' && [ran.content.exit, ran.content.output?.lines], [1, 12])
    assert.throws(() =>
      decode({
        ...base,
        kind: 'agent_message',
        content: {
          text: 'Look',
          pictures: [{ digest: 'a', mediaType: 'image/png', bytes: 1, width: 1, height: 1, name: null, unkept: 'lost' }],
          files: [],
        },
      }),
    )
    assert.strictEqual(decode({ ...base, kind: 'plan', content: { entries: [{ content: 'Test it', status: 'pending' }] } }).kind, 'plan')
    assert.strictEqual(
      decode({ ...base, kind: 'notice', content: { source: 'runtime', severity: 'info', title: 'Codex takes over.', description: null } })
        .kind,
      'notice',
    )
    // A tool call's content is its own; a message's text is no tool call.
    assert.throws(() => decode({ ...base, kind: 'tool_call', content: { text: 'Hi' } }))
    assert.throws(() => decode({ ...base, kind: 'step_result', content: {} }))
    const review = decode({
      ...base,
      kind: 'step_result',
      content: {
        step: 'review',
        round: 0,
        summary: 'One thing to fix.',
        verdict: 'changes_requested',
        findings: [{ severity: 'major', file: 'src/a.ts', line: 3, claim: 'The retry never stops.' }],
        built: null,
        evidence: [],
        unverified: [],
        agentId: 'codex',
        change: null,
      },
    })
    assert.strictEqual(review.kind === 'step_result' && review.content.findings.length, 1)
    // The lead's, with what it showed: a test run, and what it couldn't show.
    const implement = decode({
      ...base,
      kind: 'step_result',
      content: {
        step: 'implement',
        round: 0,
        summary: 'Added the retry.',
        verdict: null,
        findings: [],
        built: 'A retry button on a failed checkout.',
        evidence: [{ kind: 'test_run', caption: 'The tests', picture: null, command: 'bun test', exit: 0, text: '1 passed', dropped: 0 }],
        unverified: ['Not tried in Safari'],
        agentId: null,
        change: null,
      },
    })
    assert.strictEqual(implement.kind === 'step_result' && implement.content.evidence[0]?.exit, 0)
    assert.throws(() =>
      decode({
        ...base,
        kind: 'step_result',
        content: { ...(implement.content as object), evidence: [{ kind: 'video', caption: 'x' }] },
      }),
    )
    // Something heard from outside: a comment on the task's pull request, with where it is.
    const heard = decode({
      ...base,
      kind: 'arrival',
      content: {
        source: 'github',
        kind: 'comment',
        from: 'dana',
        where: 'PR #12',
        text: 'Seconds or a date?',
        verdict: null,
        path: 'src/limit.ts',
        line: 14,
        passed: null,
        failed: null,
        failing: [],
        logs: [],
        url: null,
        outsider: false,
      },
    })
    assert.strictEqual(heard.kind === 'arrival' && heard.content.from, 'dana')
    // A pasted link, unfurled on the message that has it.
    const linked = decode({
      ...base,
      kind: 'user_message',
      content: {
        text: 'Do https://linear.app/m/issue/MER-231/x',
        links: [
          {
            kind: 'issue',
            product: 'linear',
            key: 'MER-231',
            title: 'Rate-limit refunds',
            url: 'https://linear.app/m/issue/MER-231/x',
            status: { name: 'Todo', category: 'todo' },
            priority: null,
            container: 'Meridian',
          },
        ],
        pictures: [],
        files: [],
      },
      input: null,
    })
    assert.strictEqual(linked.kind === 'user_message' && linked.content.links[0]?.key, 'MER-231')
    // A task in the coordinator's thread: its plan, then its card.
    const task = decode({
      ...base,
      kind: 'task',
      content: {
        taskId: 't1',
        threadId: 'th1',
        title: 'Add a retry',
        slug: 'add-a-retry',
        phase: 'planned',
        kind: 'change',
        plan: {
          id: 'plan_1',
          steps: [
            { key: 'implement', agentId: 'claude-code', model: 'opus', skipped: false },
            { key: 'review', agentId: 'codex', model: null, skipped: false },
          ],
          startsAt: at,
          reason: 'A small change in code Claude Code knows.',
          end: 'draft',
        },
        issue: { product: 'linear', key: 'MER-231', title: 'Rate-limit refunds', url: 'https://linear.app/m/issue/MER-231/x' },
        change: null,
        step: null,
        summary: null,
        lead: null,
        leadModel: null,
        leadEffort: null,
        branch: null,
        startedAt: null,
        waits: null,
        queued: null,
      },
    })
    assert.strictEqual(task.kind === 'task' && task.content.plan?.steps.length, 2)
    assert.throws(() => decode({ ...base, kind: 'task', content: { taskId: 't1' } }))
  })

  it('says what a task makes on its card: a plain task with what it handed back, a review with the pull request it reads', () => {
    const card = Schema.decodeUnknownSync(TaskCard)
    const plain = {
      taskId: 't2',
      threadId: 'th2',
      title: 'Which partners still call v1?',
      slug: 'which-partners-still-call-v1',
      phase: 'ready',
      kind: 'plain',
      plan: null,
      issue: null,
      change: null,
      step: null,
      summary: 'Two do.',
      lead: 'claude-code',
      leadModel: null,
      leadEffort: null,
      branch: null,
      startedAt: at,
      waits: null,
      queued: null,
    }
    const picture = { digest: 'a'.repeat(64), mediaType: 'image/png', bytes: 10, width: 4, height: 3, name: 'workspace.png', unkept: null }
    const handed = card({
      ...plain,
      handed: {
        pictures: [picture],
        files: [
          { path: 'notes/partners.md', add: 12 },
          { path: '/tmp/x.csv', add: null },
        ],
      },
    })
    assert.deepStrictEqual(
      handed.handed?.files.map((file) => file.add),
      [12, null],
    )
    // Older runtimes said nothing of either.
    assert.strictEqual(card(plain).handed, undefined)
    // A file says the lines it added, or that git can't say.
    assert.throws(() => card({ ...plain, handed: { pictures: [], files: [{ path: 'a.md' }] } }))
    assert.throws(() => card({ ...plain, kind: 'question' }))
    assert.throws(() => card({ ...plain, kind: undefined }))
    const brief = {
      product: 'github',
      repository: 'meridian/api',
      number: 1199,
      url: 'https://github.com/meridian/api/pull/1199',
      title: 'Send back won’t restart a dead lead session',
      author: 'ninemate',
      outside: true,
      additions: 58,
      deletions: 20,
      findings: 3,
      blocking: 1,
      verdict: 'changes',
      posted: null,
    }
    assert.strictEqual(card({ ...plain, kind: 'review', reviewing: brief }).reviewing?.author, 'ninemate')
    assert.strictEqual(card({ ...plain, kind: 'review', reviewing: { ...brief, verdict: null, additions: null } }).reviewing?.verdict, null)
    assert.throws(() => card({ ...plain, kind: 'review', reviewing: { ...brief, verdict: 'request_changes' } }))
  })

  it('takes a command id only in its own shape, and a change with its place in its log', () => {
    assert.strictEqual(Schema.decodeUnknownSync(CommandId)(commandId), commandId)
    assert.throws(() => Schema.decodeUnknownSync(CommandId)('cmd_nope'))
    // A new project's id, made by the window, is a project's id in its own shape, and nothing else's.
    assert.strictEqual(Schema.decodeUnknownSync(NewProjectId)(`proj_${'0'.repeat(32)}`), `proj_${'0'.repeat(32)}`)
    assert.throws(() => Schema.decodeUnknownSync(NewProjectId)(commandId))
    assert.throws(() =>
      Schema.decodeUnknownSync(WatchEvent)({ _tag: 'Changed', aggregateType: 'task', aggregateId: 't', projectId: null, threadId: null }),
    )
    // Nor without its place in its log, as a workspace before logs sent it.
    const workspace = `home_${'2'.repeat(32)}`
    const changed = { _tag: 'Changed', cursor: 7, aggregateType: 'connection', aggregateId: 'c', projectId: null, threadId: null } as const
    assert.throws(() => Schema.decodeUnknownSync(WatchEvent)({ ...changed, checkpoint: 'a'.repeat(32) }))
    const placed = { ...changed, log: workspace, sequence: 3, checkpoint: 'a'.repeat(32) }
    assert.deepStrictEqual(Schema.decodeUnknownSync(WatchEvent)(placed), placed)
    assert.throws(() => Schema.decodeUnknownSync(WatchEvent)({ ...placed, sequence: 0 }))
    // A log to read again, with where the watch goes on in it, or none where the workspace has no such log.
    const restart = {
      _tag: 'SnapshotRequired',
      log: workspace,
      why: 'mismatch',
      position: { log: workspace, sequence: 3, checkpoint: 'a'.repeat(32) },
    } as const
    assert.deepStrictEqual(Schema.decodeUnknownSync(WatchEvent)(restart), restart)
    assert.deepStrictEqual(Schema.decodeUnknownSync(WatchEvent)({ ...restart, position: null }), { ...restart, position: null })
    // A why a newer workspace says, as `unknown`.
    assert.strictEqual((Schema.decodeUnknownSync(HeardEvent)({ ...restart, why: 'split' }) as { readonly why: string }).why, 'unknown')
    assert.strictEqual(PAGE, 100)
  })

  it('takes a task’s rounds of work only with steps of the graph’s kinds and states', () => {
    const decode = Schema.decodeUnknownSync(GraphRound)
    const step = {
      id: 'node_1',
      key: 'review',
      iteration: 1,
      state: 'held',
      hold: 'machine_busy',
      agentId: 'codex',
      model: 'gpt-5.2',
      startedAt: null,
      endedAt: null,
      added: false,
    }
    const round = { id: 'run_1', followUp: true, createdAt: at, endedAt: null, said: null, changedAt: null, steps: [step] }
    assert.strictEqual(decode(round).steps[0]?.hold, 'machine_busy')
    // What started a follow-up: the person's message, or what the coordinator passed on.
    assert.isTrue(decode({ ...round, said: { itemId: 'i1', text: 'One more thing', relayed: true } }).said?.relayed)
    assert.throws(() => decode({ ...round, steps: [{ ...step, key: 'verify' }] }))
    assert.throws(() => decode({ ...round, steps: [{ ...step, state: 'stuck' }] }))
    assert.throws(() => decode({ ...round, steps: [{ ...step, iteration: 0.5 }] }))
    assert.throws(() => decode({ ...round, steps: [{ ...step, hold: 'tired' }] }))
  })

  it('takes a load only as parts of the whole and bytes', () => {
    const load = { cpu: 0.5, memoryUsed: 8e9, memoryTotal: 16e9, pressure: null, shares: [], althar: null, history: [] }
    const share = {
      kind: 'task',
      projectId: 'p1',
      project: 'Meridian',
      taskId: 't1',
      threadId: 'th1',
      title: 'Fix it',
      cpu: 0.2,
      memory: 1e9,
      processes: 3,
    }
    const decode = Schema.decodeUnknownSync(Load)
    assert.strictEqual(decode({ ...load, shares: [{ ...share, agent: { id: 'codex', name: 'Codex' } }] }).shares?.length, 1)
    assert.throws(() => decode({ ...load, cpu: 1.2 }))
    assert.throws(() => decode({ ...load, memoryUsed: -1 }))
    assert.throws(() => decode({ ...load, pressure: 'high' }))
    // A share has at least the one process it is.
    assert.throws(() => decode({ ...load, shares: [{ ...share, agent: null, processes: 0 }] }))
    // Althar itself, as its own part.
    assert.deepStrictEqual(decode({ ...load, althar: { cpu: 0.03, memory: 1e9, processes: 9 } }).althar, {
      cpu: 0.03,
      memory: 1e9,
      processes: 9,
    })
    assert.throws(() => decode({ ...load, althar: { cpu: 1.5, memory: 1e9, processes: 9 } }))
  })

  it('takes images sent with a message as bytes or a digest, as many as a message carries', () => {
    const decode = Schema.decodeUnknownSync(SentImages)
    const sent: ReadonlyArray<SentImage> = [
      { data: 'iVBORw0KGgo=', name: 'shot.png' },
      { digest: 'b'.repeat(64), name: null },
    ]
    assert.deepStrictEqual(decode(sent), sent)
    // A digest is 64 hex digits, and nothing else; neither is an image without its name.
    assert.throws(() => decode([{ digest: '../../etc/passwd', name: null }]))
    assert.throws(() => decode([{ data: 'iVBORw0KGgo=' }]))
    const one = { data: 'iVBORw0KGgo=', name: null }
    assert.strictEqual(decode(Array.from({ length: MESSAGE_IMAGES.count }, () => one)).length, MESSAGE_IMAGES.count)
    assert.throws(() => decode(Array.from({ length: MESSAGE_IMAGES.count + 1 }, () => one)))
  })

  it('takes files sent with a message by a grant or a kept copy, as many as a message carries', () => {
    const decode = Schema.decodeUnknownSync(SentFiles)
    const sent = [{ grant: 'grant_ab' }, { kept: 'ifile_1' }]
    assert.deepStrictEqual(decode(sent), sent)
    // Never a path: the window names what the person dropped by its grant.
    assert.throws(() => decode([{ path: '/Users/me/Downloads/spec.pdf' }]))
    assert.strictEqual(decode(Array.from({ length: MESSAGE_FILES.count }, () => ({ grant: 'g' }))).length, MESSAGE_FILES.count)
    assert.throws(() => decode(Array.from({ length: MESSAGE_FILES.count + 1 }, () => ({ grant: 'g' }))))
  })

  it('keeps a message’s files and folders on its item, where their copies are', () => {
    const decode = Schema.decodeUnknownSync(ThreadItem)
    const item = {
      id: 'ti1',
      sequence: 1,
      agentId: null,
      createdAt: '2026-10-26T09:00:00.000Z',
      kind: 'user_message' as const,
      content: {
        text: 'Read these',
        links: [],
        pictures: [],
        files: [
          {
            id: 'ifile_1',
            name: 'spec.pdf',
            kind: 'file' as const,
            mediaType: 'application/pdf',
            bytes: 48_000,
            entries: null,
            path: '/w/t/.althar/attachments/in_1/spec.pdf',
          },
          {
            id: 'ifile_2',
            name: 'logs',
            kind: 'folder' as const,
            mediaType: null,
            bytes: 9_000,
            entries: 3,
            path: '/w/t/.althar/attachments/in_1/logs',
          },
        ],
      },
      input: null,
    }
    assert.deepStrictEqual(decode(item), item)
    assert.throws(() => decode({ ...item, content: { ...item.content, files: [{ ...item.content.files[0], kind: 'link' }] } }))
  })

  it.live('runs over a port, checking what is sent on the way', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const channel = new MessageChannel()
        yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
        const handlers = apiLayer(
          Effect.succeed(
            handling({
              ListProjectWorkers: () => Effect.succeed([]),
              GetAgentCatalog: () => Effect.succeed({ revision: 0, items: [], connections: [], problem: null, refreshing: false }),
              SaveAcpConnection: () => Effect.succeed(1),
              CheckAcpConnection: () => Effect.succeed(1),
              RemoveAcpConnection: () => Effect.succeed(1),
              Status: ({ recheck }) => Effect.succeed({ apiVersion: 1, appVersion: recheck === true ? 'rechecked' : 'cached', agents: [] }),
              ListProjects: () => Effect.succeed({ cursor: 0, projects: [] }),
              OpenProject: ({ grant }) => Effect.fail(new ApiError({ reason: 'NotFound', message: `No folder was chosen as ${grant}.` })),
              ListTasks: () => Effect.succeed({ cursor: 0, tasks: [] }),
              GetSearchDocuments: () => Effect.succeed({ documents: [], next: null }),
              GetSearchFiles: () => Effect.succeed({ files: [] }),
              SearchTasks: ({ text, projectId }) =>
                Effect.succeed({
                  tasks: [
                    {
                      taskId: 'task_1',
                      threadId: 'th1',
                      projectId: projectId ?? 'p1',
                      title: 'Retry the checkout',
                      slug: 'retry-the-checkout',
                      phase: 'ready' as const,
                      state: 'open',
                      pullRequest: '#143',
                      changedAt: '2026-10-14T09:00:00.000Z',
                      matched: [
                        { text: '…the card ', hit: false },
                        { text, hit: true },
                      ],
                    },
                  ],
                }),
              GetLoad: () =>
                Effect.succeed({
                  cpu: 0.4,
                  memoryUsed: 8e9,
                  memoryTotal: 16e9,
                  pressure: 'normal' as const,
                  shares: null,
                  althar: null,
                  history: [{ cpu: 0.4, work: 0.1 }],
                }),
              GetPlaces: () => Effect.succeed({ busy: 1, configured: 4, atOnce: 1, why: 'memory' as const, waiting: 2 }),
              GetWorkers: () =>
                Effect.succeed({
                  enabled: true,
                  workers: [{ workerId: 'wrk_' + '1'.repeat(32), connected: false, busy: false, providers: [], projects: [], task: null }],
                }),
              RemoveWorker: () => Effect.void,
              SetWorkerProjects: () => Effect.void,
              SetWorkerAgentsAtOnce: () => Effect.void,
              GetPlanUsage: () => Effect.succeed({ accounts: [] }),
              DismissSignInEnding: () => Effect.void,
              GetModelRooms: () => Effect.succeed([]),
              GetMissedReports: () => Effect.succeed([]),
              ListCanvases: () => Effect.succeed([]),
              ListArtifactsDrawing: () => Effect.succeed([]),
              StartPlan: () => Effect.void,
              StopWaiting: () => Effect.void,
              HoldPlan: () => Effect.succeed(true),
              PlacePlan: () => Effect.succeed(false),
              HoldDraft: () => Effect.void,
              ChangePlan: () => Effect.void,
              ChangeTeam: () => Effect.void,
              DeclineReview: () => Effect.void,
              ChangeIssueDraft: () => Effect.void,
              FileIssueDraft: () => Effect.void,
              DiscardIssueDraft: () => Effect.void,
              ApplyIssueChanges: () => Effect.void,
              DiscardIssueChanges: () => Effect.void,
              ChangeReviewDraft: () => Effect.void,
              PostReviewDraft: () => Effect.void,
              DiscardReviewDraft: () => Effect.void,
              AnswerStuck: () => Effect.void,
              FixWithCoordinator: () => Effect.die('unused'),
              HandOverHeld: () => Effect.void,
              StartSession: ({ commandId: id }) => Effect.succeed(id),
              SetModel: () => Effect.void,
              Interrupt: () => Effect.void,
              TryAgain: () => Effect.void,
              CompactContext: () => Effect.void,
              ClearView: () => Effect.void,
              ShowEarlier: () => Effect.void,
              UndoClearView: () => Effect.void,
              ForgetConversation: () => Effect.void,
              StopSession: () => Effect.void,
              StopTask: () => Effect.void,
              SetTaskResolveConflicts: () => Effect.void,
              ResolveConflictsNow: () => Effect.void,
              LookForConflicts: () => Effect.void,
              SetTaskAllowEverything: () => Effect.void,
              ResumeTask: () => Effect.void,
              LeaveOutCommits: () => Effect.void,
              AbandonTask: () => Effect.void,
              MarkTaskDone: () => Effect.void,
              KeepTaskForLater: () => Effect.void,
              SettledWithOnePress: () => Effect.void,
              RenameTask: () => Effect.void,
              TrustBot: () => Effect.void,
              ReopenTask: () => Effect.void,
              SetArtifactsHome: () => Effect.void,
              SaveCanvas: () => Effect.void,
              StopSavingCanvas: () => Effect.void,
              SeeCanvas: () => Effect.void,
              DeleteCanvas: () => Effect.void,
              // What was sent, said back in the error, so the test reads what crossed the port.
              Send: ({ body, images }) =>
                images === undefined
                  ? Effect.void
                  : Effect.fail(new ApiError({ reason: 'Echo', message: `${body}: ${images.map((image) => image.name ?? '').join(',')}` })),
              AnswerQuestion: () => Effect.void,
              Answer: () => Effect.void,
              ListConnections: () => Effect.succeed({ cursor: 0, connections: [], products: [], places: [] }),
              StartSignIn: ({ commandId: id }) =>
                Effect.succeed({ flowId: id, kind: 'browser' as const, url: 'https://linear.app/oauth/authorize' }),
              GetSignIn: () => Effect.succeed({ state: 'waiting' as const }),
              CancelSignIn: () => Effect.void,
              ConnectToken: ({ product, token }) =>
                Effect.succeed({
                  id: 'conn_1',
                  product,
                  name: 'GitHub',
                  webUrl: 'https://github.com',
                  account: { login: token === 't' ? 'you' : 'someone', name: null },
                  auth: 'token' as const,
                  state: 'ready' as const,
                }),
              Disconnect: () => Effect.void,
              ListIssues: () => Effect.succeed({ issues: [] }),
              MarkReady: () => Effect.void,
              PostScreenshots: () => Effect.void,
              SetUsageLimit: () => Effect.void,
              GetAgentSettings: () => Effect.succeed([]),
              DecideAgentSettings: () => Effect.void,
              GetProjectNotes: () => Effect.succeed([]),
              DropProjectNote: () => Effect.void,
              EditProjectNote: () => Effect.void,
              SetProjectAccounts: () => Effect.void,
              RenameAccount: () => Effect.void,
              RemoveAccount: () => Effect.void,
              OrderAccounts: () => Effect.void,
              FindAccounts: () => Effect.succeed({ found: [] }),
              SignInAccount: () => Effect.succeed({ line: 'codex login', opened: false }),
              OpenChange: () => Effect.void,
              SkipReview: () => Effect.void,
              ShapeTask: () => Effect.void,
              SetReviewAfterMerge: () => Effect.void,
              Ship: () => Effect.void,
              RouteShip: () => Effect.void,
              RefreshTask: () => Effect.void,
              StopListening: () => Effect.void,
              AttachPullRequest: () =>
                Effect.succeed({ kind: 'attached' as const, name: 'PR #1', source: 'main', started: false, kept: 0, own: 0 }),
              ReadBackgroundOutput: () => Effect.succeed({ text: '', dropped: 0 }),
              StopBackground: () => Effect.void,
              ClearBackground: () => Effect.void,
              DropRunnable: () => Effect.void,
              OrderRunnables: () => Effect.void,
              GetRepositoryScripts: () => Effect.succeed([]),
              GetRunnableRefs: () => Effect.succeed([]),
              StopLaunch: () => Effect.void,
              ReadLaunchOutput: () => Effect.succeed({ text: '', dropped: 0 }),
              ListLaunches: () => Effect.succeed([]),
              ListTerminals: () => Effect.succeed([]),
              ClearLaunch: () => Effect.void,
              PreferIssueCards: () => Effect.void,
              SetTaskIssuePart: () => Effect.void,
              WatchFrom: ({ positions }) =>
                Stream.fromIterable(
                  positions.logs.map((position) => ({
                    _tag: 'Changed' as const,
                    cursor: 42,
                    log: position.log,
                    sequence: position.sequence + 1,
                    checkpoint: 'c'.repeat(32),
                    aggregateType: 'task',
                    aggregateId: 't1',
                    projectId: position.log,
                    threadId: 'th1',
                  })),
                ),
            }),
          ),
        )
        yield* Effect.forkScoped(
          Layer.launch(
            RpcServer.layer(Api).pipe(
              Layer.provide(Layer.succeed(ClientAuthority, (effect) => effect)),
              Layer.provide(handlers),
              Layer.provide(serverProtocol(emitterPort(channel.port1, (data) => data))),
            ),
          ),
        )
        const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
        const client = yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))

        assert.strictEqual((yield* client.Status({ recheck: true })).appVersion, 'rechecked')
        assert.strictEqual(yield* client.StartSession({ commandId, threadId: 'th1', agentId: 'codex' }), commandId)
        assert.strictEqual((yield* client.ConnectToken({ commandId, product: 'github', token: 't' })).account.login, 'you')
        assert.strictEqual((yield* client.StartSignIn({ commandId, product: 'linear' })).kind, 'browser')
        // A product Althar doesn't know isn't one.
        assert.throws(() => Schema.decodeUnknownSync(Product)('gitea'))
        // Where Althar's processes can't be read, its work's part is unknown, not none.
        assert.strictEqual((yield* client.GetLoad({})).shares, null)
        assert.deepStrictEqual(yield* client.GetPlaces({}), { busy: 1, configured: 4, atOnce: 1, why: 'memory', waiting: 2 })
        // A worker offline says nothing of what it is.
        assert.notProperty((yield* client.GetWorkers({})).workers[0], 'capacity')
        yield* client.RemoveWorker({ commandId, workerId: 'wrk_' + '1'.repeat(32) })
        // A search crosses with what matched; one asking for too many, or for pages of text, never leaves.
        const [found] = (yield* client.SearchTasks({ text: 'retr', projectId: 'p2' })).tasks
        assert.deepStrictEqual([found?.projectId, found?.matched?.[1]], ['p2', { text: 'retr', hit: true }])
        assert.isTrue((yield* Effect.exit(client.SearchTasks({ text: 'retr', limit: FOUND_MOST + 1 })))._tag === 'Failure')
        assert.isTrue((yield* Effect.exit(client.SearchTasks({ text: 'x'.repeat(501) })))._tag === 'Failure')
        const refused = yield* Effect.flip(client.OpenProject({ commandId, grant: 'g1' }))
        assert.strictEqual(refused.message, 'No folder was chosen as g1.')
        // A watch from a place in each log, which goes on in each from the one after it.
        const project = `proj_${'1'.repeat(32)}`
        assert.deepStrictEqual(
          (yield* Stream.runCollect(
            client.WatchFrom({
              positions: { workspaceId: `home_${'2'.repeat(32)}`, logs: [{ log: project, sequence: 41, checkpoint: 'b'.repeat(32) }] },
            }),
          )).map((event) => event._tag === 'Changed' && [event.log, event.sequence]),
          [[project, 42]],
        )
        // A place is in one log, by whose it is, with the change at it; none before the log's first. The places of a
        // read are one workspace's, said once.
        const position = { log: project, sequence: 0, checkpoint: null }
        assert.deepStrictEqual(Schema.decodeUnknownSync(FeedPosition)(position), position)
        assert.throws(() => Schema.decodeUnknownSync(FeedPosition)({ ...position, log: 'p1' }))
        assert.throws(() => Schema.decodeUnknownSync(FeedPosition)({ ...position, sequence: -1 }))
        assert.throws(() => Schema.decodeUnknownSync(FeedPosition)({ workspaceId: `home_${'2'.repeat(32)}`, cursor: 3, checkpoint: null }))
        const positions = { workspaceId: `home_${'2'.repeat(32)}`, logs: [position] }
        assert.deepStrictEqual(Schema.decodeUnknownSync(FeedPositions)(positions), positions)
        assert.throws(() => Schema.decodeUnknownSync(FeedPositions)({ ...positions, workspaceId: 'workspace' }))
        assert.throws(() => Schema.decodeUnknownSync(FeedPositions)([{ workspaceId: positions.workspaceId, ...position }]))
        // Images cross the port with what was said, bytes and digests alike.
        const echoed = yield* Effect.flip(
          client.Send({
            commandId,
            threadId: 'th1',
            body: 'Look',
            disposition: 'after_current',
            images: [
              { data: 'iVBORw0KGgo=', name: 'a.png' },
              { digest: 'c'.repeat(64), name: 'b.png' },
            ],
          }),
        )
        assert.strictEqual(echoed.message, 'Look: a.png,b.png')
        // A command without its id doesn't leave the client.
        const bad = yield* Effect.exit(client.Send({ commandId: 'cmd_nope', threadId: 'th1', body: 'Hi', disposition: 'after_current' }))
        assert.strictEqual(bad._tag, 'Failure')
      }),
    ),
  )

  it.live('refuses a client of another API version, or one that says none, naming both versions', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const serveStatus = (version: number) =>
          Effect.gen(function* () {
            const channel = new MessageChannel()
            yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
            const handlers = apiLayer(handling({ Status: () => Effect.succeed({ apiVersion: API_VERSION, appVersion: 'x', agents: [] }) }))
            yield* Effect.forkScoped(
              Layer.launch(
                RpcServer.layer(Api).pipe(
                  Layer.provide(
                    Layer.succeed(ClientAuthority, (effect, { headers }) => {
                      const refusal = apiVersionRefusal(headers)
                      return refusal === undefined ? effect : Effect.fail(refusal)
                    }),
                  ),
                  Layer.provide(handlers),
                  Layer.provide(serverProtocol(emitterPort(channel.port1, (data) => data))),
                ),
              ),
            )
            const protocol = yield* Layer.build(
              clientProtocol(
                emitterPort(channel.port2, (data) => data),
                version,
              ),
            )
            return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
          })

        // The version it serves is let in.
        const same = yield* serveStatus(API_VERSION)
        assert.strictEqual((yield* same.Status({})).apiVersion, API_VERSION)

        // Another is refused, with an error naming both.
        const other = yield* serveStatus(API_VERSION + 1)
        const refused = yield* Effect.flip(other.Status({}))
        assert.instanceOf(refused, ApiError)
        assert.strictEqual(refused.reason, API_VERSION_MISMATCH)
        assert.strictEqual(refused.clientVersion, API_VERSION + 1)
        assert.strictEqual(refused.runtimeVersion, API_VERSION)
        // In the words a client says of a workspace of another version: the client's is the newer.
        assert.strictEqual(
          refused.message,
          'This workspace runs an older Althar than this one. Update Althar on the workspace, then connect again.',
        )

        // Not saying is refused too, and the same for every call.
        assert.strictEqual(apiVersionRefusal({})?.reason, API_VERSION_MISMATCH)
        assert.isUndefined(apiVersionRefusal({})?.clientVersion)
        assert.strictEqual(apiVersionRefusal({ [API_VERSION_HEADER]: 'abc' })?.reason, API_VERSION_MISMATCH)
        assert.isUndefined(apiVersionRefusal({ [API_VERSION_HEADER]: String(API_VERSION) }))
        const watching = yield* Effect.exit(Stream.runCollect(other.Watch({})))
        assert.strictEqual(watching._tag, 'Failure')
      }),
    ),
  )
})

describe('the calls a socket may make', () => {
  it('are those marked for it, whichever way they were marked, as a workspace tells its window', () => {
    for (const tag of SOCKET_CALLS) assert.isTrue(socketCanCall(tag), tag)
    for (const tag of ['ListProjects', 'WatchFrom', 'FindWorkspaceFolders', 'CloneRepository', 'OpenProject'])
      assert.include(SOCKET_CALLS, tag)
    // A workspace is set up from its window: its code hosts connected and its agents signed in there.
    for (const tag of ['ConnectToken', 'StartSignIn', 'ConnectCli', 'AddAccount', 'StartAccountSignIn', 'PasteAccountSignInCode'])
      assert.include(SOCKET_CALLS, tag)
    // A workspace's status line: its runs, and terminals opened there, read and typed into, the stream of what they print too.
    for (const tag of ['ListLaunches', 'StopLaunch', 'OpenTerminal', 'ListTerminals', 'AttachTerminal', 'WriteTerminal', 'CloseTerminal'])
      assert.include(SOCKET_CALLS, tag)
    // The person's word stays with the person's own window: an answer. Putting a repository on a host doesn't, nor does a
    // goal: a socket sets one as it talks to leads, and it drives a lead as the socket's messages do.
    assert.notInclude(SOCKET_CALLS, 'Answer')
    for (const tag of ['PublishRepository', 'ListRepositoryOwners']) assert.include(SOCKET_CALLS, tag)
    for (const tag of ['Send', 'SetThreadGoal']) assert.include(SOCKET_CALLS, tag)
    // Where a plan runs is chosen and started from any window, a remote workspace's too.
    for (const tag of ['StartPlan', 'PlacePlan']) assert.include(SOCKET_CALLS, tag)
    // The workspace's own settings and a project's change from its window, every one, as from this computer's own: its rules,
    // repositories and their setup, its tracker and its removal too. Letting reviews post themselves, with no press of the
    // person's, stays theirs.
    for (const tag of ['SetAgentsAtOnce', 'SetPlansAndReviews', 'ListPresets', 'SetFolderWait', 'GetTaskFolders'])
      assert.include(SOCKET_CALLS, tag)
    for (const tag of [
      'SetProjectRules',
      'SetRepository',
      'AddRepositories',
      'LeaveOutRepository',
      'SetProjectTracker',
      'ListContainers',
      'SetArtifactsHome',
      'RemoveProject',
      'SetRunOutside',
      'CleanUpFolders',
      'RemoveTaskFolder',
      'RemovePreset',
      'SaveAcpConnection',
    ])
      assert.include(SOCKET_CALLS, tag)
    assert.notInclude(SOCKET_CALLS, 'SetPostTeamReviews')
    // Its MCP servers and skills show and change there too; a server's sign-in opens a browser where it runs, so stays.
    for (const tag of ['GetAgentTools', 'ListSkills', 'AddServer', 'ApproveSkill']) assert.include(SOCKET_CALLS, tag)
    assert.notInclude(SOCKET_CALLS, 'SignInToolServer')
    // Everything else a window does that isn't the person's word works there as in this computer's own: reading a project's
    // rules, notes and automations, what's been seen, naming and settling tasks, stopping what runs, plans and drafts kept
    // unsent, trying again, models' defaults, and installing an agent the workspace runs.
    for (const tag of [
      'GetProjectRules',
      'GetProjectPulse',
      'GetProjectNotes',
      'GetAutomations',
      'SeeTask',
      'LeftHome',
      'RenameTask',
      'MarkTaskDone',
      'AbandonTask',
      'ReopenTask',
      'StopBackground',
      'ReadBackgroundOutput',
      'ChangePlan',
      'ChangeReviewDraft',
      'TryAgain',
      'SetDefaultEffort',
      'InstallAgent',
      'PauseAutomation',
    ])
      assert.include(SOCKET_CALLS, tag)
    // What stays the person's word: answering, pushing, merging, posting, publishing, running outside code, turning an
    // automation on or running it, loosening what a task's agents may do from its thread, and what can't be undone of a
    // task. A project's settings, its rules too, aren't among them: they change from any window, as above.
    for (const tag of [
      'Answer',
      'AnswerQuestion',
      'HandOverHeld',
      'Push',
      'Ship',
      'OpenChange',
      'MarkReady',
      'SkipReview',
      'Merge',
      'MergeWhenGreen',
      'LeaveMergeLine',
      'PostReviewDraft',
      'FileIssueDraft',
      'DiscardIssueDraft',
      'ApplyIssueChanges',
      'DiscardIssueChanges',
      'RunIt',
      'TrustBot',
      'SetTaskAllowEverything',
      'AnswerSettingChange',
      'UndoSettingChange',
      'TurnOnAutomation',
      'RunAutomationNow',
      'UndoTurn',
      'ForgetConversation',
      'MoveTask',
      'DropMove',
      'WorkToward',
    ])
      assert.notInclude(SOCKET_CALLS, tag)
  })

  it("leave out what only the person's own clients may make, for a socket that isn't one of them", () => {
    const admin = ['IssueDevicePairing', 'CreatePairingCode', 'ListClientDevices', 'AddWorker', 'RemoveWorker', 'SetWorkerProjects']
    for (const tag of admin) assert.include(socketCallsOf(true), tag)
    for (const tag of admin) assert.notInclude(socketCallsOf(false), tag)
    // Which no workspace takes from one, of any release: what a window refuses for good, rather than until its home updates.
    for (const tag of admin) assert.isTrue(ownClientsOnly(tag), tag)
    for (const tag of ['UpdateWorker', 'ListProjects', 'Answer']) assert.isFalse(ownClientsOnly(tag), tag)
    assert.deepStrictEqual(socketCallsOf(true), SOCKET_CALLS)
    // Updating a worker only runs its own updater: any of the workspace's clients may ask.
    assert.include(socketCallsOf(false), 'UpdateWorker')
  })
})

describe("the calls the person's paired window may make", () => {
  // Every call that is one computer's own, by name: a call added to it, or taken from it, is a change to who may make it.
  const HERE = [
    'GetStorageSize',
    'SignInToolServer',
    'ListEditors',
    'OpenInEditor',
    'OpenCode',
    'GetCloudAccount',
    'StartCloudSignIn',
    'GetCloudSignIn',
    'CancelCloudSignIn',
    'SignOutOfCloud',
    'PutCloudEndingAside',
    'ChangeCloudProfile',
    'SetCloudPicture',
    'RemoveCloudPicture',
    'GetCloudSignInWays',
    'RemoveCloudPasskey',
    'UnlinkCloudProvider',
    'GetCloudPlaces',
    'EndCloudPlace',
    'ConfirmCloudIdentity',
    'ScheduleCloudDeletion',
    'CancelCloudDeletion',
  ]

  it("are every one but its workspace's computer's own, which are these and no other", () => {
    assert.sameMembers(API_CALLS.filter(hereOnly), HERE)
    assert.sameMembers([...PAIRED_CALLS, ...HERE], [...API_CALLS])
    for (const tag of HERE) assert.notInclude(PAIRED_CALLS, tag)
  })

  it("take the person's word there: answering, shipping, pushing and merging, settings, a project's and automations", () => {
    for (const tag of [
      'Answer',
      'AnswerQuestion',
      'AnswerStuck',
      'AnswerCheckout',
      'Ship',
      'OpenChange',
      'MarkReady',
      'Push',
      'PushBranch',
      'Merge',
      'MergeWhenGreen',
      'PostReviewDraft',
      'FileIssueDraft',
      'RunIt',
      'TrustBot',
      'SetTaskAllowEverything',
      'SetPostTeamReviews',
      'SetProjectRules',
      'SetRunOutside',
      'RemoveTaskFolder',
      'RemovePreset',
      'MakeAutomation',
      'ChangeAutomation',
      'TurnOnAutomation',
      'RunAutomationNow',
      'UndoTurn',
      'ForgetConversation',
      'IssueDevicePairing',
      'RegisterClientDevice',
    ])
      assert.include(PAIRED_CALLS, tag)
  })

  it("let no socket make one of a computer's own, since a socket may come from another computer", () => {
    for (const rpc of Api.requests.values())
      if (Context.get(rpc.annotations, HereOnly)) assert.isFalse(Context.get(rpc.annotations, SocketAllowed), rpc._tag)
  })
})

describe("each call's rules", () => {
  const rpcs = [...Api.requests.values()]

  it('make a command of each call whose payload carries a command id, and of no other', () => {
    for (const rpc of rpcs) {
      const ast = rpc.payloadSchema.ast
      const carries = SchemaAST.isObjects(ast) && ast.propertySignatures.some((field) => field.name === 'commandId')
      assert.strictEqual(Context.get(rpc.annotations, IsCommand), carries, rpc._tag)
    }
  })

  it("put behind only reads that answer once, and say only the person's own of what a socket may make", () => {
    for (const rpc of rpcs) {
      if (Context.get(rpc.annotations, Lane) === 'background') {
        assert.isFalse(Context.get(rpc.annotations, IsCommand), rpc._tag)
        assert.isFalse(RpcSchema.isStreamSchema(rpc.successSchema), rpc._tag)
      }
      // A call no socket may make is the person's own already: saying so of it would only mislead.
      if (Context.get(rpc.annotations, AdminOnly)) assert.isTrue(Context.get(rpc.annotations, SocketAllowed), rpc._tag)
    }
    assert.deepStrictEqual(
      rpcs.filter((rpc) => Context.get(rpc.annotations, Lane) === 'background').map((rpc) => rpc._tag),
      ['GetHome', 'ListProjects', 'GetBoard', 'GetThread', 'GetThreadItem', 'GetThreadItems', 'GetCoordinator', 'GetCollections'],
    )
  })
})
