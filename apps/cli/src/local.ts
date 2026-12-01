import { randomUUID } from 'node:crypto'
import { MessageChannel } from 'node:worker_threads'

import { Api, ApiError, clientProtocol, emitterPort, isKnownEvent } from '@althar/contracts'
import { type Host, type HostOptions, startHost } from '@althar/runtime/host'
import { Cause, Effect, Exit, Layer, Queue, Stream } from 'effect'
import { RpcClient } from 'effect/rpc'

import type { AttachedApi } from './attachment'
import { type Action, HELP, parseLine } from './input'
import type { Options } from './options'
import { printer } from './printer'

/*
 * The command line's own task, on a runtime this process starts: a client of
 * the API like the window, over a port, with the person's word, since it is
 * the person at this terminal who started it. It opens the folder as a
 * project, starts the task and its agent, says what happens on the thread,
 * and turns each line typed into a call.
 */

const newCommand = () => `cmd_${randomUUID().replaceAll('-', '')}`

/** What went wrong, in a line: the API's reason and its words, or a runtime error by its tag and what it carries. */
export const messageOf = (cause: Cause.Cause<unknown>) => {
  const error = Cause.squash(cause)
  if (error instanceof ApiError) return `${error.reason}: ${error.message}`
  if (typeof error === 'string') return error
  if (typeof error === 'object' && error !== null && '_tag' in error) {
    const { _tag, ...fields } = error as unknown as Record<string, unknown>
    return `${String(_tag)} ${JSON.stringify(fields)}`
  }
  return String(error)
}

/** The runtime started for this process, and the API served to it over a port, as a window has it. */
export const startLocal = (options: HostOptions) =>
  Effect.gen(function* () {
    const host = yield* startHost(options)
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() =>
      Effect.sync(() => {
        channel.port1.close()
        channel.port2.close()
      }),
    )
    yield* Effect.forkScoped(
      host.serve(
        emitterPort(channel.port1, (data) => data),
        'window',
      ),
    )
    const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
    const api: AttachedApi = yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
    return { host, api }
  })

export interface LocalIO {
  /** Each line typed; `/quit` once the terminal closes. */
  readonly lines: Queue.Dequeue<string>
  readonly write: (text: string) => void
}

/**
 * Opens the folder as a project, starts the task and its agent, and talks to
 * it until the person quits. `signedIn` checks an agent's own sign-in before
 * the task is handed to it.
 */
export const localSession = (
  { host, api }: { readonly host: Host; readonly api: AttachedApi },
  options: Pick<Options, 'folder' | 'task' | 'agent' | 'model'>,
  io: LocalIO,
  signedIn: (agentId: string) => Effect.Effect<void, string>,
) =>
  Effect.gen(function* () {
    const { write } = io
    const project = yield* api.OpenProject({ commandId: newCommand(), grant: yield* host.allowFolder(options.folder) })
    write(`Project ${project.name}, ${project.repository}\n`)
    const task = yield* api.CreateTask({ commandId: newCommand(), projectId: project.id, title: options.task })
    const threadId = task.threadId
    const first = yield* api.GetThread({ threadId, limit: 100 })
    write(`Task "${options.task}" in ${first.task.worktree}, on ${first.task.branch}\n`)

    const out = printer(threadId)
    write(out.read(first))
    const sessionId = yield* api.StartSession({
      commandId: newCommand(),
      threadId,
      agentId: options.agent,
      ...(options.model === undefined ? {} : { model: options.model }),
    })
    write(out.started(sessionId, options.agent, options.model))
    // Watched from where the thread was read, so the printer misses nothing: each change since is heard, and a message that
    // streams comes whole the first time this watch hears it. Each change to the thread is read again, as many as come
    // while one is read taken as one.
    const changed = yield* Queue.sliding<void>(1)
    const failed = (error: unknown) => Effect.sync(() => write(`! ${messageOf(Cause.fail(error))}\n`))
    yield* Effect.forkScoped(
      api.Watch({ since: first.cursor, deltas: true }).pipe(
        Stream.filter(isKnownEvent),
        Stream.runForEach((event) =>
          Effect.sync(() => {
            if (event._tag === 'Changed' && event.threadId === threadId) Queue.offerUnsafe(changed, undefined)
            else write(out.heard(event))
          }),
        ),
        Effect.catch(failed),
      ),
    )
    yield* Effect.forkScoped(
      Effect.forever(
        Effect.andThen(
          Queue.take(changed),
          api.GetThread({ threadId, limit: 100 }).pipe(
            Effect.flatMap((thread) => Effect.sync(() => write(out.read(thread)))),
            Effect.catch(failed),
          ),
        ),
      ),
    )
    write(`${HELP}\n`)

    const send = (body: string, disposition: 'after_current' | 'interrupt_and_continue') =>
      api.Send({ commandId: newCommand(), threadId, body, disposition })

    /** Stops the turn running, as the printer is told first, so the turn's end says it was stopped; not, where the ask failed. */
    const stopping = <A, E>(stop: Effect.Effect<A, E>) =>
      Effect.andThen(
        Effect.sync(() => out.stopping(true)),
        Effect.tapError(stop, () => Effect.sync(() => out.stopping(false))),
      )

    /** A message sent with no agent running waits in the queue; say so, rather than leave it silent. */
    const idleWarning = Effect.flatMap(api.GetThread({ threadId, limit: 1 }), (thread) =>
      Effect.sync(() => {
        if (thread.session?.held !== true) write('No agent is running; your message waits for one. Start one with /agent <id>.\n')
      }),
    )

    const handle = (action: Action): Effect.Effect<'quit' | undefined, unknown> => {
      switch (action._tag) {
        case 'Say':
          return Effect.as(Effect.andThen(send(action.text, 'after_current'), idleWarning), undefined)
        case 'Interrupt':
          return Effect.as(Effect.andThen(stopping(send(action.text, 'interrupt_and_continue')), idleWarning), undefined)
        case 'Model':
          return Effect.as(api.SetModel({ commandId: newCommand(), threadId, model: action.model }), undefined)
        case 'Agent':
          return Effect.gen(function* () {
            yield* signedIn(action.agent)
            yield* api.SwitchAgent({
              commandId: newCommand(),
              threadId,
              agentId: action.agent,
              ...(action.model === undefined ? {} : { model: action.model }),
            })
            return undefined
          })
        case 'Answer': {
          const attentionId = out.waiting
          if (attentionId === undefined)
            return Effect.as(
              Effect.sync(() => write('No question is waiting.\n')),
              undefined,
            )
          return Effect.gen(function* () {
            yield* api.Answer({
              commandId: newCommand(),
              attentionId,
              decision: action.decision,
              ...(action.reason === undefined ? {} : { reason: action.reason }),
            })
            write(out.answered(attentionId, action.decision))
            return undefined
          })
        }
        case 'Stop':
          return Effect.as(stopping(api.StopSession({ commandId: newCommand(), threadId })), undefined)
        case 'Quit':
          return Effect.succeed('quit')
        case 'Help':
          return Effect.as(
            Effect.sync(() => write(`${HELP}\n`)),
            undefined,
          )
        case 'Unknown':
          return Effect.as(
            Effect.sync(() => write(`${action.message}\n`)),
            undefined,
          )
        case 'Nothing':
          return Effect.succeed(undefined)
      }
    }

    for (;;) {
      const outcome = yield* Effect.exit(handle(parseLine(yield* Queue.take(io.lines))))
      if (Exit.isFailure(outcome)) write(`! ${messageOf(outcome.cause)}\n`)
      else if (outcome.value === 'quit') return
    }
  })
