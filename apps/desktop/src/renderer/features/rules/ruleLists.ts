import type { CommandRule, ProjectRulesView, SandboxEdits } from '@althar/contracts'
import { CommandMatch, RuleKind, RulePlace, unreachable } from '@althar/ui/foundations'
import type { AskKind, AskPlace, CommandPlace } from '@althar/ui/screens'

/*
 * A project's rules as lists (ADR-013, ADR-018): each kind of request on the one list of where it sits, Never before
 * Ask me before Go ahead, and the rest on none; commands with a rule of their own; and what the sandbox lets through,
 * kept as the person's edits. Each change here is worked out from the rules it is given, so the page can work it out
 * again from the rules as they are when it is saved.
 */

export const ruleListsText = {
  /** Why a command can't go ahead: a rule that comes first has it. */
  onOtherList: (pattern: string, list: 'ask' | 'never') =>
    `“${pattern}” is already under ${list === 'never' ? 'Never' : 'Ask me'}. Take it out there first.`,
}

/** The kinds of request, in the order the page lists them. */
export const KINDS = [
  RuleKind.DefaultBranch,
  RuleKind.ForcePush,
  RuleKind.ManyBranches,
  RuleKind.DeleteBranch,
  RuleKind.Deploy,
  RuleKind.Outside,
  RuleKind.Speak,
] as const

/**
 * The kinds of what can't be undone, as What still asks lists them, by the rule kinds each stands for (ADR-097).
 * Deleting outside the task is lost work too, but its kind is all writing outside the worktree, which goes ahead: it
 * keeps asking, and isn't made Never with the rest.
 */
export const ASK_RULES: Readonly<Record<AskKind, ReadonlyArray<ProjectRulesView['never'][number]>>> = {
  history: ['default-branch', 'force-push', 'many-branches', 'delete-branch'],
  publish: ['deploy'],
  speak: ['speak'],
}

/** Where a kind of what can't be undone sits: Never once every rule kind of it is never allowed. */
export const askPlaceOf = (rules: ProjectRulesView, kind: AskKind): AskPlace =>
  ASK_RULES[kind].every((each) => rules.never.includes(each)) ? 'never' : 'asks'

/** The rule lists with a kind of what can't be undone moved: to Never, off the others; back, on to what asks. */
export const listsWithAsk = (rules: ProjectRulesView, kind: AskKind, place: AskPlace) => {
  const moved = new Set<string>(ASK_RULES[kind])
  const off = (list: ProjectRulesView['never']) => list.filter((each) => !moved.has(each))
  return place === 'never'
    ? { never: [...off(rules.never), ...ASK_RULES[kind]], alwaysAsk: off(rules.alwaysAsk), alwaysAllow: off(rules.alwaysAllow) }
    : { never: off(rules.never), alwaysAsk: [...off(rules.alwaysAsk), ...ASK_RULES[kind]], alwaysAllow: off(rules.alwaysAllow) }
}

/** Where a kind sits: the first of the lists a request meets that has it, as the runtime reads them. */
export const placeOf = (rules: ProjectRulesView, kind: RuleKind): RulePlace =>
  rules.never.includes(kind)
    ? RulePlace.Never
    : rules.alwaysAsk.includes(kind)
      ? RulePlace.Ask
      : rules.alwaysAllow.includes(kind)
        ? RulePlace.Allow
        : RulePlace.Rest

/** Every kind on the one list of where it sits, with one moved: the three lists, written whole. */
export const listsWith = (rules: ProjectRulesView, moved: RuleKind, to: RulePlace) => {
  const at = (kind: RuleKind) => (kind === moved ? to : placeOf(rules, kind))
  return {
    never: KINDS.filter((kind) => at(kind) === RulePlace.Never),
    alwaysAsk: KINDS.filter((kind) => at(kind) === RulePlace.Ask),
    alwaysAllow: KINDS.filter((kind) => at(kind) === RulePlace.Allow),
  }
}

const decisionOf = (place: CommandPlace): CommandRule['decision'] => {
  switch (place) {
    case RulePlace.Never:
      return 'never'
    case RulePlace.Ask:
      return 'ask'
    case RulePlace.Allow:
      return 'allow'
    default:
      return unreachable(place)
  }
}

export const isExact = (rule: CommandRule) => rule.match === 'exact'

/** A command rule's id on the page: its place, how it matches, and its words. */
export const commandId = (rule: CommandRule) => `${rule.decision}:${rule.match ?? 'prefix'}:${rule.pattern}`

/** A command as a rule keeps it: by how it starts, its words with single spaces; for the whole line, as it is. */
export const patternOf = (typed: string, match: CommandMatch) =>
  match === CommandMatch.Exact ? typed.trim() : typed.trim().replace(/\s+/g, ' ')

/**
 * Adds a command to a list, once, in place of the same words in another; or why it can't be: going ahead never takes
 * the place of what always asks or is never allowed, which come first. Null where it is there already.
 */
export const withCommand = (
  rules: ProjectRulesView,
  place: CommandPlace,
  typed: string,
  match: CommandMatch,
): { readonly commands: ReadonlyArray<CommandRule> } | { readonly problem: string } | null => {
  const exact = match === CommandMatch.Exact
  const pattern = patternOf(typed, match)
  const decision = decisionOf(place)
  const same = rules.commands.filter((rule) => rule.pattern === pattern && isExact(rule) === exact)
  if (same.some((rule) => rule.decision === decision)) return null
  const held = decision === 'allow' ? same.find((rule) => rule.decision !== 'allow') : undefined
  if (held !== undefined && held.decision !== 'allow') return { problem: ruleListsText.onOtherList(pattern, held.decision) }
  return {
    commands: [
      ...rules.commands.filter((rule) => !same.includes(rule)),
      { pattern, decision, ...(exact ? { match: 'exact' as const } : {}) },
    ],
  }
}

/**
 * The commands with one rule's decision changed where it stands, as the person picks it on its row: any other rule of
 * the same words goes, so the words have one rule.
 */
export const withDecision = (rules: ProjectRulesView, id: string, decision: CommandRule['decision']): ReadonlyArray<CommandRule> => {
  const rule = rules.commands.find((each) => commandId(each) === id)
  if (rule === undefined) return rules.commands
  return rules.commands.flatMap((each) =>
    each === rule ? [{ ...each, decision }] : each.pattern === rule.pattern && isExact(each) === isExact(rule) ? [] : [each],
  )
}

/**
 * A sandbox list's edits with one value added or taken out: added, it is no longer taken out; taken out, it is no
 * longer added, and stays out of what Althar works out later.
 */
export const sandboxEdited = (edits: SandboxEdits, value: string, to: 'add' | 'remove'): SandboxEdits =>
  to === 'add'
    ? {
        added: edits.added.includes(value) ? edits.added : [...edits.added, value],
        removed: edits.removed.filter((each) => each !== value),
      }
    : {
        added: edits.added.filter((each) => each !== value),
        removed: edits.removed.includes(value) ? edits.removed : [...edits.removed, value],
      }
