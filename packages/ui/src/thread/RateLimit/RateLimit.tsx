import { useState, type ReactNode } from 'react'

import { LimitAnswer, unreachable } from '../../foundations/vocabulary'
import { Model, type ModelInfo } from '../../primitives/Model/Model'
import { useControlled } from '../../lib/dom/controlled'
import type { RootProps } from '../../lib/dom/props'
import { AskAnswered, AskCard, AskFoot, AskNote } from '../../primitives/Ask/Ask'
import { Button } from '../../primitives/Button/Button'
import { Menu, MenuRadioGroup, MenuRadioItem } from '../../primitives/Menu/Menu'
import { SplitButton } from '../../primitives/SplitButton/SplitButton'
import s from './RateLimit.module.css'

/** A model the paused work could move to. */
export interface RateLimitOption {
  /** Which choice it is, where two share a model, as two accounts of one agent do. The model's id without one. */
  id?: string
  model: ModelInfo
  /** How it is reached, or why it can't take the work: via Codex · work. */
  note: string
  /** Can't take the work now: out of usage itself. */
  busy?: boolean
}

/** Work the limit paused: the lead, a step, a sub-agent. */
export interface PausedWork {
  id: string
  label: string
  model: ModelInfo
}

/** What you told the paused work to do. */
export type RateLimitResult =
  | { kind: LimitAnswer.Moved; model: ModelInfo }
  | { kind: LimitAnswer.Waiting }
  | { kind: LimitAnswer.Again }
  | { kind: LimitAnswer.Skipped }

export interface RateLimitText {
  kicker: string
  /** Whose limit, and until when; null where it didn't say. */
  what: (runtime: string, resets: string | null) => string
  /** What it paused, around the list of paused work. */
  paused: (items: ReactNode) => ReactNode
  /** Between items of that list: before item i of n. */
  separator: (i: number, n: number) => string
  /** Every model it could move to is out too. */
  noneFree: string
  continueWith: string
  choose: string
  /** The menu's heading, for one piece of work paused or several. */
  menu: (several: boolean) => string
  /** Under the menu's heading, where there is something to say: that several move together. */
  note: (several: boolean) => string | undefined
  wait: (resets: string) => string
  again: (runtime: string) => string
  moved: (model: string) => string
  /** Beside what was answered, where there is something to add; none by default. */
  movedNote?: string
  waiting: (resets: string) => string
  waitingNote?: string
  /** On work that waits on its own, kept waiting: opens the card again, to move it on after all. */
  reopen: string
  tryingAgain: (runtime: string) => string
  /** Go on without the step: for a review. */
  skip: string
  skipped: string
  skippedNote?: string
}

export const rateLimitText: RateLimitText = {
  kicker: 'Out of usage',
  what: (runtime, resets) =>
    resets === null ? `${runtime} reached its usage limit.` : `${runtime} reached its usage limit, until ${resets}.`,
  paused: (items) => <>Paused {items}.</>,
  separator: (i, n) => (i === n - 1 ? ' and ' : ', '),
  noneFree: 'No other model is free now.',
  continueWith: 'Continue with',
  choose: 'Choose another model',
  menu: (several) => (several ? 'Move the paused work to' : 'Continue the step with'),
  note: (several) => (several ? 'Moves the lead and every paused step' : undefined),
  wait: (resets) => `Wait until ${resets}`,
  again: (runtime) => `Try ${runtime} again`,
  moved: (model) => `Moved to ${model}`,
  waiting: (resets) => `Waiting until ${resets}`,
  reopen: 'Pick another model',
  tryingAgain: (runtime) => `Trying ${runtime} again`,
  skip: 'Skip the review',
  skipped: 'Skipped the review',
}

export type RateLimitProps = RootProps<
  'div',
  {
    /** Whose limit: the agent, with the account where it has several. */
    runtime: string
    /** When it resets, in words; null where it didn't say. */
    resets: string | null
    /** The step it paused, at the right of the head. */
    step?: string
    options?: readonly RateLimitOption[]
    /** Everything the limit paused, where it is more than the step: the lead, steps, their sub-agents. */
    affects?: readonly PausedWork[]
    /** Move the paused work to a model, by its option's id. Without it there is no model to choose. */
    onSwap?: (id: string) => void
    /** Keep the work's place until the reset. Offered only where the reset is known. */
    onWait?: () => void
    /** Try the same agent again: for one that didn't say when it resets. */
    onAgain?: () => void
    /** Go on without the step: a review, skipped. */
    onSkip?: () => void
    /**
     * The work waits for the reset by itself, as the project said or because
     * nothing else was free: the models are a way on, not an ask, so the card
     * is drawn in ink, not violet.
     */
    held?: boolean
    /** The option the button offers, by id, when the consumer holds it. */
    pick?: string
    /** The option offered first. By default, the first that is not busy. */
    defaultPick?: string
    onPickChange?: (id: string) => void
    /** The answer, when the consumer holds it: null for not yet answered. */
    result?: RateLimitResult | null
    /** Start already answered, when the component holds the answer: from history. */
    defaultResult?: RateLimitResult | null
    text?: Partial<RateLimitText>
  }
>

const idOf = (option: RateLimitOption) => option.id ?? option.model.id

