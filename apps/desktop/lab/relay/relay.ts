import { useEffect, useRef, useState } from 'react'

/*
 * Reach this computer from anywhere, as this lab plays it, for the slim account: signing in gives you the relay, free,
 * and nothing else yet. Nothing reaches a cloud or a relay.
 *
 * Signed in, the relay is on at once (as the first-run sign-in has it) and a press away from off. Turned on, this Mac
 * makes its relay key, Althar Cloud signs it a pass, and it links to its region's relay: Connecting, then On. What goes
 * wrong, each still leaving its own network as it was: the pass lapses with the sign-in here, this Mac is unlinked from
 * the account elsewhere, or another computer links with a copy of its relay key and takes its place.
 *
 * The phone beside it is at home on the Mac's Wi-Fi, or away. Away, it reaches the Mac through the relay where it's on,
 * and otherwise can't be reached right now. Back on the Wi-Fi, a phone that couldn't reach it from away tells the Mac.
 */

/** Where the account stands on this computer. */
export type Account = 'out' | 'code' | 'ranOut' | 'in'

/** Why it's signed out, where it is: the person's own choice, or the pass lapsing with the sign-in, or this Mac unlinked. */
export type OutWhy = 'chose' | 'lapsed' | 'removed'

/** The relay, signed in. */
export type Relay = 'off' | 'connecting' | 'on' | 'copied'

export interface RelayState {
  readonly account: Account
  readonly why: OutWhy
  readonly relay: Relay
  /** The person turned it off themselves: signing in again leaves it off. */
  readonly turnedOff: boolean
  /** A paired phone couldn't reach this Mac away from its Wi-Fi, and said so once it was back on it. */
  readonly tried: boolean
  /** The phone has this Mac's relay names: the relay has been on since it paired. */
  readonly known: boolean
  /** The phone, away from this Mac's Wi-Fi. */
  readonly away: boolean
  /** The phone reached this Mac through the relay, this time away. */
  readonly reachedAway: boolean
}

export type Moment = 'out' | 'off' | 'connecting' | 'on' | 'lapsed' | 'removed' | 'copied'

export const MOMENTS: readonly { readonly key: Moment; readonly label: string }[] = [
  { key: 'out', label: 'Signed out' },
  { key: 'off', label: 'Off' },
  { key: 'connecting', label: 'Connecting' },
  { key: 'on', label: 'On' },
  { key: 'lapsed', label: 'Pass lapsed' },
  { key: 'removed', label: 'Mac removed' },
  { key: 'copied', label: 'Key copied' },
]

export const momentOf = (state: RelayState): Moment => (state.account !== 'in' ? (state.why === 'chose' ? 'out' : state.why) : state.relay)

export const stateAt = (moment: Moment, keep?: Pick<RelayState, 'away' | 'tried'>): RelayState => {
  const base: RelayState = {
    account: 'in',
    why: 'chose',
    relay: 'off',
    turnedOff: false,
    tried: keep?.tried ?? false,
    known: false,
    away: keep?.away ?? false,
    reachedAway: false,
  }
  switch (moment) {
    case 'out':
      return { ...base, account: 'out' }
    case 'off':
      return { ...base, turnedOff: true }
    case 'connecting':
      return { ...base, relay: 'connecting', known: true, tried: false }
    case 'on':
      return { ...base, relay: 'on', known: true, tried: false }
    case 'lapsed':
    case 'removed':
      return { ...base, account: 'out', why: moment, known: true, tried: false }
    case 'copied':
      return { ...base, relay: 'copied', known: true, tried: false }
  }
}

/** The phone, as it stands: reached at home, reached away through the relay, connecting, or not reached. */
export type PhoneLink = 'home' | 'relay' | 'connecting' | 'unreached'

export const phoneLinkOf = (state: RelayState): PhoneLink => {
  if (!state.away) return 'home'
  if (state.account !== 'in') return 'unreached'
  if (state.relay === 'on') return 'relay'
  if (state.relay === 'connecting') return 'connecting'
  return 'unreached'
}

export const CODE = 'KX4-27Q'
export const NEXT_CODE = 'R7M-4PW'
export const CODE_SECONDS = 600
/** How long linking takes, as the lab plays it: a pass, then the link. */
const LINKING_MS = 1600

export interface RelayModel {
  readonly state: RelayState
  readonly left: number
  readonly code: string
  readonly signIn: () => void
  readonly cancelSignIn: () => void
  /** The browser confirmed the code: signed in, and the relay comes on, unless the person turned it off before. */
  readonly confirm: () => void
  readonly setRelay: (on: boolean) => void
  /** A new relay key, after another computer linked with a copy of the old one: the copy is shut out. */
  readonly newKey: () => void
  readonly setAway: (away: boolean) => void
  readonly setTried: (tried: boolean) => void
}

