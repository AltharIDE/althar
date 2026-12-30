import { isDeepStrictEqual } from 'node:util'

import type { Irreversible } from '@althar/contracts'
import type { PermissionRequest } from '@althar/provider-adapters'

import { mcpActOf } from '../../store/tools/mcpActs'
import { CHANGED_CALL, inputsGiven, inputsPerhaps, namedTwice, readAsSaid } from './changedCalls'
import type { RuleContext } from './ruleContext'
import { commandOf } from './rulePaths'
import { AS_ROOT_REASON, lastingKept } from './rules'

/*
 * What the ask card says of a request that can't be undone (ADR-097): its
 * kind as Rules lists it, the action on its button, what can't be taken back
 * in one line, the words it would post, and where the call goes. Only for
 * what the rules read as that; a request kept for the person for another
 * reason (a command the project asks about, what the rules can't tell) keeps
 * the card it has.
 */

type Rule = NonNullable<ReturnType<typeof lastingKept>>['rule']

/** What a command of each kind is, as its card says it. */
const COMMANDS: Readonly<Record<Rule, (context: RuleContext) => Omit<Irreversible, 'through'>>> = {
  'force-push': () => ({
    kind: 'history',
    verb: 'Force push',
    done: 'Force pushed.',
    stays: 'What was on the remote branch is gone for everyone who shares it.',
  }),
  'default-branch': (context) => ({
    kind: 'history',
    verb: `Push to ${context.defaultBranch}`,
    done: `Pushed to ${context.defaultBranch}.`,
    stays: `It’s in ${context.defaultBranch}’s history at once; only a revert takes it out.`,
  }),
  'many-branches': () => ({
    kind: 'history',
    verb: 'Push them all',
    done: 'Pushed.',
    stays: 'Every branch and tag it names changes on the remote at once.',
  }),
  'delete-branch': () => ({
    kind: 'history',
    verb: 'Delete it',
    done: 'Deleted.',
    stays: 'Commits that are on no other branch go with it.',
  }),
  outside: () => ({
    kind: 'history',
    verb: 'Go ahead',
    done: 'Done.',
    stays: 'It may be the only copy, and it doesn’t go to the Bin.',
  }),
  deploy: () => ({
    kind: 'publish',
    verb: 'Publish',
    done: 'Published.',
    stays: 'It reaches everyone at once, and what went out stays out.',
  }),
  speak: () => ({
    kind: 'speak',
    verb: 'Post it',
    done: 'Posted.',
    stays: 'Everyone watching it is told at once; it can’t be called back.',
  }),
}

/**
 * The card's words for a request the rules read as what can't be undone; undefined for any other. One its agent named in more
 * than one way is that where any of its names is, and says them all, as its card shows no other reason.
 */
export const irreversibleOf = (request: PermissionRequest, context: RuleContext): Irreversible | undefined => {
  for (const one of [request, ...readAsSaid(request)]) {
    const card = cardOf(one, context)
    if (card === undefined) continue
    if (request.changed !== true) return card
    const said = cardGiven(request, one, context) ?? card
    return { ...said, stays: `${namedTwice(request) ?? CHANGED_CALL} ${said.stays}` }
  }
  return undefined
}

/**
 * The card of a changed call read as one of the tools it was said to be. The rules read each tool with every input, but the card
 * shows only what that tool itself was given to act on, or to post, and none of it where it was given more than one, or may have
 * been, by a message that said no tool.
 */
const cardGiven = (request: PermissionRequest, one: PermissionRequest, context: RuleContext): Irreversible | undefined => {
  if (one.mcp === undefined) return undefined
  const cardsOf = (inputs: ReadonlyArray<unknown>) => inputs.map((rawInput) => cardOf({ ...one, rawInput }, context))
  const cards = cardsOf(inputsGiven(request, one.mcp)).filter((card) => card !== undefined)
  const same = [...cards, ...cardsOf(inputsPerhaps(request, one.mcp))].every((card) => isDeepStrictEqual(card, cards[0]))
  return cards.length > 0 && same ? cards[0] : cardOf(one, context, false)
}

/** `given` is whether the input was given to the very tool the request calls, without which the card shows nothing of it. */
const cardOf = (request: PermissionRequest, context: RuleContext, given = true): Irreversible | undefined => {
  const lasting = lastingKept(request, context)
  if (lasting === undefined) return undefined
  if (request.mcp !== undefined) {
    const act = mcpActOf(request.mcp, request.rawInput, given)
    if (act.kind !== undefined && act.stays !== undefined)
      return {
        kind: act.kind,
        verb: act.verb,
        done: `${act.done}.`,
        stays: act.stays,
        ...(act.words === undefined ? {} : { words: act.words }),
        through: { server: act.server, tool: act.tool },
      }
    // Only one its bridge doesn't name is kept for the command it holds, which its card then says.
    if (request.claimed !== true) return undefined
  }
  // As root on a worker: it changes the machine itself.
  if (lasting.reason === AS_ROOT_REASON)
    return {
      kind: 'history',
      verb: 'Run it as root',
      done: 'Ran as root.',
      stays: `It changes ${context.worker ?? 'the worker'} itself, for every task and user on it.`,
      through: { command: commandOf(request) },
    }
  return { ...COMMANDS[lasting.rule](context), through: { command: commandOf(request) } }
}
