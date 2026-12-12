import { type ReactNode, useEffect, useId, useRef, useState } from 'react'

import type { CommandRule, ProjectRulesView } from '@althar/contracts'
import { CommandMatch, Icon, type IconName, RulePlace } from '@althar/ui/foundations'
import { Button, Field, Segmented } from '@althar/ui/primitives'
import type { CommandPlace } from '@althar/ui/screens'

import s from './CommandComposer.module.css'
import { isExact, patternOf, withCommand } from './ruleLists'

/*
 * A command with a rule of its own, being added: how it starts (or the whole line), and what happens when an agent
 * runs it, three choices to see side by side. Under them, as it's typed, what the rule will do and how it sits with the
 * rules already there: one it changes, one that wins over it (Never before Ask me before Go ahead), or that it's there
 * already. A rule that would change nothing can't be added. It adds on Enter; Escape leaves it.
 */

type Decision = CommandRule['decision']

/** What the person adds: the words as typed, how they match, and where the rule puts them. */
export interface CommandAdded {
  readonly place: CommandPlace
  readonly typed: string
  readonly match: CommandMatch
}

export const commandComposerText = {
  field: 'The command',
  placeholder: 'gh pr merge',
  matches: 'Matches',
  prefix: 'How it starts',
  exact: 'The whole line',
  runs: 'When an agent runs it',
  add: 'Add the command',
  cancel: 'Cancel',
  name: { ask: 'Ask me', allow: 'Go ahead', never: 'Never' } satisfies Record<Decision, string>,
  line: { ask: 'Yes or no, each time', allow: 'It runs without asking', never: 'Refused, every time' } satisfies Record<Decision, string>,
}

const t = commandComposerText

const CHOICES: ReadonlyArray<{ readonly value: Decision; readonly icon: IconName }> = [
  { value: 'ask', icon: 'hand' },
  { value: 'allow', icon: 'check' },
  { value: 'never', icon: 'stop' },
]
const PLACE = { ask: RulePlace.Ask, allow: RulePlace.Allow, never: RulePlace.Never } as const
/** Which wins where two rules catch a command: Never, then Ask me, then Go ahead. */
const RANK: Record<Decision, number> = { never: 3, ask: 2, allow: 1 }

const code = (words: string) => <code className={s.inline}>{words}</code>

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

