import { createHash } from 'node:crypto'

import { type CommandEnvelope, Ids, newId, type ProjectId } from '@althar/domain'
import { canonicalJson, Commands, type Ledger, sha256Hex } from '@althar/persistence-sqlite'
import {
  type FieldAnswer,
  type Question,
  type QuestionAnswer,
  answerWords,
  type QuestionField,
  questionContent,
  takesWords,
} from '@althar/provider-adapters'
import { Cause, Context, Deferred, Effect, Layer, Schema } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { moveAttention, openAttention } from '../../store/records/attentionRequests'
import { AttentionClosed, NotFound, QuestionUnanswered } from '../../kit/errors/errors'
import { Instance } from '../../store/instance/instance'
import { Live } from '../../store/instance/live'
import { moveSession, releaseSession } from './permissions'
import { FollowUps, type Owed } from '../../store/records/followUps'
import { change, fact, timestamp } from '../../store/records/records'
import { type DecisionSender, decidedFrom, envelope } from '../../store/records/envelope'
import { addItem, updateItem } from '../../store/threads/threads'
import { contentOf } from '../../store/threads/itemContent'

/*
 * Questions an agent asks the person (DEV-13), such as Claude Code's
 * AskUserQuestion. A question is the thread's, not the session's: it is
 * recorded as a call waiting on the person and as an item of the thread,
 * and it waits until the person answers. While the agent that asked is
 * still waiting, the answer goes straight back to it. If its session has
 * gone meanwhile (Althar restarted, the agent went, another took the thread
 * over) the question stays, and its answer is told to whichever agent is on
 * the thread next. It is withdrawn only when the agent takes it back, its
 * turn is stopped, or its task is stopped or abandoned.
 */

/** Where a question comes from. */
export interface AskContext {
  readonly projectId: ProjectId
  readonly threadId: string
  /** The task the session works on; none for the coordinator. */
  readonly taskId: string | null
  /** The provider session's row id. */
  readonly sessionId: string
}

/** What a question keeps in its call: where it was asked, and what. */
export interface QuestionPayload {
  readonly threadId: string
  readonly sessionId: string
  readonly itemId: string
  readonly toolCallId: string | null
  readonly message: string
  readonly fields: ReadonlyArray<QuestionField>
  /** Why it asks, in a line: what the agent said just before, as the home shows it under the question. */
  readonly why?: string
  /** What the person said, by field, once answered. */
  readonly answers?: Readonly<Record<string, FieldAnswer>>
  /**
   * Answered while every agent this machine runs at once was busy: since
   * when its answer waits to be told, which it is once there is a place
   * (workflow/busy/busy.ts). Gone once told.
   */
  readonly waitsForPlace?: string
  /** The message its answer was put in the thread's queue as, where its agent had gone: while that waits, the queue says it. */
  readonly toldAs?: string
  /**
   * What is owed of its telling (a work item, store/records/followUps.ts), kept with the answer: until that is over, the answer
   * is on its way to the agent that asked, or to the queue, in this launch or the next. A replay leaves the answer to it
   * (store/threads/threads.ts). An earlier release kept the launch that told it here, which owes nothing.
   */
  readonly telling?: string
  /** Withdrawn because the agent took it back or its turn was stopped. */
  readonly withdrawn?: 'turn'
  /** Whether to run an automation, which Althar asks: its answer is told to nobody. */
  readonly automationId?: string
}

/** What answering came to: told to the agent waiting on it, or to be told to the one on the thread next. */
export type Answered =
  /** Told; or, `kept`, to be told once there is a place among the agents at work here: nothing more to do now either way. */
  | { readonly told: true; readonly kept?: true }
  | {
      readonly told: false
      readonly threadId: string
      readonly taskId: string | null
      readonly projectId: ProjectId
      readonly body: string
      /** The telling, owed with the answer until it is over (`tellAnswer`); none where nobody is told, as of a question of Althar's own. */
      readonly owed?: Owed
    }

