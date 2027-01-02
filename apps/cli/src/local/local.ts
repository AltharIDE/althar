import { randomUUID } from 'node:crypto'
import { MessageChannel } from 'node:worker_threads'

import { Api, ApiError, clientProtocol, emitterPort, errorWords, goalCommand } from '@althar/contracts'
import { type Host, type HostOptions, startHost } from '@althar/runtime/host'
import { Cause, Deferred, Duration, Effect, Exit, Layer, Queue } from 'effect'
import { RpcClient } from 'effect/rpc'

import type { AttachedApi } from '../attachment/attachment'
import { inOrder, watching } from './following'
import { type Action, HELP, parseLine } from '../terminal/input'
import type { Options } from './options'
import { printer } from '../terminal/printer'

/*
 * The command line's own task, on a runtime this process starts: a client of
 * the API like the window, over a port, with the person's word, since it is
 * the person at this terminal who started it. It opens the folder as a
 * project, starts the task and its agent, says what happens on the thread,
 * and turns each line typed into a call.
 */

const newCommand = () => `cmd_${randomUUID().replaceAll('-', '')}`

/**
 * What went wrong, in a line: the API's reason and the words for it, said from its code where this release knows it
 * (`errorWords`), or a runtime error by its tag and what it carries.
 */
export const messageOf = (cause: Cause.Cause<unknown>) => {
  const error = Cause.squash(cause)
  if (error instanceof ApiError) return `${error.reason}: ${errorWords(error)}`
  if (typeof error === 'string') return error
  if (typeof error === 'object' && error !== null && '_tag' in error) {
    const { _tag, ...fields } = error as unknown as Record<string, unknown>
    return `${String(_tag)} ${JSON.stringify(fields)}`
  }
  return String(error)
}

/**
 * Why the command line's own task stopped, in a line. Where Althar already has the profile open, its store is held,
 * so it says how to join its work over the socket instead (`inspect`, `attach`), or to use a profile of its own.
 */
export const startFailure = (cause: Cause.Cause<unknown>, profile: string) => {
  const error = Cause.squash(cause)
  return typeof error === 'object' && error !== null && '_tag' in error && error._tag === 'DatabaseInUse'
    ? `Althar is open on this profile. Join its work instead: althar inspect --profile "${profile}" lists its projects, and althar attach --profile "${profile}" joins one. Or use another --profile for a session of its own.`
    : messageOf(cause)
}