/**
 * An agent's account reached its usage limit, and the project says to ask
 * (ADR-013). The work it paused waits on you, so it is violet like every ask:
 * whose limit and until when, the models free now to move the work to, each
 * with how it is reached, and waiting for the reset; or, where the agent
 * didn't say when that is, trying it again; and, for a review, going on
 * without it. Where the work waits for the reset on its own (`held`), the
 * same choices are a way on, not an ask, and the card is in ink. Once
 * answered it folds to one line; work that waits on its own, kept waiting,
 * can be opened again from there, since it still can be moved on.
 */
export function RateLimit({
  runtime,
  resets,
  step,
  options = [],
  affects = [],
  onSwap,
  onWait,
  onAgain,
  onSkip,
  held = false,
  pick: pickProp,
  defaultPick,
  onPickChange,
  result: resultProp,
  defaultResult = null,
  text,
  className,
  ...rest
}: RateLimitProps) {
  const t = { ...rateLimitText, ...text }
  const free = options.filter((o) => !o.busy)
  const [pick, setPick] = useControlled(pickProp, defaultPick ?? (free[0] === undefined ? '' : idOf(free[0])), onPickChange)
  const [result, setResult] = useControlled<RateLimitResult | null>(resultProp, defaultResult)
  const [answeredHere, setAnsweredHere] = useState(false)
  const give = (r: RateLimitResult) => {
    setAnsweredHere(true)
    setResult(r)
  }
  // One held here that has gone out since gives way to the first that is free; one the consumer holds stays theirs.
  const picked = free.find((o) => idOf(o) === pick) ?? (pickProp === undefined ? free[0] : undefined)
  const several = affects.length > 1

  if (result) {
    const line = { className, focusOnMount: answeredHere }
    switch (result.kind) {
      case LimitAnswer.Moved:
        return (
          <AskAnswered said={t.moved(result.model.short)} {...line}>
            {t.movedNote !== undefined && <AskNote>· {t.movedNote}</AskNote>}
          </AskAnswered>
        )
      case LimitAnswer.Waiting:
        return (
          <AskAnswered
            said={t.waiting(resets ?? '')}
            {...line}
            {...(held
              ? {
                  undo: t.reopen,
                  onUndo: () => {
                    setAnsweredHere(false)
                    setResult(null)
                  },
                }
              : {})}
          >
            {t.waitingNote !== undefined && <AskNote>· {t.waitingNote}</AskNote>}
          </AskAnswered>
        )
      case LimitAnswer.Again:
        return <AskAnswered said={t.tryingAgain(runtime)} {...line} />
      case LimitAnswer.Skipped:
        return (
          <AskAnswered said={t.skipped} {...line}>
            {t.skippedNote !== undefined && <AskNote>· {t.skippedNote}</AskNote>}
          </AskAnswered>
        )
      default:
        return unreachable(result)
    }
  }

  const moving = onSwap && picked
  const waiting = onWait && resets !== null
  return (
    <AskCard icon="clock" kicker={t.kicker} who={step} what={t.what(runtime, resets)} quiet={held} className={className} {...rest}>
      {affects.length > 0 && (
        <p className={s.meta}>
          {t.paused(
            affects.map((a, i) => (
              <span key={a.id}>
                {i > 0 && t.separator(i, affects.length)}
                {a.label} (<Model model={a.model} short />)
              </span>
            )),
          )}
        </p>
      )}
      {onSwap && !picked && <p className={s.meta}>{t.noneFree}</p>}
      {(moving || waiting || onAgain || onSkip) && (
        <AskFoot>
          {moving && (
            <SplitButton
              variant={held ? 'default' : 'signal'}
              onClick={() => {
                onSwap(idOf(picked))
                give({ kind: LimitAnswer.Moved, model: picked.model })
              }}
              moreLabel={t.choose}
              menu={(trigger) => (
                <Menu
                  label={t.menu(several)}
                  align="start"
                  width={320}
                  trigger={trigger}
                  {...(t.note(several) === undefined ? {} : { note: t.note(several) })}
                >
                  <MenuRadioGroup label={t.menu(several)} value={idOf(picked)} onChange={setPick}>
                    {options.map((o) => (
                      <MenuRadioItem key={idOf(o)} value={idOf(o)} disabled={o.busy} description={o.note}>
                        <Model model={o.model} />
                      </MenuRadioItem>
                    ))}
                  </MenuRadioGroup>
                </Menu>
              )}
            >
              {t.continueWith} <Model model={picked.model} short className={s.picked} />
            </SplitButton>
          )}
          {waiting && (
            <Button
              variant={moving || held ? 'default' : 'signal'}
              onClick={() => {
                onWait()
                give({ kind: LimitAnswer.Waiting })
              }}
            >
              {t.wait(resets)}
            </Button>
          )}
          {onAgain && (
            <Button
              variant={moving || waiting || held ? 'default' : 'signal'}
              onClick={() => {
                onAgain()
                give({ kind: LimitAnswer.Again })
              }}
            >
              {t.again(runtime)}
            </Button>
          )}
          {onSkip && (
            <Button
              variant="quiet"
              onClick={() => {
                onSkip()
                give({ kind: LimitAnswer.Skipped })
              }}
            >
              {t.skip}
            </Button>
          )}
        </AskFoot>
      )}
    </AskCard>
  )
}
