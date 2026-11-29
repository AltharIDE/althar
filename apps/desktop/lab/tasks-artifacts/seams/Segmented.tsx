// The kit's own Radix: the app itself doesn't depend on it.
import { RadioGroup } from '../../../../../packages/ui/node_modules/radix-ui'
import { type ReactElement, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'

import { Icon } from '../../../../../packages/ui/src/foundations/Icon/Icon'
import type { IconName } from '../../../../../packages/ui/src/foundations/Icon/icons'
import { cx } from '../../../../../packages/ui/src/lib/cx'
import { useControlName } from '../../../../../packages/ui/src/primitives/FormRow/FormRow'
import { Tooltip } from '../../../../../packages/ui/src/primitives/HoverCard/HoverCard'
import { Kbd } from '../../../../../packages/ui/src/primitives/Kbd/Kbd'
import { VisuallyHidden } from '../../../../../packages/ui/src/primitives/VisuallyHidden/VisuallyHidden'
import s from '../../../../../packages/ui/src/primitives/Segmented/Segmented.module.css'

import d from './dot.module.css'

export interface SegmentedOption<V extends string> {
  value: V
  label: string
  /** Drawn in place of the label, which stays its name to assistive technology; give it a tooltip saying the same. */
  icon?: IconName
  disabled?: boolean
  /** Its shortcut, shown after the label; the consumer binds it. */
  kbd?: string
  /** A tooltip: more of the option's name, and a shortcut it doesn't show. */
  tooltip?: { label: string; kbd?: string }
  /** A dot after the label: something new there, or something there waits on you (violet). */
  dot?: 'new' | 'yours'
  /** What the dot means, for assistive technology. */
  dotLabel?: string
}

export interface SegmentedProps<V extends string> {
  /** What is being chosen. Leave it out inside a FormRow, which names it. */
  label?: string
  options: readonly SegmentedOption<V>[]
  /** The one on; null for none yet, where something else has the place the choice is about. */
  value: V | null
  onChange: (value: V) => void
  id?: string
  className?: string
}

/**
 * The lab's copy of the kit's Segmented, its dots morphing: one that comes
 * grows in as its room opens beside the label; one that goes shrinks and
 * fades as its room closes, in time with the selection's slide, rather than
 * blinking out. A dot that changes kind changes colour in place.
 *
 * A few choices side by side, one of them on. A radio group, from Radix: one
 * stop in the tab order, arrows move and choose, Home and End go to either
 * end, disabled choices are passed over.
 */
export function Segmented<V extends string>({ label, options, value, onChange, id, className }: SegmentedProps<V>) {
  const name = useControlName(label)
  const key = `${label ?? ''}|${options.map((o) => o.value).join(',')}`
  const { ref, spot, sliding, chose, landed } = useIndicator(value, key)
  const was = lastOf(key).dots
  return (
    <RadioGroup.Root
      ref={ref}
      id={id}
      {...name}
      value={value ?? ''}
      onValueChange={(v: string) => {
        const picked = options.find((o) => o.value === v)
        if (picked) {
          chose()
          onChange(picked.value)
        }
      }}
      orientation="horizontal"
      loop
      className={cx(s.group, sliding && s.sliding, className)}
    >
      {spot && (
        <span
          className={s.indicator}
          aria-hidden="true"
          onTransitionEnd={landed}
          style={{ width: spot.width, transform: `translateX(${spot.left}px)` }}
        />
      )}
      {options.map((o) => (
        <Tip key={o.value} tip={o.tooltip}>
          <RadioGroup.Item value={o.value} disabled={o.disabled} className={cx(s.option, o.icon !== undefined && s.iconOption)}>
            {o.icon === undefined ? (
              o.label
            ) : (
              <>
                <Icon name={o.icon} size={14} />
                <VisuallyHidden>{o.label}</VisuallyHidden>
              </>
            )}
            <Dot kind={o.dot} was={was.get(o.value)} onShown={(kind) => was.set(o.value, kind)} />
            {o.dotLabel && <VisuallyHidden>, {o.dotLabel}</VisuallyHidden>}
            {o.kbd && <Kbd className={s.kbd}>{o.kbd}</Kbd>}
          </RadioGroup.Item>
        </Tip>
      ))}
    </RadioGroup.Root>
  )
}

/**
 * What each switch last showed, by its name and its options: the chosen one's
 * place and each option's dot. The project's header is drawn again in another
 * place when Artifacts opens (ArtifactsView), so its switch is a new one
 * there; it carries on from what the last one showed: the selection slides on
 * from where it was, a dot that went morphs away, one that stays stays still.
 * Built, the header would stay where it is instead.
 */
interface Shown {
  spot: Spot | null
  readonly dots: Map<string, SegmentedOption<string>['dot']>
}
const LAST = new Map<string, Shown>()
const lastOf = (key: string): Shown => {
  const found = LAST.get(key)
  if (found !== undefined) return found
  const made: Shown = { spot: null, dots: new Map() }
  LAST.set(key, made)
  return made
}

type Spot = { left: number; width: number }

const still = () => window.matchMedia?.('(prefers-reduced-motion: reduce)').matches === true

/** After the frame now being drawn has been painted. */
const afterPaint = (then: () => void) => {
  let second = 0
  const first = requestAnimationFrame(() => (second = requestAnimationFrame(then)))
  return () => (cancelAnimationFrame(first), cancelAnimationFrame(second))
}

/**
 * Where the chosen option is, for the one element that sits behind the
 * options. It slides only when the person chose (Radix calls onValueChange for
 * that alone) and motion is welcome, or where it carries on from the switch
 * last drawn in its place; a first render, a value that arrives, and a resize
 * simply place it.
 */
function useIndicator(value: string | null, key: string) {
  const ref = useRef<HTMLDivElement>(null)
  const chosen = useRef(false)
  const shown = lastOf(key)
  const [from] = useState(shown.spot)
  const [spot, setSpot] = useState<Spot | null>(from)
  const [sliding, setSliding] = useState(false)
  // Carrying on from the last switch: its spot painted first, then the slide to this one's.
  const [carrying, setCarrying] = useState(from !== null && !still())

  const where = useCallback((): Spot | null => {
    const on = ref.current?.querySelector<HTMLElement>('[role="radio"][aria-checked="true"]')
    return on ? { left: on.offsetLeft, width: on.offsetWidth } : null
  }, [])
  const measure = useCallback(() => {
    if (carrying) return
    const next = where()
    shown.spot = next
    setSpot((was) => (was?.left === next?.left && was?.width === next?.width ? was : next))
  }, [carrying, where, shown])

  useLayoutEffect(() => {
    if (!carrying) return
    const next = where()
    if (next === null || (next.left === from?.left && next.width === from?.width)) return setCarrying(false)
    return afterPaint(() => {
      setSliding(true)
      shown.spot = next
      setSpot(next)
      setCarrying(false)
    })
  }, [carrying, where, from, shown])

  useLayoutEffect(() => {
    const animate = chosen.current && !still()
    chosen.current = false
    if (!carrying) setSliding(animate)
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [value])

  /* every render: options reordered or replaced move the chosen one without resizing anything watched */
  useLayoutEffect(measure)

  useLayoutEffect(() => {
    const group = ref.current
    if (!group) return
    const watch = new ResizeObserver(measure)
    watch.observe(group)
    for (const o of group.querySelectorAll('[role="radio"]')) watch.observe(o)
    return () => watch.disconnect()
  })

  return { ref, spot, sliding, chose: () => (chosen.current = true), landed: () => setSliding(false) }
}

function Tip({ tip, children }: { tip?: { label: string; kbd?: string }; children: ReactElement }) {
  return tip ? (
    <Tooltip label={tip.label} kbd={tip.kbd}>
      {children}
    </Tooltip>
  ) : (
    children
  )
}

/**
 * An option's dot, kept while it goes: it shrinks and fades as the room it
 * took closes, then leaves. Coming, it grows in from nothing (@starting-style).
 * Where the switch was drawn again, it starts as the last one showed it (was):
 * one that stays doesn't grow in again, one that went goes from there.
 */
function Dot({
  kind,
  was,
  onShown,
}: {
  kind: SegmentedOption<string>['dot']
  was: SegmentedOption<string>['dot']
  onShown: (kind: SegmentedOption<string>['dot']) => void
}) {
  const [shown, setShown] = useState(kind ?? was)
  // As the last switch left it, for its first frame: no growing in, no change of colour, then on as it is now.
  const [kept, setKept] = useState(was !== undefined)
  useEffect(() => (kept ? afterPaint(() => setKept(false)) : undefined), [kept])
  useEffect(() => {
    onShown(kind)
  }, [kind, onShown])
  // A dot of a kind shows as that kind; one gone keeps the last kind while it leaves.
  if (!kept && kind !== undefined && kind !== shown) setShown(kind)
  const leaving = !kept && kind === undefined && shown !== undefined
  if (shown === undefined) return null
  return (
    <span
      className={cx(d.slot, kept && d.kept, leaving && d.leaving)}
      aria-hidden="true"
      onTransitionEnd={(event) => {
        // Its room closed, or, with motion reduced, it faded.
        if (leaving && (event.propertyName === 'width' || event.propertyName === 'opacity')) setShown(undefined)
      }}
    >
      <span className={cx(s.dot, s[shown], d.dot)} />
    </span>
  )
}