export function useRelay(moment: Moment, onMoment: (moment: Moment) => void): RelayModel {
  const [state, setState] = useState<RelayState>(() => stateAt(moment))
  const [left, setLeft] = useState(CODE_SECONDS)
  const [code, setCode] = useState(CODE)
  const timer = useRef<number | null>(null)
  const clear = () => {
    if (timer.current !== null) window.clearTimeout(timer.current)
    timer.current = null
  }
  useEffect(() => clear, [])

  // The bar jumped to a moment: the relay as it stands there, the phone where it was.
  const [shown, setShown] = useState(moment)
  if (shown !== moment) {
    setShown(moment)
    if (momentOf(state) !== moment) {
      clear()
      setState((was) => stateAt(moment, was))
      setLeft(CODE_SECONDS)
      setCode(CODE)
    }
  }
  // What the person did moved it: the bar follows.
  useEffect(() => {
    const now = momentOf(state)
    if (now !== moment) onMoment(now)
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- follows the relay only
  }, [state])

  // Connecting: a pass, then the link, then on.
  useEffect(() => {
    if (state.relay !== 'connecting' || state.account !== 'in') return
    clear()
    timer.current = window.setTimeout(
      () => setState((was) => (was.relay === 'connecting' ? { ...was, relay: 'on', known: true, tried: false } : was)),
      LINKING_MS,
    )
  }, [state.relay, state.account])

  // The code counts down while it waits; at nought it has run out.
  useEffect(() => {
    if (state.account !== 'code') return
    const tick = window.setInterval(() => setLeft((was) => Math.max(0, was - 1)), 1000)
    return () => window.clearInterval(tick)
  }, [state.account])
  useEffect(() => {
    if (state.account === 'code' && left === 0) setState((was) => ({ ...was, account: 'ranOut' }))
  }, [left, state.account])

  // The phone, away: through the relay it reached the Mac; not reached and with no relay names, it remembers it tried,
  // and tells the Mac once it's back on the Wi-Fi.
  const link = phoneLinkOf(state)
  useEffect(() => {
    if (link === 'relay') setState((was) => (was.reachedAway ? was : { ...was, reachedAway: true }))
  }, [link])

  const set = (next: Partial<RelayState>) => setState((was) => ({ ...was, ...next }))
  return {
    state,
    left,
    code,
    signIn: () => {
      setLeft(CODE_SECONDS)
      setCode((was) => (state.account === 'ranOut' ? (was === CODE ? NEXT_CODE : CODE) : was))
      set({ account: 'code' })
    },
    cancelSignIn: () => set({ account: 'out' }),
    confirm: () =>
      setState((was) => ({
        ...was,
        account: 'in',
        why: 'chose',
        relay: was.turnedOff ? 'off' : 'connecting',
      })),
    setRelay: (on) =>
      setState((was) =>
        on ? { ...was, relay: 'connecting', turnedOff: false } : { ...was, relay: 'off', turnedOff: true, reachedAway: false },
      ),
    newKey: () => set({ relay: 'connecting' }),
    setAway: (away) =>
      setState((was) => {
        // Back home from away where nothing reached it, and with no relay to try: it says so to the Mac.
        const unreached = phoneLinkOf(was) === 'unreached' && !was.known
        return { ...was, away, tried: !away && was.away && unreached ? true : was.tried, reachedAway: away ? was.reachedAway : false }
      }),
    setTried: (tried) => set({ tried }),
  }
}

export const minutes = (seconds: number) => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`

/** Mara, of Kestrel Labs, as the first-run sign-in has her. */
export const PERSON = { name: 'Mara Okafor', handle: 'mara', email: 'mara@kestrel.dev' }

/** This Mac, as the account and the phone name it, and its address on its own network. */
export const HERE = { name: 'MacBook Pro', address: 'mara-mbp.local:6769' }

/** The phone paired with it. */
export const PHONE = { name: 'Mara’s iPhone', paired: '3 December' }

/** When the phone tried from away, and when the Mac was unlinked elsewhere: today is Sunday 6 December. */
export const TRIED_AT = 'today at 08:12'
export const ELSEWHERE = { from: 'Mac mini', at: 'today at 13:40' }

/** The other computers on the account: the relay on one, off on another. */
export const OTHERS = [
  { id: 'mini', name: 'Mac mini', kind: 'desktop' as const, relay: true, seen: null },
  { id: 'build', name: 'build-box', kind: 'server' as const, relay: false, seen: '3 days ago' },
]
