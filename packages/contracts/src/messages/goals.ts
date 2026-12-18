import { Schema } from 'effect'

import { OpenLiterals } from '../versions/open'

export const GOAL_LENGTH = 4_000
export const GOAL_ROUNDS = 12

export const GoalControl = Schema.Union([
  Schema.Struct({ action: Schema.Literal('set'), objective: Schema.String }),
  Schema.Struct({ action: Schema.Literal('edit'), objective: Schema.String }),
  Schema.Struct({ action: Schema.Literal('pause') }),
  Schema.Struct({ action: Schema.Literal('resume') }),
  Schema.Struct({ action: Schema.Literal('clear') }),
])
export type GoalControl = typeof GoalControl.Type
export type GoalCommand = GoalControl | { readonly action: 'show' }

export const ThreadGoal = Schema.Struct({
  revision: Schema.Int,
  objective: Schema.String,
  status: Schema.Literals(['active', 'paused', 'blocked', 'complete', 'limited']),
  rounds: Schema.Int,
  roundLimit: Schema.Int,
  progress: Schema.NullOr(Schema.String),
  detail: Schema.NullOr(Schema.String),
  waiting: Schema.Boolean,
  /**
   * Who set it, as its workspace keeps it: the person, from their own window or a device paired to give their word (one set
   * before the workspace kept who is theirs too), or another connection, a client on the workspace's socket, as a window on another
   * computer, which gives none of their word (foundations, "Goals from a socket"). A workspace of an older release says none,
   * and one a newer workspace says that this client doesn't know is `unknown`: either shows as the goal did before.
   */
  setBy: Schema.optional(OpenLiterals(['person', 'anotherConnection'], 'unknown')),
})
export type ThreadGoal = typeof ThreadGoal.Type
/** Who set a goal, where its workspace says it: the person, or another connection. */
export type GoalSetBy = Exclude<ThreadGoal['setBy'], 'unknown' | undefined>

const commandArgument = (text: string, command: string): string | undefined => {
  const separator = text[command.length]
  if (text.slice(0, command.length).toLowerCase() !== command || (separator !== undefined && separator.trim() !== '')) return undefined
  return text.slice(command.length).trim()
}

/** A command is the entire composer message. A slash inside ordinary text has no special meaning. */
export const goalCommand = (body: string): GoalCommand | undefined => {
  const argument = commandArgument(body.trim(), '/goal')
  if (argument === undefined) return undefined
  switch (argument.toLowerCase()) {
    case '':
      return { action: 'show' }
    case 'pause':
      return { action: 'pause' }
    case 'resume':
      return { action: 'resume' }
    case 'clear':
      return { action: 'clear' }
  }
  const edit = commandArgument(argument, 'edit')
  return edit === undefined || edit === '' ? { action: 'set', objective: argument } : { action: 'edit', objective: edit }
}

/**
 * The same transition is used by the runtime and by the window's optimistic controls. Given who makes it, it says who set
 * the goal after, as its workspace keeps it: whoever sets or changes its objective, and another connection after anything it
 * does to it; the person's own pause or resume leaves it as it was.
 */
export const nextGoal = (current: ThreadGoal | null, command: GoalControl, by?: GoalSetBy): ThreadGoal | null => {
  const next = transition(current, command)
  if (next === null || next === current || by === undefined) return next
  return command.action === 'set' || command.action === 'edit' || by === 'anotherConnection' ? { ...next, setBy: by } : next
}

const transition = (current: ThreadGoal | null, command: GoalControl): ThreadGoal | null => {
  switch (command.action) {
    case 'clear':
      return null
    case 'set':
      return {
        revision: (current?.revision ?? 0) + 1,
        objective: command.objective.trim(),
        status: 'active',
        rounds: 0,
        roundLimit: GOAL_ROUNDS,
        progress: null,
        detail: null,
        waiting: false,
      }
    case 'edit':
      if (current === null || current.objective === command.objective.trim()) return current
      return {
        ...current,
        revision: current.revision + 1,
        objective: command.objective.trim(),
        status: current.status === 'active' ? 'active' : 'paused',
        rounds: 0,
        progress: null,
        detail: null,
        waiting: false,
      }
    case 'pause':
      if (current?.status !== 'active') return current
      return { ...current, revision: current.revision + 1, status: 'paused', detail: null, waiting: false }
    case 'resume':
      if (current === null || current.status === 'active' || current.status === 'complete') return current
      return {
        ...current,
        revision: current.revision + 1,
        status: 'active',
        rounds: current.rounds >= current.roundLimit ? 0 : current.rounds,
        detail: null,
        waiting: false,
      }
  }
}
