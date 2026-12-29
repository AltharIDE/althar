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
import { change, fact, timestamp } from '../../store/records/records'
import { type DecisionSender, decidedFrom } from '../../store/records/envelope'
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
   * Answered, and not yet with the agent that asked or in the queue: the launch that is telling it, as one that ended tells
   * nothing any more. A replay leaves the answer to it (store/threads/threads.ts).
   */
  readonly telling?: string
  /** Withdrawn because the agent took it back or its turn was stopped. */
  readonly withdrawn?: 'turn'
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

/** Keeps which message of the thread's queue tells an answer (`toldAs`), in the transaction that puts it there. */
export const answerQueued = (attentionId: string, inputId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ payload: string }>`SELECT payload FROM attention_requests WHERE id = ${attentionId} AND kind = 'question'`
    if (row === undefined) return
    const { telling: _, ...payload } = JSON.parse(row.payload) as QuestionPayload
    yield* change('attention_requests', attentionId, { payload: JSON.stringify({ ...payload, toldAs: inputId } satisfies QuestionPayload) })
  })

/** Where a store that had messages before keeps that its answers queued before `toldAs` have been given their questions. */
const LINKED = 'questions.queued_answers_linked'

/**
 * Gives each answer an earlier release left in a thread's queue its question (`toldAs`), which that release didn't keep: once
 * for a store, before any session starts; a new one, with no message yet, has none to give and keeps nothing. The command that queued it named the question, and its receipt keeps the digest of
 * what it carried, so each question answered on the thread is tried against that, and only its own matches, whatever words
 * others were answered in, and when.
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
      yield* sql`INSERT INTO settings ${sql.insert({ key: LINKED, value: 'true', updatedAt: yield* timestamp })}`
    }),
  )
}).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not give the answers queued before their questions', cause)))

/**
 * An answer is no longer on its way (`telling`): the agent that asked has it, or its telling ended, whether or not it reached
 * the queue. Whoever tells one ends with this, so an answer that couldn't be queued is the thread's to say again.
 */
export const answerTold = (attentionId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql.withTransaction(
      Effect.gen(function* () {
        const [row] = yield* sql<{ payload: string }>`
          SELECT payload FROM attention_requests WHERE id = ${attentionId} AND payload ->> '$.telling' IS NOT NULL`
        if (row === undefined) return
        const { telling: _, ...payload } = JSON.parse(row.payload) as QuestionPayload
        yield* change('attention_requests', attentionId, { payload: JSON.stringify(payload satisfies QuestionPayload) })
      }),
    )
  }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not keep that an answer was told', cause)))

type Store = SqlClient.SqlClient | Ledger | Commands | SecureRandom.SecureRandom | Instance | Live

export class Questions extends Context.Service<
  Questions,
  {
    /** Asks the person: the adapter's `onQuestion`. */
    ask(context: AskContext, question: Question): Effect.Effect<QuestionAnswer>
    /**
     * The person's answer, field by field; its decision keeps the client it came over (`sender`) and the envelope's device.
     * Not told, as by `tell`, it is the caller's to queue (`Sessions.send`, `answers`), and to end with `answerTold`.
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
          yield* commands.execute({
            envelope: input.envelope,
            projectId: row.projectId,
            result: Schema.Void,
            handle: Effect.gen(function* () {
              const [now] = yield* sql<{ state: string }>`SELECT state FROM attention_requests WHERE id = ${input.attentionId}`
              if (now?.state !== 'open') return yield* new AttentionClosed({ attentionId: input.attentionId })
              const at = yield* timestamp
              const revision = yield* moveAttention(input.attentionId, {
                to: 'answered',
                set: {
                  answeredAt: at,
                  payload: JSON.stringify({
                    ...payload,
                    answers,
                    ...(input.keep === true ? { waitsForPlace: at } : { telling: instance.id }),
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
          yield* live.publish({ _tag: 'AttentionClosed', threadId: payload.threadId, attentionId: input.attentionId, outcome: 'answered' })
          // Kept, the agent waiting on it waits on, until there is a place for it to carry on.
          if (input.keep === true) return { told: true, kept: true } as const
          return yield* told(input.attentionId, { ...payload, answers }, row)
        }).pipe(
          Effect.catchTags({
            SqlError: Effect.die,
            SchemaError: Effect.die,
            CommandIdReused: Effect.die,
            RowNotFound: Effect.die,
            RevisionConflict: Effect.die,
          }),
        )

      /** Tells the agent waiting on an answer, unless its session went meanwhile; then what its thread is told next. */
      const told = (
        attentionId: string,
        payload: QuestionPayload,
        row: { readonly taskId: string | null; readonly projectId: ProjectId },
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
            yield* answerTold(attentionId)
            return { told: true } as const
          }
          return {
            told: false,
            threadId: payload.threadId,
            taskId: row.taskId,
            projectId: row.projectId,
            body: [
              'Earlier in this thread, the agent then on it asked the person a question. The person answered:',
              ...answerWords(payload.fields, answers),
            ].join('\n'),
          } as const
        })

      /** An answer that was kept, told now: it no longer waits. One told already, or gone, is told as nothing. */
      const tell = (attentionId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const kept = yield* sql.withTransaction(
            Effect.gen(function* () {
              const [row] = yield* sql<{ projectId: ProjectId; taskId: string | null; payload: string; state: string }>`
                SELECT project_id, task_id, payload, state FROM attention_requests WHERE id = ${attentionId} AND kind = 'question'`
              if (row === undefined || row.state !== 'answered') return undefined
              const { waitsForPlace, ...payload } = JSON.parse(row.payload) as QuestionPayload
              if (waitsForPlace === undefined) return undefined
              yield* change('attention_requests', attentionId, {
                payload: JSON.stringify({ ...payload, telling: instance.id } satisfies QuestionPayload),
              })
              return { row, payload }
            }),
          )
          if (kept === undefined) return { told: true } as const
          return yield* told(attentionId, kept.payload, kept.row)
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
