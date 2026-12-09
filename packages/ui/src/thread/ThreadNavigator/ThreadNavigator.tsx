import { type KeyboardEvent, memo, useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react'

import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { virtualThreadIn } from '../../lib/dom/virtual'
import { HoverCard, HoverCardProvider } from '../../primitives/HoverCard/HoverCard'
import { type ThreadStop, useThreadNavigation } from './navigation'
import s from './ThreadNavigator.module.css'

export interface ThreadNavigatorText {
  label: string
  jump: (position: number, prompt: string) => string
}

export const threadNavigatorText: ThreadNavigatorText = {
  label: 'Conversation navigation',
  jump: (position, prompt) => `Go to message ${position}: ${prompt}`,
}

export type ThreadNavigatorProps = RootProps<
  'nav',
  {
    scroll: RefObject<HTMLElement | null>
    text?: Partial<ThreadNavigatorText>
  }
>

/**
 * Stops past those in the navigator's view, each way, whose preview is ready: more than a turn of the wheel moves it. A
 * long thread has a stop for each of hundreds of messages, and each preview is a tooltip of its own, its work done again
 * each time the task is shown; so only the stops the pointer and the keys can come to soon have one.
 */
const AROUND = 16

/** How long a preview that has shut stays ready, so it shuts as it does anywhere: past its 90ms. */
const SHUTTING = 300

interface Reach {
  readonly from: number
  readonly to: number
}

/** The stops in the navigator's view, and AROUND each way. */
const reachOf = (nav: HTMLElement, count: number): Reach => {
  const step = nav.scrollHeight / Math.max(count, 1)
  return {
    from: Math.max(0, Math.floor(nav.scrollTop / step) - AROUND),
    to: Math.min(count, Math.ceil((nav.scrollTop + nav.clientHeight) / step) + AROUND),
  }
}

/** Takes the view to a stop's message, 30px under its top. */
const goTo = (el: HTMLElement | null, stop: ThreadStop) => {
  if (!el) return
  // A thread drawn only near the view draws the message first, and puts it there.
  if (stop.key !== undefined) virtualThreadIn(el)?.bring(stop.key, 30)
  else if (stop.target) el.scrollTop += stop.target.getBoundingClientRect().top - el.getBoundingClientRect().top - 30
}

/** A quiet tick per message: point or focus to preview, press to return to it. */
export function ThreadNavigator({ scroll, text, className, ref, ...rest }: ThreadNavigatorProps) {
  const t = { ...threadNavigatorText, ...text }
  const { stops, active, overflow } = useThreadNavigation(scroll)
  const activeIndex = stops.findIndex((stop) => stop.id === active)
  const own = useRef<HTMLElement | null>(null)
  const both = useCallback(
    (el: HTMLElement | null) => {
      own.current = el
      if (typeof ref === 'function') ref(el)
      else if (ref) ref.current = el
    },
    [ref],
  )
  // Stable, so a stop redraws only where it changes: in a long thread, the few by the one in view.
  const onKeyDown = useCallback((event: KeyboardEvent<HTMLButtonElement>) => {
    if (event.defaultPrevented) return
    const buttons = Array.from(own.current?.querySelectorAll('button') ?? [])
    const at = buttons.findIndex((button) => button === event.target)
    if (at < 0) return
    let next = at
    switch (event.key) {
      case 'ArrowUp':
        next = Math.max(0, at - 1)
        break
      case 'ArrowDown':
        next = Math.min(buttons.length - 1, at + 1)
        break
      case 'Home':
        next = 0
        break
      case 'End':
        next = buttons.length - 1
        break
      default:
        return
    }
    event.preventDefault()
    buttons[next]?.focus()
  }, [])
  const go = useCallback((stop: ThreadStop) => goTo(scroll.current, stop), [scroll])
  // The stops whose preview is ready: those in reach, the first and the last, the one the keys are on, and any showing.
  const [reach, setReach] = useState<Reach>({ from: 0, to: 0 })
  const reachNow = useCallback(() => {
    const nav = own.current
    if (!nav) return
    const next = reachOf(nav, stops.length)
    setReach((was) => (was.from === next.from && was.to === next.to ? was : next))
  }, [stops.length])
  const [focused, setFocused] = useState<string | null>(null)
  const focusedOn = useRef<Element | null>(null)
  const onFocused = useCallback((id: string, button: Element) => {
    focusedOn.current = button
    setFocused(id)
  }, [])
  // A stop pressed is drawn as it was until the press is over: readied in between, as by the focus the press gives it or
  // the view's scroll, its tick would be drawn anew, and the click its press began would land on one no longer there.
  const [press, setPress] = useState<{ readonly id: string; readonly ready: boolean } | null>(null)
  const onPressed = useCallback((id: string, ready: boolean) => {
    setPress({ id, ready })
    const over = () => {
      removeEventListener('pointerup', over, true)
      removeEventListener('pointercancel', over, true)
      // After the click the release makes, which comes with it.
      setTimeout(() => setPress((was) => (was?.id === id ? null : was)), 0)
    }
    addEventListener('pointerup', over, true)
    addEventListener('pointercancel', over, true)
  }, [])
  const [showing, setShowing] = useState<ReadonlySet<string>>(() => new Set())
  const shutting = useRef(new Map<string, ReturnType<typeof setTimeout>>())
  const onShown = useCallback((id: string, open: boolean) => {
    clearTimeout(shutting.current.get(id))
    const set = (has: boolean) =>
      setShowing((was) => {
        if (was.has(id) === has) return was
        const next = new Set(was)
        if (has) next.add(id)
        else next.delete(id)
        return next
      })
    if (open) set(true)
    else
      shutting.current.set(
        id,
        setTimeout(() => set(false), SHUTTING),
      )
  }, [])
  useEffect(() => {
    const timers = shutting.current
    return () => timers.forEach((timer) => clearTimeout(timer))
  }, [])
  // A stop the keys come to out of reach has its preview made ready, which draws its tick again: the focus stays on it.
  useLayoutEffect(() => {
    const was = focusedOn.current
    if (was === null || was.isConnected) return
    focusedOn.current = null
    if (document.activeElement !== null && document.activeElement !== document.body) return
    const at = stops.findIndex((stop) => stop.id === focused)
    own.current?.querySelectorAll('button')[at]?.focus({ preventScroll: true })
  })
  useEffect(() => {
    const nav = own.current
    const current = nav?.querySelector<HTMLElement>('[aria-current]')
    if (!nav || !current) return
    if (current.offsetTop < nav.scrollTop) nav.scrollTop = current.offsetTop
    else if (current.offsetTop + current.offsetHeight > nav.scrollTop + nav.clientHeight)
      nav.scrollTop = current.offsetTop + current.offsetHeight - nav.clientHeight
    reachNow()
  }, [active, overflow, stops.length, reachNow])
  if (!overflow || stops.length < 2) return null
  return (
    <nav
      ref={both}
      aria-label={t.label}
      className={cx(s.navigator, className)}
      onScroll={reachNow}
      // As the window's size changes the view does, with no scroll: the pointer coming finds it in reach.
      onPointerEnter={reachNow}
      {...rest}
    >
      <HoverCardProvider delay={100}>
        {stops.map((stop, i) => (
          <Stop
            key={stop.id}
            stop={stop}
            label={t.jump(i + 1, stop.prompt)}
            distance={activeIndex < 0 ? 3 : Math.min(Math.abs(i - activeIndex), 3)}
            current={stop.id === active}
            ready={
              press?.id === stop.id
                ? press.ready
                : (i >= reach.from && i < reach.to) || i === 0 || i === stops.length - 1 || stop.id === focused || showing.has(stop.id)
            }
            onKeyDown={onKeyDown}
            onGo={go}
            onFocused={onFocused}
            onPressed={onPressed}
            onShown={onShown}
          />
        ))}
      </HoverCardProvider>
    </nav>
  )
}

/** A stop's tick, with its preview once ready: drawn again only when it, how near the one in view it is, or that, changes. */
const Stop = memo(function Stop({
  stop,
  label,
  distance,
  current,
  ready,
  onKeyDown,
  onGo,
  onFocused,
  onPressed,
  onShown,
}: {
  stop: ThreadStop
  label: string
  distance: number
  current: boolean
  ready: boolean
  onKeyDown: (event: KeyboardEvent<HTMLButtonElement>) => void
  onGo: (stop: ThreadStop) => void
  onFocused: (id: string, button: Element) => void
  onPressed: (id: string, ready: boolean) => void
  onShown: (id: string, open: boolean) => void
}) {
  const tick = (
    <button
      type="button"
      className={s.stop}
      aria-label={label}
      data-distance={distance}
      aria-current={current ? 'location' : undefined}
      onKeyDown={onKeyDown}
      onPointerDown={() => onPressed(stop.id, ready)}
      onFocus={(event) => onFocused(stop.id, event.currentTarget)}
      onClick={() => onGo(stop)}
    >
      <span className={s.tick} aria-hidden="true" />
    </button>
  )
  if (!ready) return tick
  return (
    <HoverCard
      placement="left"
      align="center"
      className={s.preview}
      onOpenChange={(open) => onShown(stop.id, open)}
      card={
        <>
          <span className={s.prompt}>{stop.prompt}</span>
          {stop.reply && <span className={s.reply}>{stop.reply}</span>}
        </>
      }
    >
      {tick}
    </HoverCard>
  )
})
