import { Schema } from 'effect'

import type { SessionEnd, TurnEnd } from '../../store/records/followUps'
import type { TurnStopper } from '../../store/instance/live'

/* Whose stop an end was, and how it is said. */

/** Whether who stopped it is the person, or a task's stop, not Althar or the agent. */
const theirs = (stopper: string | undefined) => stopper === 'person' || stopper === 'task_stop'

/**
 * Whether an end is a stop of its thread's lead: its session's or its turn's, by the person or a task's stop. An older release's
 * session's end didn't say why.
 */
export const stoppedLead = (event: TurnEnd | SessionEnd) =>
  event._tag === 'SessionEnded'
    ? event.state === 'completed' && (event.reason === undefined || (event.reason === 'stopped' && theirs(event.stoppedBy)))
    : event.state === 'interrupted' && theirs(event.stoppedBy)

/** Why a review stopped, by who stopped its reviewer's turn, as its card and the task's thread say it. */
export const STOPPED_REVIEW: Record<TurnStopper | 'unsaid', { readonly title: string; readonly detail: string }> = {
  person: { title: 'you interrupted it', detail: 'You interrupted it.' },
  task_stop: { title: 'its turn was stopped with stop_task', detail: 'Its turn was stopped with stop_task, by the coordinator or a lead.' },
  stall: {
    title: 'Althar stopped its turn to tell it something',
    detail: 'Althar stopped its turn to tell it something, before it reported.',
  },
  loop: { title: 'it kept repeating a command', detail: 'It kept repeating a command, so Althar stopped its turn.' },
  connection: {
    title: "its agent couldn't reach its service",
    detail: "Althar stopped its turn while its agent couldn't reach its service, before it reported.",
  },
  unsaid: { title: 'its turn was stopped before it reported', detail: 'Its turn was stopped before it reported.' },
}

/** How a session's end says why it ended, where something said: the reason in its fact (`cutShort`). */
export const decodeEnded = Schema.decodeUnknownEffect(Schema.fromJsonString(Schema.Struct({ reason: Schema.optionalKey(Schema.String) })))
