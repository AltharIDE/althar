import { CheckoutAsk, AttentionRequest, Irreversible, LimitCall, StuckStep, QuestionField, plainTitle } from '@althar/contracts'
import { Effect, Option, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { backgroundOf, questionTitle } from '../../policy/permissions/questions'
import { field, parse, text } from '../../connections/codeHosts/changeSnapshot'
import { shortCommand } from '../../policy/rules/shellCommands'
import { causeOf } from '../../agents/installs/startCause'

/*
 * A call that waits on the person, as every screen shows it: a permission, an agent's question, a step that needs them,
 * or what Althar asks before a Local task takes a checkout; and the calls that wait, in a project or in every one.
 */

const decodeFields = Schema.decodeUnknownOption(Schema.Array(QuestionField))

/** An agent's question as its call keeps it: what it asks, and once answered, what was said. */
export const questionOf = (payload: unknown) => ({
  message: text(payload, 'message'),
  fields: Option.getOrElse(decodeFields(field(payload, 'fields')), () => []),
})

/** An agent's question as a call shows it: what it asks, why, and who asks. */
const askedOf = (payload: unknown, asker: { readonly agentId?: string | null; readonly model?: string | null }) => {
  const asked = questionOf(payload)
  // What the agent said before, else what its question says past its headline.
  const why = text(payload, 'why') || backgroundOf(asked.fields[0]?.question ?? asked.message)
  return {
    ...asked,
    ...(why === '' ? {} : { why }),
    ...(asker.agentId == null ? {} : { askedBy: { agentId: asker.agentId, model: asker.model ?? null } }),
  }
}

const decodeLimit = Schema.decodeUnknownOption(LimitCall)
const decodeAlways = Schema.decodeUnknownOption(AttentionRequest.fields.always)

const isStuckWhy = Schema.is(StuckStep.fields.why)

/** A step that needs the person, as its call's payload holds it. */
export const stuckOf = (payload: unknown): StuckStep => {
  const step = text(payload, 'step')
  const why = text(payload, 'why')
  const detail = field(payload, 'detail')
  const agentId = field(payload, 'agentId')
  const round = field(payload, 'round')
  const open = field(payload, 'open')
  const tried = field(payload, 'tried')
  const limit = Option.getOrUndefined(decodeLimit(field(payload, 'limit')))
  const service = field(payload, 'service')
  const model = field(payload, 'model')
  const provider = field(payload, 'provider')
  return {
    step: step === 'review' || step === 'settle' || step === 'publish' ? step : 'implement',
    why: isStuckWhy(why) ? why : 'failed_to_start',
    detail: typeof detail === 'string' ? detail : null,
    agentId: typeof agentId === 'string' ? agentId : null,
    round: typeof round === 'number' ? round : 0,
    open: typeof open === 'number' ? open : 0,
    ...(Array.isArray(tried)
      ? {
          tried: tried.filter(
            (each): each is 'carried_on' | 'restarted' | 'redirected' =>
              each === 'carried_on' || each === 'restarted' || each === 'redirected',
          ),
        }
      : {}),
    ...(limit === undefined ? {} : { limit }),
    ...(typeof service === 'string' ? { service } : {}),
    ...(typeof model === 'string' ? { model } : {}),
    ...(typeof provider === 'string' ? { provider } : {}),
    ...(why === 'local_cause' ? { cause: causeOf(field(payload, 'cause')) } : {}),
    ...(typeof field(payload, 'into') === 'string' ? { into: text(payload, 'into') } : {}),
    ...(field(payload, 'queued') === true ? { queued: true } : {}),
  }
}

/** What a checkout's ask says at a glance, as a card's headline: on another branch, or with changes not committed (ADR-091). */
const checkoutTitle = (payload: unknown) =>
  text(payload, 'holdup') === 'branch'
    ? `${text(payload, 'repository') || 'Local'} is on another branch`
    : // A step of git's under way says so: nothing it tracks may have changed, and there is nothing to commit (DEV-322).
      text(payload, 'midway') !== ''
      ? `${text(payload, 'repository') || 'Local'} is in the middle of a ${text(payload, 'midway')}`
      : `${text(payload, 'repository') || 'Local'} has uncommitted changes`

/** Where a call that waited reached the person besides the window, and whether its lead was set aside to go on (docs/decisions/097). */
const reachedOf = (payload: unknown) => {
  const reached = field(payload, 'reached')
  const device = text(reached, 'device')
  const at = text(reached, 'at')
  return {
    ...(device === '' || at === '' ? {} : { reached: { device, at } }),
    ...(field(payload, 'setAside') === true ? { setAside: true } : {}),
  }
}

/** A call that waits on the person, as a screen shows it: what was asked, why it waits, and, for a step that needs them, which and why. */
export const callOf = (request: {
  readonly id: string
  readonly kind: string
  readonly payload: string
  readonly createdAt: string
  /** For a question: the agent and model of the session that asked. */
  readonly askerAgentId?: string | null
  readonly askerModel?: string | null
}) => {
  const payload = parse(request.payload)
  const command = text(payload, 'command') || null
  return {
    id: request.id,
    kind:
      request.kind === 'stuck'
        ? ('stuck' as const)
        : request.kind === 'question'
          ? ('question' as const)
          : request.kind === 'checkout'
            ? ('checkout' as const)
            : ('permission' as const),
    title:
      request.kind === 'question'
        ? questionTitle(questionOf(payload))
        : request.kind === 'checkout'
          ? checkoutTitle(payload)
          : plainTitle(text(payload, 'title')),
    // With all a contradicted call was said to be, which a notification leaves out (`policy/rules/changedCalls.ts`).
    reason: [text(payload, 'reason'), text(payload, 'said')].filter((said) => said !== '').join(' '),
    command,
    ...(command === null ? {} : { label: shortCommand(command) }),
    // A permission the rules keep for the person whatever they let through: no "always allow" can answer it.
    ...(request.kind === 'permission' && field(payload, 'held') === true ? { held: true } : {}),
    // What a permission that can't be undone says on its card (ADR-097).
    ...Option.match(
      request.kind === 'permission' ? Schema.decodeUnknownOption(Irreversible)(field(payload, 'irreversible')) : Option.none(),
      { onNone: () => ({}), onSome: (irreversible) => ({ irreversible }) },
    ),
    ...reachedOf(payload),
    stuck: request.kind === 'stuck' ? stuckOf(payload) : null,
    // What Althar asks before a Local task takes a checkout (ADR-091).
    ...Option.match(request.kind === 'checkout' ? Schema.decodeUnknownOption(CheckoutAsk)(payload) : Option.none(), {
      onNone: () => ({}),
      onSome: (checkout) => ({ checkout }),
    }),
    ...(request.kind === 'question'
      ? { question: askedOf(payload, { agentId: request.askerAgentId ?? null, model: request.askerModel ?? null }) }
      : {}),
    // What an "always" would keep, for a permission that says (ADR-018); earlier ones don't.
    ...Option.match(decodeAlways(field(payload, 'always')), {
      onNone: () => ({}),
      onSome: (always) => (always === undefined ? {} : { always }),
    }),
    createdAt: request.createdAt,
  }
}

/** The calls that wait on the person, in a project or, with none, in every one not archived, as the store has them. */
export const callRows = (projectId: string | null) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const where = projectId === null ? sql`p.archived_at IS NULL` : sql`a.project_id = ${projectId}`
    // A task's calls, and the questions a project's coordinator asks in its conversation.
    return yield* sql<{
      id: string
      kind: string
      payload: string
      createdAt: string
      projectId: string
      taskId: string | null
      threadId: string
      taskTitle: string | null
      taskSlug: string | null
      projectName: string
      askerAgentId: string | null
      askerModel: string | null
    }>`
      SELECT id, kind, payload, created_at, project_id, task_id, thread_id, task_title, task_slug, project_name,
        (SELECT agent_id FROM provider_sessions WHERE id = asker) AS asker_agent_id,
        (SELECT model FROM provider_sessions WHERE id = asker) AS asker_model
      FROM (
        SELECT a.id, a.kind, a.payload, a.created_at, a.project_id, k.id AS task_id, t.id AS thread_id, k.title AS task_title, k.slug AS task_slug,
          p.name AS project_name, a.provider_session_id AS asker
        FROM attention_requests a JOIN tasks k ON k.id = a.task_id JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        JOIN projects p ON p.id = a.project_id
        WHERE ${where} AND a.state = 'open'
        UNION ALL
        SELECT a.id, a.kind, a.payload, a.created_at, a.project_id, NULL, t.id, NULL, NULL, p.name, a.provider_session_id
        FROM attention_requests a JOIN threads t ON t.id = a.thread_id AND t.kind = 'coordinator'
        JOIN projects p ON p.id = a.project_id
        WHERE ${where} AND a.state = 'open' AND a.task_id IS NULL AND a.kind = 'question')
      ORDER BY created_at, id`
  })

/** The calls that wait on the person, in one project or every one, oldest first, each with its task. */
export const callsIn = (projectId: string | null) =>
  Effect.gen(function* () {
    const calls = yield* callRows(projectId)
    return calls.map((call) => ({
      projectId: call.projectId,
      call: {
        ...callOf(call),
        taskId: call.taskId,
        threadId: call.threadId,
        taskTitle: call.taskTitle,
        taskSlug: call.taskSlug,
      },
    }))
  })
