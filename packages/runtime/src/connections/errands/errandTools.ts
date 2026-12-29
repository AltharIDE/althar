import { Effect, Schema } from 'effect'

import type { Errands } from './errands'
import { errandWaitKinds, unwatchedStep } from './errandWaits'
import { defineTool, POOL, type Tool } from '../../store/tools/toolDefinition'
import { ToolRefused } from '../../kit/errors/toolErrors'

const Step = Schema.Struct({
  key: Schema.String,
  tool: Schema.String,
  taskId: Schema.optional(Schema.String),
  target: Schema.String,
  head: Schema.optional(Schema.String),
  branch: Schema.optional(Schema.String),
  says: Schema.optional(Schema.String),
  request: Schema.Record(Schema.String, Schema.Unknown),
  waits: Schema.Array(
    Schema.Struct({
      kind: Schema.String,
      target: Schema.String,
      since: Schema.optional(Schema.String),
      says: Schema.optional(Schema.String),
    }),
  ),
})
const Kept = Schema.Struct({ message: Schema.String, steps: Schema.Array(Step) })
const Changed = Schema.Struct({ errand: Schema.String, message: Schema.optional(Schema.String), reason: Schema.optional(Schema.String) })
/** What an errand tool says of arguments it can't read, whatever didn't fit. */
const unreadable = () => 'The errand arguments do not match the tool’s input.'

/** Record and manage waits only. Acting tools are later tasks. */
export const errandTools = (errands: typeof Errands.Service): ReadonlyArray<Tool> => [
  defineTool({
    name: 'read_turn',
    roles: POOL,
    inReview: true,
    description:
      'Read this live turn’s origin, byPerson, the ids of its messages from the person, and of those from a client on the local socket (socketMessages). Only the person’s messages or an open errand can authorize an asked-for tool; a socket’s message gives none of their word, though set_goal may name one that asked for a goal.',
    input: { type: 'object', properties: {} },
    call: (_, access) => Effect.map(errands.turn(access), JSON.stringify),
  }),
  defineTool({
    name: 'keep_errand',
    roles: POOL,
    description: `Keep what the person asked for later, from their message id in this turn (read_turn). Steps run in order. taskId accepts any task’s slug or internal id in this project. Each step needs key, tool, target, request (the tool’s semantic arguments only; no message/errand/step), and nonempty waits [{kind, target}]. Watched kinds: ${errandWaitKinds.join(', ')}; other kinds are refused. review_settled, checks_passed and lead_done target a task by slug or id, and results already recorded for that task can meet the wait. For "once the task’s PR is ready and green, merge it, then tag its merge commit vX", keep these two steps: {key:"merge",tool:"merge_pull_request",taskId:"<slug>",target:"task:<slug>",request:{},waits:[{kind:"task_pull_request",target:"<slug>"}]} then {key:"tag",tool:"push_tag",taskId:"<slug>",target:"<owner/repo> tag vX",request:{tag:"vX",commit:"task:<slug>"},waits:[{kind:"task_merged",target:"<slug>"}]}. Omit head and branch for these task references: the merge watcher binds the PR when ready, checks its gates, and wakes you with merge_pull_request {errand,step:"merge"}; after that step confirms the merge, the tag watcher wakes you with the tag call. No further person message is needed. A merge of task:<slug> is of all the task’s open pull requests: each is merged in turn, in the order its card shows, as a step of its own (merge, merge-2, …), and task_merged is met once all of them are in. For an already known merge, use merge_pull_request on their message and the head you read; it keeps the concrete merge errand for you. Other release steps bind the targets and requests their tools describe: checks/post-merge/required-check-missing target a commit; run targets a tag whose run needs approval, its approve_release_run step naming that run’s workflow (request {tag, workflow, gate?}); draft targets a tag whose draft exists. merge_line/merge_queue/merge_train/merge_in_flight and checks are the concrete merge watcher’s waits. A step Althar can’t watch is refused with why, so keep it another way: a merge goes by its task (above), or, for a pull request open already, through merge_pull_request itself, never by a link, title or branch here; a release step targets its repository and tag as above; any other tool waits only on review_settled, checks_passed or lead_done. Only a window or paired-device message gives their word. Give each step says, the step in a few plain words for the person ("Merge the 0.9.0 pull request", "Tag v0.9.0"), and each wait says, what it waits for after "once" ("it’s open", "its checks pass"): the thread shows those, never the tool, kind or branch. No action happens while keeping.`,
    input: {
      type: 'object',
      properties: {
        message: { type: 'string' },
        steps: {
          type: 'array',
          items: {
            type: 'object',
            properties: {
              key: { type: 'string' },
              tool: { type: 'string' },
              taskId: {
                type: 'string',
                description: 'The task slug from list_tasks/read_task, or its internal id. Any task in this project.',
              },
              target: { type: 'string' },
              head: { type: 'string' },
              branch: { type: 'string' },
              says: { type: 'string' },
              request: { type: 'object' },
              waits: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    kind: { type: 'string', enum: errandWaitKinds },
                    target: { type: 'string' },
                    since: { type: 'string' },
                    says: { type: 'string' },
                  },
                  required: ['kind', 'target'],
                },
              },
            },
            required: ['key', 'tool', 'target', 'request', 'waits'],
          },
        },
      },
      required: ['message', 'steps'],
    },
    decode: Kept,
    unreadable,
    call: (kept, access) => {
      // A step nothing of Althar's would watch is refused now, with why, rather than kept to sit on hold.
      for (const step of kept.steps) {
        const why = unwatchedStep(step)
        if (why !== null) return Effect.fail(new ToolRefused({ message: `Step ${step.key}: ${why} Nothing was kept.` }))
      }
      return errands.keep(access, kept.message, kept.steps)
    },
  }),
  defineTool({
    name: 'read_errands',
    roles: POOL,
    description: 'Read this thread’s open errands, including their ids, words, steps, heads and waits.',
    input: { type: 'object', properties: {} },
    call: (_, access) => errands.list(access),
  }),
  ...(['pause', 'resume', 'cancel'] as const).map((how) =>
    defineTool({
      name: `${how}_errand`,
      roles: POOL,
      description: `${how === 'pause' ? 'Pause an errand for an objection and say why. Resume needs the person’s fresh word.' : how === 'resume' ? 'Resume a paused errand on a fresh message from the person in this turn.' : 'Call off an errand on the person’s message in this turn.'}`,
      input: {
        type: 'object',
        properties: { errand: { type: 'string' }, message: { type: 'string' }, reason: { type: 'string' } },
        required: ['errand', ...(how === 'pause' ? ['reason'] : ['message'])],
      },
      decode: Changed,
      unreadable,
      call: (changed, access) =>
        how === 'pause'
          ? errands.pause(access, changed.errand, changed.reason ?? 'An objection needs the person’s word again.')
          : how === 'resume'
            ? errands.resume(access, changed.errand, changed.message ?? '')
            : errands.cancel(access, changed.errand, changed.message ?? ''),
    }),
  ),
]
