import { type Words, words } from '@althar/words'

import { useControlled } from '../../lib/dom/controlled'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import type { HeadingLevel } from '../../primitives/Heading/Heading'
import { Popover } from '../../primitives/Popover/Popover'
import { STEPS } from '../LoadMeter/load'
import { Gauge } from '../LoadMeter/LoadMeter'
import meter from '../LoadMeter/LoadMeter.module.css'
import { firstRunning, type PlanAgent, SAY_UNDER, stepsUsed } from './plan'
import s from './PlanGauge.module.css'
import { levelOf, PlanPeek, planPeekText, type PlanPeekText } from './PlanPeek'

/*
 * How much of the plans is left, in the window's bar, after CPU and memory
 * and in their exact manner: five steps, lit as the agent with least room
 * uses its tightest window, in full ink once under a tenth is left. A click,
 * or the consumer's shortcut, opens the peek (`PlanPeek`).
 */

export type PlanGaugeText = Omit<PlanPeekText, 'level'> &
  Omit<Words['kit']['chrome']['planGauge'], 'level'> & {
    level: PlanPeekText['level']
    /** The gauge's name with no figure: the heading, then how the plans stand. */
    unmetered: Words['kit']['chrome']['planGauge']['level']
  }

export const planGaugeText: PlanGaugeText = {
  ...planPeekText,
  short: words.kit.chrome.planGauge.short,
  label: words.kit.chrome.planGauge.label,
  unmetered: words.kit.chrome.planGauge.level,
}

export type PlanGaugeProps = RootProps<
  'span',
  {
    /** Least room first; the first that can run is the figure that counts. */
    agents: readonly PlanAgent[]
    headingLevel?: HeadingLevel
    open?: boolean
    defaultOpen?: boolean
    onOpenChange?: (open: boolean) => void
    /** Whether its peek shows the agents nothing reads the usage of (`PlanPeek`). */
    showUnmetered?: boolean
    onShowUnmeteredChange?: (show: boolean) => void
    /** Puts right a sign-in: the one that stops an agent, by its id, or one account's, by the agent's and the account's (`PlanPeek`). */
    onSignIn?: (agentId: string, accountId?: string) => void
    text?: Partial<PlanGaugeText>
  }
>

export function PlanGauge({
  agents,
  headingLevel,
  open,
  defaultOpen,
  onOpenChange,
  showUnmetered,
  onShowUnmeteredChange,
  onSignIn,
  text,
  className,
  ...rest
}: PlanGaugeProps) {
  const t = { ...planGaugeText, ...text }
  const [shown, setShown] = useControlled(open, defaultOpen ?? false, onOpenChange)
  // Kept here, as the peek goes with the popover.
  const [all, setAll] = useControlled(showUnmetered, false, onShowUnmeteredChange)
  const first = firstRunning(agents)
  const left = first?.left ?? 100
  const low = first !== undefined && left <= SAY_UNDER
  return (
    <span className={cx(s.plan, className)} {...rest}>
      <Popover
        label={t.heading}
        placement="below"
        align="end"
        width={300}
        padded={false}
        initialFocus="panel"
        open={shown}
        onOpenChange={setShown}
        trigger={
          <button
            type="button"
            className={meter.button}
            aria-label={first === undefined ? t.unmetered(t.heading, levelOf(agents, t)) : t.label(first.name, first.left, first.until)}
          >
            <Gauge name={t.short} lit={stepsUsed(left, STEPS)} ours={0} full={low} />
          </button>
        }
      >
        <PlanPeek
          agents={agents}
          headingLevel={headingLevel}
          text={t}
          showUnmetered={all}
          onShowUnmeteredChange={setAll}
          {...(onSignIn === undefined ? {} : { onSignIn })}
        />
      </Popover>
    </span>
  )
}