/** The runtime started for this process, and the API served to it over a port, as a window has it, saying it is the command line. */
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
        'command_line',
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
 * the task is handed to it. Ended, by /quit, the terminal closing or Ctrl-C,
 * it writes what it was told first.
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
    // Said with the model the session is on, as the thread reads now; the one asked for where it doesn't say one yet.
    const on = (yield* api.GetThread({ threadId, limit: 0 })).session
    write(out.started(sessionId, options.agent, (on?.id === sessionId ? on.model : null) ?? options.model))
    // What the watch hears and the thread read again after each change, in the order they came. Watched from where the
    // thread was read, so the printer misses nothing: each change since is heard, and a message that streams comes whole
    // the first time a watch hears it.
    const tell = yield* inOrder(out, api.GetThread({ threadId, limit: 100 }), write, messageOf)
    // A thread read from its latest says where each log stood; where one doesn't, from where each stands now.
    const from = first.positions ?? (yield* api.GetConnectionInfo({})).positions
    // Where the workspace refuses them all, each log's place is read afresh, as where each stands now: asked only then.
    const afresh = Effect.suspend(() => Effect.map(api.GetConnectionInfo({}), (info) => info.positions))
    yield* Effect.forkScoped(watching((positions) => api.WatchFrom({ positions, deltas: true }), from, afresh, threadId, tell, messageOf))
    // As the session ends, however it ends, what was said before is written first, as lines piped in end with the last one's
    // answer, and a turn's end that waits is said as the thread tells it then.
    yield* Effect.addFinalizer(() =>
      Effect.gen(function* () {
        const done = yield* Deferred.make<void>()
        tell({ _tag: 'Settled', done })
        yield* Effect.ignore(Effect.timeout(Deferred.await(done), Duration.seconds(5)))
      }),
    )
    // The CLI's own lines from here on take their place after what was heard before them, on a line of their own.
    const say = (text: string) => tell({ _tag: 'Said', text })
    say(HELP)

    const send = (body: string, disposition: 'after_current' | 'interrupt_and_continue') =>
      api.Send({ commandId: newCommand(), threadId, body, disposition })

    /** Stops the turn running, as the printer is told first, so the turn's end says it ended; not, where the ask failed. */
    const stopping = <A, E>(stop: Effect.Effect<A, E>) =>
      Effect.andThen(
        Effect.sync(() => out.stopping(true)),
        Effect.tapError(stop, () => Effect.sync(() => out.stopping(false))),
      )

    /**
     * The person's answer to the permission waiting, said at once, before anything it brings, and as the printer is told, so
     * its read doesn't say the permission was withdrawn; taken back, with a line, where it didn't go through.
     */
    const answering = <A, E>(attentionId: string, decision: 'allow' | 'reject', answer: Effect.Effect<A, E>) =>
      Effect.andThen(
        Effect.sync(() => {
          out.answering(attentionId, true, decision)
          tell({ _tag: 'Answered', decision })
        }),
        answer.pipe(
          Effect.onError(() => Effect.sync(() => out.answering(attentionId, false))),
          Effect.catch((error) => Effect.sync(() => say(`! The answer didn’t go through: ${messageOf(Cause.fail(error))}`))),
        ),
      )

    /** A message sent with no agent running waits in the queue; say so, rather than leave it silent. */
    const idleWarning = Effect.flatMap(api.GetThread({ threadId, limit: 1 }), (thread) =>
      Effect.sync(() => {
        if (thread.session?.held !== true) say('No agent is running; your message waits for one. Start one with /agent <id>.')
      }),
    )

    const handle = (action: Action): Effect.Effect<'quit' | undefined, unknown> => {
      switch (action._tag) {
        case 'Say':
          return Effect.as(Effect.andThen(send(action.text, 'after_current'), idleWarning), undefined)
        case 'Interrupt':
          // `/goal …` sets the thread's goal, as the window's composer does with it: nothing is sent, and no turn stopped.
          return goalCommand(action.text) === undefined
            ? Effect.as(Effect.andThen(stopping(send(action.text, 'interrupt_and_continue')), idleWarning), undefined)
            : Effect.as(send(action.text, 'interrupt_and_continue'), undefined)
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
              Effect.sync(() => say('No permission is waiting.')),
              undefined,
            )
          return Effect.as(
            answering(
              attentionId,
              action.decision,
              api.Answer({
                commandId: newCommand(),
                attentionId,
                decision: action.decision,
                ...(action.reason === undefined ? {} : { reason: action.reason }),
              }),
            ),
            undefined,
          )
        }
        case 'Stop':
          return Effect.as(stopping(api.StopSession({ commandId: newCommand(), threadId })), undefined)
        case 'Quit':
          return Effect.succeed('quit')
        case 'Help':
          return Effect.as(
            Effect.sync(() => say(HELP)),
            undefined,
          )
        case 'Unknown':
          return Effect.as(
            Effect.sync(() => say(action.message)),
            undefined,
          )
        case 'Nothing':
          return Effect.succeed(undefined)
      }
    }

    for (;;) {
      const outcome = yield* Effect.exit(handle(parseLine(yield* Queue.take(io.lines))))
      if (Exit.isFailure(outcome)) say(`! ${messageOf(outcome.cause)}`)
      else if (outcome.value === 'quit') return
    }
  }).pipe(Effect.scoped)
