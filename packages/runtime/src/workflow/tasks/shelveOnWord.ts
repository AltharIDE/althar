import type { CommandEnvelope } from '@althar/domain'
import { Effect } from 'effect'

import type { Sessions } from '../../sessions/sessions'
import { shelve, waitingToBeTask } from '../../workspace/tasks/scratch'
import type { Runs } from '../runs/runs'

/** What an aside's lead that waited only to be made a task is told, once it is one. */
const MADE =
  'The person made this a task, which is all you waited for. Carry on with what needed it: your worktree is set up, and you may install, build and run.'

/**
 * Puts a task on Scratch or on the board, on the person's word. An aside whose lead waited only for that carries on by itself
 * (docs/decisions/tasks.md, "Asides"); one that asks them something else still waits for their answer.
 */
export const shelveOnWord = (
  { runs, sessions }: { readonly runs: Runs['Service']; readonly sessions: Sessions['Service'] },
  { taskId, shelf, envelope }: { readonly taskId: string; readonly shelf: 'scratch' | null; readonly envelope: CommandEnvelope },
) =>
  Effect.gen(function* () {
    const waits = shelf === null ? yield* waitingToBeTask(taskId) : undefined
    yield* shelve(taskId, shelf, envelope.actorId)
    if (waits === undefined) return
    // It is a task either way: a lead that can't start leaves its call open, to answer by hand.
    yield* (
      waits.attentionId === null
        ? Effect.asVoid(sessions.send({ envelope, threadId: waits.threadId, body: MADE, quiet: true }))
        : runs.answerStuck({ envelope, attentionId: waits.attentionId, answer: { kind: 'tell', note: MADE, quiet: true } })
    ).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not carry on an aside made a task', cause)))
  })
