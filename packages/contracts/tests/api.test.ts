import { MessageChannel } from 'node:worker_threads'

import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer, Schema, Stream } from 'effect'
import { RpcClient, RpcServer } from 'effect/rpc'

import {
  apiLayer,
  AgentsAtOnce,
  Api,
  ApiError,
  ClientAuthority,
  API_VERSION,
  API_VERSION_HEADER,
  API_VERSION_MISMATCH,
  apiVersionRefusal,
  AtOnceCount,
  CommandId,
  FOUND_MOST,
  GraphRound,
  Load,
  NewProjectId,
  PAGE,
  Product,
  type SentImage,
  SentFiles,
  SentImages,
  SOCKET_CALLS,
  socketCanCall,
  TaskCard,
  ThreadItem,
  WatchEvent,
} from '../src/Api'
import { MESSAGE_FILES } from '../src/files'
import { MESSAGE_IMAGES } from '../src/pictures'
import { clientProtocol, emitterPort, serverProtocol } from '../src/transport'

const at = '2026-09-29T12:00:00.000Z'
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
    const picture = { digest: 'a'.repeat(64), mediaType: 'image/png', bytes: 10, width: 4, height: 3, name: 'home.png', unkept: null }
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

  it('takes a command id only in its own shape, and a change with its cursor', () => {
    assert.strictEqual(Schema.decodeUnknownSync(CommandId)(commandId), commandId)
    assert.throws(() => Schema.decodeUnknownSync(CommandId)('cmd_nope'))
    // A new project's id, made by the window, is a project's id in its own shape, and nothing else's.
    assert.strictEqual(Schema.decodeUnknownSync(NewProjectId)(`proj_${'0'.repeat(32)}`), `proj_${'0'.repeat(32)}`)
    assert.throws(() => Schema.decodeUnknownSync(NewProjectId)(commandId))
    assert.throws(() =>
      Schema.decodeUnknownSync(WatchEvent)({ _tag: 'Changed', aggregateType: 'task', aggregateId: 't', projectId: null, threadId: null }),
    )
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
            Api.of({
              ListProjectWorkers: () => Effect.succeed([]),
              ReadLaunchPreview: () => Effect.die('unused'),
              OpenLaunchPreviewSocket: () => Effect.die('unused'),
              ReadLaunchPreviewSocket: () => Stream.die('unused'),
              WriteLaunchPreviewSocket: () => Effect.die('unused'),
              CloseLaunchPreviewSocket: () => Effect.die('unused'),
              PrepareWorkerSnapshot: () => Effect.die('unused'),
              ReadWorkerFile: () => Effect.die('unused'),
              ReadPicture: () => Effect.die('unused'),
              ReadWorkerSnapshotChunk: () => Effect.die('unused'),
              ReleaseWorkerSnapshot: () => Effect.die('unused'),
              GetAgentCatalog: () => Effect.succeed({ revision: 0, items: [], connections: [], problem: null, refreshing: false }),
              SaveAcpConnection: () => Effect.succeed(1),
              CheckAcpConnection: () => Effect.succeed(1),
              RemoveAcpConnection: () => Effect.succeed(1),
              WatchAttention: () => Stream.die('unused'),
              GetConnectionInfo: () => Effect.die('unused'),
              ListClientDevices: () => Effect.die('unused'),
              IssueDevicePairing: () => Effect.die('unused'),
              CreatePairingCode: () => Effect.die('unused'),
              GetPairingStatus: () => Effect.die('unused'),
              GetPhoneAccess: () => Effect.die('unused'),
              SetPhoneAccess: () => Effect.die('unused'),
              RevokeConnectionDevice: () => Effect.die('unused'),
              RegisterClientDevice: () => Effect.die('unused'),
              RevokeClientDevice: () => Effect.die('unused'),
              WatchFrom: () => Stream.die('unused'),
              Status: ({ recheck }) => Effect.succeed({ apiVersion: 1, appVersion: recheck === true ? 'rechecked' : 'cached', agents: [] }),
              ListProjects: () => Effect.succeed({ cursor: 0, projects: [] }),
              OpenProject: ({ grant }) => Effect.fail(new ApiError({ reason: 'NotFound', message: `No folder was chosen as ${grant}.` })),
              ReadFolder: () => Effect.die('unused'),
              FindHomeFolders: () => Effect.die('unused'),
              GetMachine: () => Effect.die('unused'),
              LookElsewhere: () => Effect.die('unused'),
              BringIn: () => Effect.die('unused'),
              PlaceRepository: () => Effect.die('unused'),
              MakeRepository: () => Effect.die('unused'),
              PrepareFolder: () => Effect.die('unused'),
              ListHostRepositories: () => Effect.die('unused'),
              ReadHostReach: () => Effect.die('unused'),
              ListRepositoryOwners: () => Effect.die('unused'),
              CloneRepository: () => Effect.die('unused'),
              PublishRepository: () => Effect.die('unused'),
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
              CreateTask: () => Effect.die('unused'),
              GetThread: () => Effect.die('unused'),
              GetFileDiff: () => Effect.die('unused'),
              GetTaskFindings: () => Effect.die('unused'),
              GetLineComments: () => Effect.die('unused'),
              GetBoard: () => Effect.die('unused'),
              GetOlderSettled: () => Effect.die('unused'),
              GetHome: () => Effect.die('unused'),
              LeftHome: () => Effect.die('unused'),
              SeeTask: () => Effect.die('unused'),
              Merge: () => Effect.die('unused'),
              ClosePullRequest: () => Effect.die('unused'),
              Push: () => Effect.die('unused'),
              ReplacePullRequest: () => Effect.die('unused'),
              MergeNote: () => Effect.die('unused'),
              MergeHere: () => Effect.die('unused'),
              MergeWhenGreen: () => Effect.die('unused'),
              LeaveMergeLine: () => Effect.die('unused'),
              PushHere: () => Effect.die('unused'),
              PushBranch: () => Effect.die('unused'),
              ListEditors: () => Effect.die('unused'),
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
              UpdateWorker: () => Effect.void,
              CancelWorkerUpdate: () => Effect.void,
              AddWorker: () => Effect.die('unused'),
              CreateWorkerCode: () => Effect.die('unused'),
              SetWorkerProjects: () => Effect.void,
              SetWorkerAgentsAtOnce: () => Effect.void,
              GetPlanUsage: () => Effect.succeed({ accounts: [] }),
              DismissSignInEnding: () => Effect.void,
              GetModelRooms: () => Effect.succeed([]),
              GetMissedReports: () => Effect.succeed([]),
              InstallAgent: () => Effect.die('unused'),
              OpenInEditor: () => Effect.die('unused'),
              SetEffort: () => Effect.die('unused'),
              SetAgent: () => Effect.die('unused'),
              GetModels: () => Effect.die('unused'),
              SetDefaultEffort: () => Effect.die('unused'),
              SetModelBlocked: () => Effect.die('unused'),
              GetSettings: () => Effect.die('unused'),
              GetAgentTools: () => Effect.die('unused'),
              SetToolRoles: () => Effect.die('unused'),
              SetToolInProject: () => Effect.die('unused'),
              GetServerDetail: () => Effect.die('unused'),
              CheckServers: () => Effect.die('unused'),
              AddServer: () => Effect.die('unused'),
              RemoveServer: () => Effect.die('unused'),
              SetToolSync: () => Effect.die('unused'),
              SetToolKeptOut: () => Effect.die('unused'),
              PickToolWay: () => Effect.die('unused'),
              UndoToolSync: () => Effect.die('unused'),
              SignInToolServer: () => Effect.die('unused'),
              SetCoAuthor: () => Effect.die('unused'),
              SetPostTeamReviews: () => Effect.die('unused'),
              SetSendMidTurn: () => Effect.die('unused'),
              SetShipRoute: () => Effect.die('unused'),
              SetReviewSeal: () => Effect.die('unused'),
              SetReviewSealStyle: () => Effect.die('unused'),
              GetAutomations: () => Effect.die('unused'),
              GetAutomation: () => Effect.die('unused'),
              MakeAutomation: () => Effect.die('unused'),
              ChangeAutomation: () => Effect.die('unused'),
              TurnOnAutomation: () => Effect.die('unused'),
              PauseAutomation: () => Effect.die('unused'),
              RunAutomationNow: () => Effect.die('unused'),
              DeleteAutomation: () => Effect.die('unused'),
              AnswerTaskAsk: () => Effect.die('unused'),
              MakeItAFullTask: () => Effect.die('unused'),
              KeepTheModel: () => Effect.die('unused'),
              UndoTheModelMove: () => Effect.die('unused'),
              AnswerCheckout: () => Effect.die('unused'),
              MoveTask: () => Effect.die('unused'),
              DropMove: () => Effect.die('unused'),
              MoveTaskTo: () => Effect.die('unused'),
              WorkToward: () => Effect.die('unused'),
              ShelveTask: () => Effect.die('unused'),
              StopHelper: () => Effect.die('unused'),
              JoinChanges: () => Effect.die('unused'),
              DropChange: () => Effect.die('unused'),
              ListPresets: () => Effect.die('unused'),
              SavePreset: () => Effect.die('unused'),
              RemovePreset: () => Effect.die('unused'),
              TunePreset: () => Effect.die('unused'),
              ResetPreset: () => Effect.die('unused'),
              DeclinePresetOffer: () => Effect.die('unused'),
              RunIt: () => Effect.die('unused'),
              StopRunning: () => Effect.die('unused'),
              ApplyPreset: () => Effect.die('unused'),
              EditPreset: () => Effect.die('unused'),
              SetRunOutside: () => Effect.die('unused'),
              UndoAutomationChange: () => Effect.die('unused'),
              AnswerSettingChange: () => Effect.die('unused'),
              UndoSettingChange: () => Effect.die('unused'),
              GetSettingChanges: () => Effect.die('unused'),
              SetAutomationPostsReviews: () => Effect.die('unused'),
              SetAutomationsPaused: () => Effect.die('unused'),
              SetAgentsAtOnce: () => Effect.die('unused'),
              SetFolderWait: () => Effect.die('unused'),
              SetPlansAndReviews: () => Effect.die('unused'),
              SetNewProjectDefaults: () => Effect.die('unused'),
              GetTaskFolders: () => Effect.die('unused'),
              GetStorageSize: () => Effect.die('unused'),
              CleanUpFolders: () => Effect.die('unused'),
              RemoveTaskFolder: () => Effect.die('unused'),
              MoveInLine: () => Effect.die('unused'),
              LineOldestFirst: () => Effect.die('unused'),
              StartAnyway: () => Effect.die('unused'),
              StartAccountSignIn: () => Effect.die('unused'),
              GetAccountSignIn: () => Effect.die('unused'),
              PasteAccountSignInCode: () => Effect.die('unused'),
              CancelAccountSignIn: () => Effect.die('unused'),
              GetThreadItem: () => Effect.die('unused'),
              GetThreadItems: () => Effect.die('unused'),
              ReadOutput: () => Effect.die('unused'),
              ReadDocument: () => Effect.die('unused'),
              ListCanvases: () => Effect.succeed([]),
              ListArtifactsDrawing: () => Effect.succeed([]),
              GetCanvas: () => Effect.die('unused'),
              ReadCanvasText: () => Effect.die('unused'),
              FindCode: () => Effect.die('unused'),
              ReadCode: () => Effect.die('unused'),
              OpenCode: () => Effect.die('unused'),
              GetCoordinator: () => Effect.die('unused'),
              StartTask: () => Effect.die('unused'),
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
              SwitchAgent: () => Effect.die('unused'),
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
              GetArtifactsPlace: () => Effect.die('unused'),
              ListRepositoryFolders: () => Effect.die('unused'),
              SetArtifactsHome: () => Effect.void,
              SaveCanvas: () => Effect.void,
              StopSavingCanvas: () => Effect.void,
              SeeCanvas: () => Effect.void,
              DeleteCanvas: () => Effect.void,
              // What was sent, said back in the error, so the test reads what crossed the port.
              SetThreadGoal: () => Effect.die('unused'),
              Send: ({ body, images }) =>
                images === undefined
                  ? Effect.void
                  : Effect.fail(new ApiError({ reason: 'Echo', message: `${body}: ${images.map((image) => image.name ?? '').join(',')}` })),
              TakeBack: () => Effect.die('unused'),
              UndoTurn: () => Effect.die('unused'),
              AnswerQuestion: () => Effect.void,
              Answer: () => Effect.void,
              ListSkills: () => Effect.die('unused'),
              FindSkills: () => Effect.die('unused'),
              StageSkill: () => Effect.die('unused'),
              ApproveSkill: () => Effect.die('unused'),
              CheckSkillUpdates: () => Effect.die('unused'),
              RollBackSkill: () => Effect.die('unused'),
              UninstallSkill: () => Effect.die('unused'),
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
              GetConnectGuide: () => Effect.die('unused'),
              FindServer: () => Effect.die('unused'),
              ConnectCli: () => Effect.die('unused'),
              CheckConnection: () => Effect.die('unused'),
              Disconnect: () => Effect.void,
              ListIssues: () => Effect.succeed({ issues: [] }),
              MarkReady: () => Effect.void,
              PostScreenshots: () => Effect.void,
              SetUsageLimit: () => Effect.void,
              GetProjectRules: () => Effect.die('unused'),
              GetProjectNotes: () => Effect.succeed([]),
              DropProjectNote: () => Effect.void,
              EditProjectNote: () => Effect.void,
              GetVocabulary: () => Effect.die('unused'),
              RenameProject: () => Effect.die('unused'),
              SetProjectInk: () => Effect.die('unused'),
              GetProjectTracker: () => Effect.die('unused'),
              SetProjectTracker: () => Effect.die('unused'),
              ListContainers: () => Effect.die('unused'),
              RemoveProject: () => Effect.die('unused'),
              GetRepositories: () => Effect.die('unused'),
              AddRepositories: () => Effect.die('unused'),
              LeaveOutRepository: () => Effect.die('unused'),
              AddParentRemote: () => Effect.die('unused'),
              SetRepository: () => Effect.die('unused'),
              CreateBranch: () => Effect.die('unused'),
              SetProjectRules: () => Effect.die('unused'),
              SetProjectAccounts: () => Effect.void,
              RenameAccount: () => Effect.void,
              RemoveAccount: () => Effect.void,
              SignOutAccount: () => Effect.die('unused'),
              OrderAccounts: () => Effect.void,
              AddAccount: () => Effect.die('unused'),
              FindAccounts: () => Effect.succeed({ found: [] }),
              SignInAccount: () => Effect.succeed({ line: 'codex login', opened: false }),
              OpenChange: () => Effect.void,
              SkipReview: () => Effect.void,
              ShapeTask: () => Effect.void,
              SetReviewAfterMerge: () => Effect.void,
              Ship: () => Effect.void,
              RouteShip: () => Effect.void,
              FixAfterMerge: () => Effect.die('unused'),
              LeaveAfterMerge: () => Effect.die('unused'),
              RefreshTask: () => Effect.void,
              StopListening: () => Effect.void,
              AttachPullRequest: () =>
                Effect.succeed({ kind: 'attached' as const, name: 'PR #1', source: 'main', started: false, kept: 0, own: 0 }),
              ReadBackgroundOutput: () => Effect.succeed({ text: '', dropped: 0 }),
              StopBackground: () => Effect.void,
              ClearBackground: () => Effect.void,
              RunProject: () => Effect.die('unused'),
              KeepRunnable: () => Effect.die('unused'),
              DropRunnable: () => Effect.void,
              OrderRunnables: () => Effect.void,
              GetRepositoryScripts: () => Effect.succeed([]),
              GetRunnableRefs: () => Effect.succeed([]),
              StopLaunch: () => Effect.void,
              ReadLaunchOutput: () => Effect.succeed({ text: '', dropped: 0 }),
              ListLaunches: () => Effect.succeed([]),
              OpenTerminal: () => Effect.die('unused'),
              ListTerminals: () => Effect.succeed([]),
              AttachTerminal: () => Stream.die('unused'),
              WriteTerminal: () => Effect.die('unused'),
              ResizeTerminal: () => Effect.die('unused'),
              CloseTerminal: () => Effect.die('unused'),
              ClearLaunch: () => Effect.void,
              PreferIssueCards: () => Effect.void,
              SetTaskIssuePart: () => Effect.void,
              Watch: ({ since }) =>
                Stream.make({
                  _tag: 'Changed' as const,
                  cursor: (since ?? 0) + 1,
                  aggregateType: 'task',
                  aggregateId: 't1',
                  projectId: 'p1',
                  threadId: 'th1',
                }),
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
        assert.deepStrictEqual(
          (yield* Stream.runCollect(client.Watch({ since: 41 }))).map((event) => event._tag === 'Changed' && event.cursor),
          [42],
        )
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
            const handlers = apiLayer({
              Status: () => Effect.succeed({ apiVersion: API_VERSION, appVersion: 'x', agents: [] }),
            } as never)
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
        assert.include(refused.message, `version ${API_VERSION + 1}`)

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
  it('are those marked for it, whichever way they were marked, as a home tells its window', () => {
    for (const tag of SOCKET_CALLS) assert.isTrue(socketCanCall(tag), tag)
    for (const tag of ['ListProjects', 'WatchFrom', 'FindHomeFolders', 'CloneRepository', 'OpenProject']) assert.include(SOCKET_CALLS, tag)
    // A home is set up from its window: its code hosts connected and its agents signed in there.
    for (const tag of ['ConnectToken', 'StartSignIn', 'ConnectCli', 'AddAccount', 'StartAccountSignIn', 'PasteAccountSignInCode'])
      assert.include(SOCKET_CALLS, tag)
    // A home's status line: its runs, and terminals opened there, read and typed into, the stream of what they print too.
    for (const tag of ['ListLaunches', 'StopLaunch', 'OpenTerminal', 'ListTerminals', 'AttachTerminal', 'WriteTerminal', 'CloseTerminal'])
      assert.include(SOCKET_CALLS, tag)
    // Putting a repository on a host, a project's tracker, and the person's word stay with the person's own window.
    for (const tag of ['PublishRepository', 'ListRepositoryOwners', 'SetProjectTracker', 'ListContainers', 'Answer'])
      assert.notInclude(SOCKET_CALLS, tag)
    // Where a plan runs is chosen and started from any window, a remote home's too.
    for (const tag of ['StartPlan', 'PlacePlan']) assert.include(SOCKET_CALLS, tag)
    // The home's own settings change from its window; a project's rules stay with the project's own settings.
    for (const tag of ['SetAgentsAtOnce', 'SetPlansAndReviews', 'SetPostTeamReviews', 'ListPresets', 'SetFolderWait', 'GetTaskFolders'])
      assert.include(SOCKET_CALLS, tag)
    for (const tag of ['SetProjectRules', 'SetRunOutside', 'CleanUpFolders', 'RemoveTaskFolder', 'RemovePreset'])
      assert.notInclude(SOCKET_CALLS, tag)
    // Its MCP servers and skills show and change there too; a server's sign-in opens a browser where it runs, so stays.
    for (const tag of ['GetAgentTools', 'ListSkills', 'AddServer', 'ApproveSkill']) assert.include(SOCKET_CALLS, tag)
    assert.notInclude(SOCKET_CALLS, 'SignInToolServer')
  })
})