/** A line of several commands, joined or piped, or one run inside another: a rule by how a command starts reads each alone. */
const joined = (pattern: string): boolean => /&&|\|\||[;|&\n`]|\$\(/.test(pattern)

/** The strongest of the broader rules there that also catch it. */
const broaderOf = (rules: ReadonlyArray<CommandRule>, pattern: string): CommandRule | undefined =>
  rules
    .filter((rule) => !isExact(rule) && rule.pattern !== pattern && `${pattern} `.startsWith(`${rule.pattern} `))
    .toSorted((a, b) => RANK[b.decision] - RANK[a.decision])[0]

/** How it sits beside the broader rule that also catches it: which wins. */
const besideOf = (strongest: CommandRule | undefined, decision: Decision): ReactNode => {
  if (strongest === undefined) return null
  if (RANK[strongest.decision] > RANK[decision])
    return (
      <span data-tone="warn">
        {code(strongest.pattern)} says {t.name[strongest.decision]}, which wins: this would change nothing
      </span>
    )
  if (RANK[strongest.decision] === RANK[decision])
    return (
      <span data-tone="warn">
        {code(strongest.pattern)} already says {t.name[strongest.decision]}: this would change nothing
      </span>
    )
  return (
    <span>
      Wins over {code(strongest.pattern)}, which says {t.name[strongest.decision]}
    </span>
  )
}

/** The three outcomes, side by side, as radios: one tab stop, arrows move and choose. */
function Outcomes({ value, onChange }: { value: Decision; onChange: (value: Decision) => void }) {
  const name = useId()
  return (
    <div className={s.choices} role="radiogroup" aria-label={t.runs}>
      {CHOICES.map((one) => (
        <label key={one.value} className={s.choice} data-decision={one.value} data-checked={value === one.value || undefined}>
          <input
            type="radio"
            name={name}
            value={one.value}
            checked={value === one.value}
            onChange={() => onChange(one.value)}
            className={s.radio}
          />
          <span className={s.choiceDisc} aria-hidden="true">
            <Icon name={one.icon} size={13} />
          </span>
          <span className={s.choiceName}>{t.name[one.value]}</span>
          <span className={s.choiceLine}>{t.line[one.value]}</span>
        </label>
      ))}
    </div>
  )
}

export function CommandComposer({
  rules,
  onAdd,
  onCancel,
}: {
  rules: ProjectRulesView
  onAdd: (added: CommandAdded) => void
  onCancel: () => void
}) {
  const [typed, setTyped] = useState('')
  const [match, setMatch] = useState<CommandMatch>(CommandMatch.Prefix)
  const [decision, setDecision] = useState<Decision>('ask')
  const field = useRef<HTMLInputElement>(null)
  useEffect(() => field.current?.focus(), [])
  // Escape leaves it, from wherever in it the focus is.
  useEffect(() => {
    const leave = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return
      event.preventDefault()
      onCancel()
    }
    window.addEventListener('keydown', leave)
    return () => window.removeEventListener('keydown', leave)
  }, [onCancel])
  const exact = match === CommandMatch.Exact
  const pattern = patternOf(typed, match)
  const added = pattern === '' ? null : withCommand(rules, PLACE[decision], pattern, match)
  const same = pattern !== '' && added === null
  const problem = added !== null && 'problem' in added ? added.problem : null
  const changes = rules.commands.find((rule) => rule.pattern === pattern && isExact(rule) === exact && rule.decision !== decision)
  // A broader rule beside it, said as a hint and never a refusal: the runtime reads a rule by how a command starts one
  // command of a line at a time, so where the line joins several, the broader rule decides only its first and says nothing.
  const strongest = pattern === '' || joined(pattern) ? undefined : broaderOf(rules.commands, pattern)
  const ready = added !== null && problem === null
  return (
    <form
      className={s.composer}
      aria-label={t.add}
      onSubmit={(event) => {
        event.preventDefault()
        if (ready) onAdd({ place: PLACE[decision], typed, match })
      }}
    >
      <div className={s.panel}>
        <div className={s.line}>
          <span className={s.prompt} aria-hidden="true">
            <Icon name="terminal" size={14} />
          </span>
          <Field
            ref={field}
            value={typed}
            onChange={(event) => setTyped(event.target.value)}
            placeholder={t.placeholder}
            aria-label={t.field}
            invalid={problem !== null}
            spellCheck={false}
            autoComplete="off"
            className={s.field}
          />
        </div>
        <div className={s.row}>
          <span className={s.rowName}>{t.matches}</span>
          <Segmented<CommandMatch>
            label={t.matches}
            value={match}
            onChange={setMatch}
            options={[
              { value: CommandMatch.Prefix, label: t.prefix },
              { value: CommandMatch.Exact, label: t.exact },
            ]}
          />
        </div>
        <div className={s.row}>
          <span className={s.rowName}>{t.runs}</span>
          <Outcomes value={decision} onChange={setDecision} />
        </div>
      </div>
      <div className={s.says} aria-live="polite">
        {pattern === '' ? null : problem !== null ? (
          <span data-tone="problem" role="alert">
            {problem}
          </span>
        ) : same ? (
          <span data-tone="warn">
            {code(pattern)} already says {t.name[decision]}
          </span>
        ) : (
          <>
            <span>{doing(decision, pattern, exact)}</span>
            {changes !== undefined && <span>Its rule now says {t.name[changes.decision]}; this changes it</span>}
            {besideOf(strongest, decision)}
          </>
        )}
      </div>
      <div className={s.foot}>
        <Button type="submit" variant="ink" disabled={!ready} kbd="↵">
          {t.add}
        </Button>
        <Button type="button" variant="quiet" onClick={onCancel}>
          {t.cancel}
        </Button>
      </div>
    </form>
  )
}
