import { type ReactNode, useEffect, useRef, useState } from 'react'

import type { CommandRule, ProjectRulesView } from '@althar/contracts'
import { CommandMatch, Icon, type IconName, RulePlace } from '@althar/ui/foundations'
import { Button, Field, Segmented } from '@althar/ui/primitives'

import { withCommand } from '../../../../src/renderer/features/rules/RulesSection'
import c from './composer.module.css'

/*
 * A command with a rule of its own, being added: how it starts (or the whole line), and what happens when an agent runs
 * it, three choices to see side by side. Under them, as it's typed, what the rule will do and how it sits with the rules
 * already there: one it changes, one that wins over it (Never before Ask me before Go ahead), or that it's there already.
 * It adds on Enter; Escape leaves it.
 */

type Decision = CommandRule['decision']

const CHOICES: ReadonlyArray<{ value: Decision; name: string; line: string; icon: IconName }> = [
  { value: 'ask', name: 'Ask me', line: 'Yes or no, each time', icon: 'hand' },
  { value: 'allow', name: 'Go ahead', line: 'It runs without asking', icon: 'check' },
  { value: 'never', name: 'Never', line: 'Refused, every time', icon: 'stop' },
]
const PLACE = { ask: RulePlace.Ask, allow: RulePlace.Allow, never: RulePlace.Never } as const
const RANK: Record<Decision, number> = { never: 3, ask: 2, allow: 1 }
const NAME: Record<Decision, string> = { ask: 'Ask me', allow: 'Go ahead', never: 'Never' }

const code = (words: string) => <code className={c.inline}>{words}</code>

/** What the rule will do, in a line. */
const doing = (decision: Decision, pattern: string, exact: boolean): ReactNode => {
  const what = exact ? <>exactly {code(pattern)}</> : <>{code(pattern)} and anything after it</>
  return decision === 'ask' ? (
    <>Asks you before {what}</>
  ) : decision === 'allow' ? (
    <>Runs {what} without asking</>
  ) : (
    <>Refuses {what}, every time</>
  )
}

/** The strongest of the broader rules there that also catch it. */
const broaderOf = (rules: ReadonlyArray<CommandRule>, pattern: string): CommandRule | undefined =>
  rules
    .filter((rule) => rule.match !== 'exact' && rule.pattern !== pattern && `${pattern} `.startsWith(`${rule.pattern} `))
    .toSorted((a, b) => RANK[b.decision] - RANK[a.decision])[0]

/** How it sits beside the broader rule that also catches it: which wins. */
const besideOf = (strongest: CommandRule | undefined, decision: Decision): ReactNode => {
  if (strongest === undefined) return null
  if (RANK[strongest.decision] > RANK[decision])
    return (
      <span data-tone="warn">
        {code(strongest.pattern)} says {NAME[strongest.decision]}, which wins: this would change nothing
      </span>
    )
  if (RANK[strongest.decision] === RANK[decision])
    return (
      <span data-tone="warn">
        {code(strongest.pattern)} already says {NAME[strongest.decision]}: this would change nothing
      </span>
    )
  return (
    <span>
      Wins over {code(strongest.pattern)}, which says {NAME[strongest.decision]}
    </span>
  )
}

export function CommandComposer({
  rules,
  onAdd,
  onCancel,
}: {
  rules: ProjectRulesView
  onAdd: (commands: ReadonlyArray<CommandRule>, pattern: string) => void
  onCancel: () => void
}) {
  const [typed, setTyped] = useState('')
  const [match, setMatch] = useState<CommandMatch>(CommandMatch.Prefix)
  const [decision, setDecision] = useState<Decision>('ask')
  const field = useRef<HTMLInputElement>(null)
  useEffect(() => field.current?.focus(), [])
  const exact = match === CommandMatch.Exact
  const pattern = exact ? typed.trim() : typed.trim().replace(/\s+/g, ' ')
  const added = pattern === '' ? null : withCommand(rules, PLACE[decision], pattern, match)
  const same = pattern !== '' && added === null
  const problem = added !== null && 'problem' in added ? added.problem : null
  const changes = rules.commands.find(
    (rule) => rule.pattern === pattern && (rule.match === 'exact') === exact && rule.decision !== decision,
  )
  const strongest = pattern === '' ? undefined : broaderOf(rules.commands, pattern)
  // A broader rule that says as much or more already decides it: adding it would change nothing.
  const idle = strongest !== undefined && RANK[strongest.decision] >= RANK[decision]
  const ready = added !== null && !('problem' in added) && !idle
  const add = () => {
    if (!ready || added === null || 'problem' in added) return
    onAdd(added.commands, pattern)
  }
  return (
    <form
      className={c.composer}
      onSubmit={(event) => {
        event.preventDefault()
        add()
      }}
      onKeyDown={(event) => {
        if (event.key === 'Escape') onCancel()
      }}
    >
      <div className={c.panel}>
        <label className={c.line}>
          <span className={c.prompt} aria-hidden="true">
            <Icon name="terminal" size={14} />
          </span>
          <Field
            ref={field}
            value={typed}
            onChange={(event) => setTyped(event.target.value)}
            placeholder="gh pr merge"
            aria-label="The command"
            spellCheck={false}
            autoComplete="off"
            className={c.field}
          />
        </label>
        <div className={c.row}>
          <span className={c.rowName}>Matches</span>
          <Segmented<CommandMatch>
            label="Matches"
            value={match}
            onChange={setMatch}
            options={[
              { value: CommandMatch.Prefix, label: 'How it starts' },
              { value: CommandMatch.Exact, label: 'The whole line' },
            ]}
          />
        </div>
        <div className={c.row}>
          <span className={c.rowName}>When an agent runs it</span>
          <div className={c.choices} role="radiogroup" aria-label="When an agent runs it">
            {CHOICES.map((one) => (
              <button
                key={one.value}
                type="button"
                role="radio"
                aria-checked={decision === one.value}
                className={c.choice}
                data-decision={one.value}
                onClick={() => setDecision(one.value)}
              >
                <span className={c.choiceDisc}>
                  <Icon name={one.icon} size={13} />
                </span>
                <span className={c.choiceName}>{one.name}</span>
                <span className={c.choiceLine}>{one.line}</span>
              </button>
            ))}
          </div>
        </div>
      </div>
      <div className={c.says} aria-live="polite">
        {pattern === '' ? null : problem !== null ? (
          <span data-tone="problem">{problem}</span>
        ) : same ? (
          <span data-tone="warn">
            {code(pattern)} already says {NAME[decision]}
          </span>
        ) : (
          <>
            <span>{doing(decision, pattern, exact)}</span>
            {changes !== undefined && <span>Its rule now says {NAME[changes.decision]}; this changes it</span>}
            {besideOf(strongest, decision)}
          </>
        )}
      </div>
      <div className={c.foot}>
        <Button type="submit" variant="ink" disabled={!ready} kbd="↵">
          Add the command
        </Button>
        <Button type="button" variant="quiet" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </form>
  )
}