interface Waiting {
  readonly deferred: Deferred.Deferred<QuestionAnswer>
  readonly context: AskContext
  readonly question: Question
  /** Its session went: the question stays for the person, and nothing withdraws it on the way out. */
  released: boolean
}

/** Markdown's marks taken off, as a line shows words: code, emphasis, headings, list marks, links. */
const plain = (text: string) =>
  text
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/`([^`]*)`/g, '$1')
    .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/(\*\*|__|~~)/g, '')
    .replace(/^\s{0,3}(#{1,6}\s+|[-*+]\s+|\d+[.)]\s+|>\s?)/gm, '')
    .replace(/\s+/g, ' ')
    .trim()

/** How long a card's headline may be: a decision in a few words, not a paragraph. */
const HEADLINE_LENGTH = 110

/**
 * A question as a card says it: its first sentence, plain, cut at a word
 * where even that runs long. An agent that asks in one line is shown as it
 * wrote it; one that sends a paragraph gets a headline, and the whole of it
 * is in the thread.
 */
export const headlineOf = (asked: string): string => {
  const words = plain(asked)
  const first = /^.*?[.?!](?=\s|$)/.exec(words)?.[0] ?? words
  if (first.length <= HEADLINE_LENGTH) return first
  const cut = first.slice(0, HEADLINE_LENGTH - 1)
  return `${cut.slice(0, cut.lastIndexOf(' ') > 0 ? cut.lastIndexOf(' ') : cut.length).replace(/[,;:\s]+$/, '')}…`
}

/** What a question says after its headline: the background a card clamps. Nothing where the headline was all of it. */
export const backgroundOf = (asked: string): string => {
  const words = plain(asked)
  const head = headlineOf(asked)
  return head.endsWith('…') ? words : words.slice(head.length).trim()
}

/**
 * The question in a line, for the call's title: what it asks first, as a
 * headline. An agent asking several at once says little in its message
 * ("Please answer the following questions."), so the first question names them.
 */
export const questionTitle = (payload: Pick<QuestionPayload, 'message' | 'fields'>) =>
  headlineOf(payload.fields[0]?.question ?? payload.message)

/** How long a why may be: a line or two under the question. */
const WHY_LENGTH = 200

/**
 * Why an agent asks, from what it said just before: its last paragraph that
 * isn't a question itself (that one is asked anyway), plain, and only its
 * last sentences, as many as fit. Nothing where it said nothing first.
 */
export const reasonOf = (said: string | undefined, asked: ReadonlyArray<string>): string | undefined => {
  if (said === undefined) return undefined
  const paragraphs = said
    .split(/\n\s*\n/)
    .map(plain)
    .filter((paragraph) => paragraph !== '')
  const why = paragraphs
    .toReversed()
    .slice(0, 2)
    .find((paragraph) => !paragraph.endsWith('?') && !asked.includes(paragraph))
  if (why === undefined) return undefined
  // From its end, the sentences that fit; a first one that doesn't fit is cut at a word.
  const sentences = why.split(/(?<=[.!:;])\s+/)
  let kept = ''
  for (const sentence of sentences.toReversed()) {
    const next = kept === '' ? sentence : `${sentence} ${kept}`
    if (next.length > WHY_LENGTH) break
    kept = next
  }
  if (kept !== '') return kept
  const cut = why.slice(0, WHY_LENGTH - 1)
  return `${cut.slice(0, cut.lastIndexOf(' ') > 0 ? cut.lastIndexOf(' ') : cut.length)}…`
}

/**
 * A question's call changed (answered, withdrawn): its thread item, which
 * shows it, is read again by every window showing the thread. Nothing for
 * a call that isn't a question.
 */
export const touchQuestion = (attentionId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ projectId: ProjectId; itemId: string; content: string }>`
      SELECT a.project_id, i.id AS item_id, i.content FROM attention_requests a
      JOIN thread_items i ON i.subject_id = a.id AND i.kind = 'question'
      WHERE a.id = ${attentionId} AND a.kind = 'question'`
    if (row !== undefined) yield* updateItem(row.projectId, row.itemId, 'question', contentOf('question', row.content) ?? {})
  })

/** A call's answer told to the agent on its thread next: one message, however often it is given, by the call. */
export const answeredOnce = (attentionId: string) =>
  `cmd_${createHash('sha256').update(`answered\u0000${attentionId}`).digest('hex').slice(0, 32)}`

/** The person's answer to a question whose agent has gone, as it is told to the one on its thread next. */
export const answerEnvelope = (threadId: string, attentionId: string) =>
  Effect.flatMap(Instance, ({ personId }) =>
    envelope('thread.send', { threadId, answered: attentionId }, answeredOnce(attentionId), personId),
  )

/** What an agent that didn't ask is told of a question and its answer. */
export const earlierWords = (payload: QuestionPayload) =>
  [
    'Earlier in this thread, the agent then on it asked the person a question. The person answered:',
    ...answerWords(payload.fields, payload.answers ?? {}),
  ].join('\n')

/** Keeps which message of the thread's queue tells an answer (`toldAs`), in the transaction that puts it there. */
export const answerQueued = (attentionId: string, inputId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ payload: string }>`SELECT payload FROM attention_requests WHERE id = ${attentionId} AND kind = 'question'`
    if (row === undefined) return
    const payload = JSON.parse(row.payload) as QuestionPayload
    yield* change('attention_requests', attentionId, { payload: JSON.stringify({ ...payload, toldAs: inputId } satisfies QuestionPayload) })
  })

/**
 * Tells an answer to the agent on its thread next, as `telling` does, ending what was owed of it once that is over. One that
 * couldn't be put in the thread's queue is told again as what follows from the answer (workflow/tasks/situations.ts). Queued,
 * with its agent not started, it stays owed for the next launch to start one, unless there is none to start; and so does one
 * the runtime closed on.
 */
export const tellAnswer = <A, E, R>(
  attentionId: string,
  { owed }: Extract<Answered, { readonly told: false }>,
  telling: Effect.Effect<A, E, R>,
) =>
  Effect.gen(function* () {
    if (owed === undefined) return yield* Effect.asVoid(telling)
    const followUps = yield* FollowUps
    const queued = Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const rows = yield* sql`
        SELECT 1 FROM attention_requests WHERE id = ${attentionId} AND payload ->> '$.toldAs' IS NOT NULL`
      return rows.length > 0
    }).pipe(Effect.catchCause(() => Effect.succeed(false)))
    yield* telling.pipe(
      Effect.andThen(followUps.forgo(owed)),
      Effect.tapError((error) =>
        (error as { _tag?: string } | null)?._tag === 'CoordinatorUnavailable' ? followUps.forgo(owed) : Effect.void,
      ),
      Effect.onError((cause) =>
        Cause.hasInterrupts(cause)
          ? followUps.drop(owed)
          : Effect.flatMap(queued, (kept) => (kept ? followUps.drop(owed) : followUps.release(owed))),
      ),
    )
  })

/** Where a store that had messages before keeps that its answers queued before `toldAs` have been given their questions. */
const LINKED = 'questions.queued_answers_linked'

/**
 * Gives each answer an earlier release left in a thread's queue its question (`toldAs`), which that release didn't keep: once
 * for a store, before any session starts; a new one, with no message yet, has none to give and keeps nothing. The command that
 * queued it named the question, and its receipt keeps the digest of what it carried, so each question answered on the thread is
 * tried against that, and only its own matches, whatever words others were answered in, and when. One still owed its telling
 * is given what is owed (`telling`), which one release owed without keeping so.
 */
export const linkQueuedAnswers = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const done = yield* sql`SELECT 1 FROM settings WHERE key = ${LINKED}`
  if (done.length > 0) return
  const said = yield* sql`SELECT 1 FROM user_inputs LIMIT 1`
  if (said.length === 0) return
  yield* sql.withTransaction(
    Effect.gen(function* () {
      const waiting = yield* sql<{ id: string; threadId: string; payloadDigest: string }>`
        SELECT u.id, u.thread_id, r.payload_digest FROM user_inputs u CROSS JOIN actors a
        JOIN command_receipts r ON r.actor_id = a.id AND r.command_id = u.command_id
        WHERE u.state IN ('queued', 'noted') AND u.sender_kind = 'internal' AND r.command_type = 'thread.send'`
      for (const threadId of new Set(waiting.map((input) => input.threadId))) {
        const told = new Map(waiting.flatMap((input) => (input.threadId === threadId ? [[input.payloadDigest, input.id] as const] : [])))
        const asked = yield* sql<{ id: string }>`
          SELECT id FROM attention_requests WHERE thread_id = ${threadId} AND kind = 'question' AND state = 'answered'`
        for (const { id } of asked) {
          // As `Commands.execute` makes a receipt's digest.
          const carried = { commandType: 'thread.send', onBehalfOf: null, payload: { threadId, answered: id } }
          const input = told.get(sha256Hex(canonicalJson(carried)))
          if (input !== undefined) yield* answerQueued(id, input)
        }
      }
      const owed = yield* sql<{ id: string; owed: string; payload: string }>`
        SELECT q.id, w.id AS owed, q.payload FROM work_items w JOIN attention_requests q ON q.id = w.subject_id
        WHERE w.kind = 'call_closed' AND w.state = 'claimed' AND q.kind = 'question' AND q.state = 'answered'`
      for (const one of owed) {
        const payload = JSON.parse(one.payload) as QuestionPayload
        yield* change('attention_requests', one.id, {
          payload: JSON.stringify({ ...payload, telling: one.owed } satisfies QuestionPayload),
        })
      }
      yield* sql`INSERT INTO settings ${sql.insert({ key: LINKED, value: 'true', updatedAt: yield* timestamp })}`
    }),
  )
}).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not give the answers queued before their questions', cause)))

type Store = SqlClient.SqlClient | Ledger | Commands | SecureRandom.SecureRandom | Instance | Live | FollowUps

export class Questions extends Context.Service<
  Questions,
  {
    /** Asks the person: the adapter's `onQuestion`. */
    ask(context: AskContext, question: Question): Effect.Effect<QuestionAnswer>
    /**
     * The person's answer, field by field; its decision keeps the client it came over (`sender`) and the envelope's device.
     * Not told, as by `tell`, it is the caller's to queue (`Sessions.send`, `answers`), by `tellAnswer`.
     */
    answer(input: {
      readonly envelope: CommandEnvelope
      readonly sender?: DecisionSender
      readonly attentionId: string
      readonly answers: Readonly<Record<string, FieldAnswer>>
      /** Kept, not told yet: there is no place for the agent to carry on (workflow/busy/busy.ts). */
      readonly keep?: boolean
    }): Effect.Effect<Answered, AttentionClosed | NotFound | QuestionUnanswered>
    /** Tells an answer that was kept: to the agent waiting on it, or, gone, as what is told to the one on its thread next. */
    tell(attentionId: string): Effect.Effect<Answered>
    /** A session has gone: what it asked stays open for the person, and is told to the agent on the thread next. */
    release(sessionId: string): Effect.Effect<void>
  }
>()('@althar/runtime/Questions') {
  static readonly layer: Layer.Layer<Questions, never, Store> = Layer.effect(
    Questions,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const instance = yield* Instance
      const live = yield* Live
      const followUps = yield* FollowUps
      const waiting = new Map<string, Waiting>()
      const run = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)
      yield* run(linkQueuedAnswers)

      /** Withdraws a question still open: the agent took it back, or its turn was stopped. Only the first call does anything. */
      const withdraw = (attentionId: string, waiter: Waiting) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          waiting.delete(attentionId)
          const withdrawn = yield* sql.withTransaction(
            Effect.gen(function* () {
              const [row] = yield* sql<{ state: string; payload: string }>`
                SELECT state, payload FROM attention_requests WHERE id = ${attentionId}`
              if (row?.state !== 'open') return false
              const payload = JSON.parse(row.payload) as QuestionPayload
              const revision = yield* moveAttention(attentionId, {
                to: 'withdrawn',
                set: { payload: JSON.stringify({ ...payload, withdrawn: 'turn' } satisfies QuestionPayload) },
                by: 'Questions.withdraw',
              })
              yield* fact({
                projectId: waiter.context.projectId,
                aggregateType: 'attention_request',
                aggregateId: attentionId,
                revision,
                type: 'attention_request.withdrawn',
                actorId: instance.systemId,
              })
              yield* touchQuestion(attentionId)
              yield* releaseSession(waiter.context.sessionId)
              return true
            }),
          )
          if (withdrawn)
            yield* live.publish({ _tag: 'AttentionClosed', threadId: waiter.context.threadId, attentionId, outcome: 'withdrawn' })
        })

      const ask = (askContext: AskContext, question: Question) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          // A form with nothing Althar can ask has nothing for the person to answer.
          if (question.fields.length === 0) return { action: 'cancel' } as const
          const attentionId = yield* newId(Ids.attentionRequest)
          const toolCallId = question.toolCallId ?? null
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const itemId = yield* addItem(
                { projectId: askContext.projectId, threadId: askContext.threadId, sessionId: askContext.sessionId },
                'question',
                {
                  attentionId,
                  message: question.message,
                  toolCallId,
                  fields: question.fields,
                },
              )
              const why = reasonOf(question.said, [question.message, ...question.fields.map((field) => field.question)])
              const payload: QuestionPayload = {
                threadId: askContext.threadId,
                sessionId: askContext.sessionId,
                itemId,
                toolCallId,
                message: question.message,
                fields: question.fields,
                ...(why === undefined ? {} : { why }),
              }
              yield* openAttention(
                {
                  id: attentionId,
                  projectId: askContext.projectId,
                  taskId: askContext.taskId,
                  kind: 'question',
                  addresseeActorId: instance.personId,
                  payload: JSON.stringify(payload),
                  // Its payload keeps them too, for a release (migration 0110).
                  threadId: askContext.threadId,
                  providerSessionId: askContext.sessionId === '' ? null : askContext.sessionId,
                  createdAt: yield* timestamp,
                },
                'Questions.ask',
              )
              yield* fact({
                projectId: askContext.projectId,
                aggregateType: 'attention_request',
                aggregateId: attentionId,
                revision: 1,
                type: 'attention_request.opened',
                payload: { question: questionTitle(payload) },
                actorId: instance.systemId,
              })
              const [session] = yield* sql<{ state: string }>`SELECT state FROM provider_sessions WHERE id = ${askContext.sessionId}`
              if (session?.state === 'active') yield* moveSession(askContext.sessionId, 'waiting_approval')
            }),
          )
          const waiter: Waiting = { deferred: yield* Deferred.make<QuestionAnswer>(), context: askContext, question, released: false }
          waiting.set(attentionId, waiter)
          yield* live.publish({
            _tag: 'AttentionNeeded',
            threadId: askContext.threadId,
            attentionId,
            title: questionTitle(question),
            reason: 'The agent asks.',
          })
          return yield* Deferred.await(waiter.deferred).pipe(
            Effect.onExit((exit) =>
              exit._tag === 'Success' || waiter.released ? Effect.void : Effect.ignore(run(withdraw(attentionId, waiter))),
            ),
          )
        })

      const answer = (input: {
        readonly envelope: CommandEnvelope
        readonly sender?: DecisionSender
        readonly attentionId: string
        readonly answers: Readonly<Record<string, FieldAnswer>>
        readonly keep?: boolean
      }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const commands = yield* Commands
          const [row] = yield* sql<{ projectId: ProjectId; taskId: string | null; payload: string; state: string }>`
            SELECT project_id, task_id, payload, state FROM attention_requests WHERE id = ${input.attentionId} AND kind = 'question'`
          if (row === undefined) return yield* new NotFound({ kind: 'attention_request', id: input.attentionId })
          if (row.state !== 'open') return yield* new AttentionClosed({ attentionId: input.attentionId })
          const payload = JSON.parse(row.payload) as QuestionPayload
          // Only what it asks, and every question it asks answered: an option picked, or words where words are taken.
          const answers: Record<string, FieldAnswer> = {}
          for (const field of payload.fields) {
            const said = input.answers[field.id]
            // Each option picked counts once, however often it was sent.
            const values = [...new Set(said?.values)].filter((value) => field.options.some((option) => option.value === value))
            const written = takesWords(field) ? (said?.words?.trim() ?? '') : ''
            // A number asked for is a number: other words would reach the agent as nothing.
            const words = field.type === 'number' && !Number.isFinite(Number(written)) ? '' : written
            const picked = field.multiple ? values : values.slice(0, 1)
            if (picked.length === 0 && words === '')
              return yield* new QuestionUnanswered({ attentionId: input.attentionId, field: field.id })
            answers[field.id] = { values: picked, ...(words === '' ? {} : { words }) }
          }
          const words = answerWords(payload.fields, answers)
          // The agent that asked may have gone: that the one on its thread next is told is owed with the answer, as nobody can
          // give it again. One kept is owed once it is told (`tell`), and Althar's own question is told to nobody.
          const tells = input.keep !== true && payload.automationId === undefined
          let owed: Owed | undefined
          yield* commands
            .execute({
              envelope: input.envelope,
              projectId: row.projectId,
              result: Schema.Void,
              handle: Effect.gen(function* () {
                const [now] = yield* sql<{ state: string }>`SELECT state FROM attention_requests WHERE id = ${input.attentionId}`
                if (now?.state !== 'open') return yield* new AttentionClosed({ attentionId: input.attentionId })
                const at = yield* timestamp
                if (tells) owed = yield* owes(row.projectId, payload.threadId, input.attentionId)
                const revision = yield* moveAttention(input.attentionId, {
                  to: 'answered',
                  set: {
                    answeredAt: at,
                    payload: JSON.stringify({
                      ...payload,
                      answers,
                      ...(input.keep === true ? { waitsForPlace: at } : {}),
                      ...(owed === undefined ? {} : { telling: owed.id }),
                    } satisfies QuestionPayload),
                  },
                  by: 'Questions.answer',
                })
                yield* fact({
                  projectId: row.projectId,
                  aggregateType: 'attention_request',
                  aggregateId: input.attentionId,
                  revision,
                  type: 'attention_request.answered',
                  payload: { answers },
                  actorId: input.envelope.actorId,
                  commandId: input.envelope.commandId,
                })
                const decisionId = yield* newId(Ids.decision)
                yield* sql`INSERT INTO decisions ${sql.insert({
                  id: decisionId,
                  projectId: row.projectId,
                  attentionRequestId: input.attentionId,
                  outcome: 'answer',
                  reason: words.join('\n'),
                  decidedByActorId: input.envelope.actorId,
                  ...decidedFrom(input.sender, input.envelope),
                  decidedAt: at,
                })}`
                yield* fact({
                  projectId: row.projectId,
                  aggregateType: 'decision',
                  aggregateId: decisionId,
                  revision: 1,
                  type: 'decision.made',
                  payload: { answers },
                  actorId: input.envelope.actorId,
                  commandId: input.envelope.commandId,
                })
                yield* touchQuestion(input.attentionId)
                yield* releaseSession(payload.sessionId)
              }),
            })
            .pipe(Effect.onError(() => Effect.suspend(() => (owed === undefined ? Effect.void : followUps.drop(owed)))))
          yield* live.publish({ _tag: 'AttentionClosed', threadId: payload.threadId, attentionId: input.attentionId, outcome: 'answered' })
          // Kept, the agent waiting on it waits on, until there is a place for it to carry on.
          if (input.keep === true) return { told: true, kept: true } as const
          return yield* told(input.attentionId, { ...payload, answers }, row, owed)
        }).pipe(
          Effect.catchTags({
            SqlError: Effect.die,
            SchemaError: Effect.die,
            CommandIdReused: Effect.die,
            RowNotFound: Effect.die,
            RevisionConflict: Effect.die,
          }),
        )

      /** An answer's telling, owed in the transaction that writes it. */
      const owes = (projectId: ProjectId, threadId: string, attentionId: string) =>
        followUps.owe(projectId, { _tag: 'AttentionClosed', threadId, attentionId, outcome: 'answered' })

      /** Tells the agent waiting on an answer, unless its session went meanwhile; then what its thread is told next. */
      const told = (
        attentionId: string,
        payload: QuestionPayload,
        row: { readonly taskId: string | null; readonly projectId: ProjectId },
        owed: Owed | undefined,
      ) =>
        Effect.gen(function* () {
          const answers = payload.answers ?? {}
          const waiter = waiting.get(attentionId)
          waiting.delete(attentionId)
          const reached =
            waiter !== undefined &&
            !waiter.released &&
            (yield* Deferred.succeed(waiter.deferred, { action: 'accept', content: questionContent(waiter.question, answers) }))
          if (reached) {
            if (owed !== undefined) yield* followUps.forgo(owed)
            return { told: true } as const
          }
          return {
            told: false,
            threadId: payload.threadId,
            taskId: row.taskId,
            projectId: row.projectId,
            body: earlierWords(payload),
            ...(owed === undefined ? {} : { owed }),
          } as const
        })

      /** An answer that was kept, told now: it no longer waits. One told already, or gone, is told as nothing. */
      const tell = (attentionId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          let owed: Owed | undefined
          const kept = yield* sql
            .withTransaction(
              Effect.gen(function* () {
                const [row] = yield* sql<{ projectId: ProjectId; taskId: string | null; payload: string; state: string }>`
                SELECT project_id, task_id, payload, state FROM attention_requests WHERE id = ${attentionId} AND kind = 'question'`
                if (row === undefined || row.state !== 'answered') return undefined
                const { waitsForPlace, ...payload } = JSON.parse(row.payload) as QuestionPayload
                if (waitsForPlace === undefined) return undefined
                owed = yield* owes(row.projectId, payload.threadId, attentionId)
                yield* change('attention_requests', attentionId, {
                  payload: JSON.stringify({ ...payload, telling: owed.id } satisfies QuestionPayload),
                })
                return { row, payload }
              }),
            )
            .pipe(Effect.onError(() => Effect.suspend(() => (owed === undefined ? Effect.void : followUps.drop(owed)))))
          if (kept === undefined) return { told: true } as const
          return yield* told(attentionId, kept.payload, kept.row, owed)
        })

      /** The session goes: what it asked waits on the thread, no longer on it, so it is at work until it ends. Nothing where it asked nothing. */
      const release = (sessionId: string) =>
        Effect.suspend(() => {
          const asked = [...waiting].filter(([, waiter]) => waiter.context.sessionId === sessionId)
          if (asked.length === 0) return Effect.void
          return Effect.andThen(
            Effect.forEach(
              asked,
              ([attentionId, waiter]) =>
                Effect.suspend(() => {
                  waiter.released = true
                  waiting.delete(attentionId)
                  return Deferred.interrupt(waiter.deferred)
                }),
              { discard: true },
            ),
            Effect.ignore(
              run(SqlClient.SqlClient.pipe(Effect.flatMap((sql) => sql.withTransaction(releaseSession(sessionId, { questions: false }))))),
            ),
          )
        })

      return Questions.of({
        ask: (askContext, question) =>
          run(ask(askContext, question)).pipe(
            // A question Althar couldn't record is answered as one no one could: the agent carries on.
            Effect.catchCause((cause) => (Cause.hasInterrupts(cause) ? Effect.interrupt : Effect.succeed({ action: 'cancel' } as const))),
          ),
        answer: (input) => run(answer(input)),
        tell: (attentionId) => run(tell(attentionId)).pipe(Effect.orDie),
        release,
      })
    }),
  )
}
