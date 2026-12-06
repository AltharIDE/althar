import { useEffect, useRef, useState } from 'react'

import { device } from '@althar/ui/device'

/*
 * Your Althar account, as this lab plays it: nothing reaches a cloud. Signed in, it is a profile (a name, a handle,
 * a picture) and the ways you sign in; it signs out on this computer at once, and its projects keep working; deleted,
 * it waits 30 days, with a banner across Settings and Cancel deletion, then goes. Signed out, Settings offers the
 * sign-in of direction C (the app shows a code, the browser only confirms it), as the first-run prototype has it.
 *
 * Every direction draws the same account, so swapping directions keeps the moment.
 */

export interface Person {
  readonly name: string
  readonly handle: string
  readonly email: string
  /** A picture chosen from a file, as an object URL; initials without one. */
  readonly picture: string | null
}

export const MARA: Person = { name: 'Mara Okafor', handle: 'mara', email: 'mara@meridian.dev', picture: null }
/** The longest name a screen should hold: every line that shows it truncates, with the whole on hover. */
export const LONG: Person = {
  name: 'Maximiliana Okafor-Featherstonehaugh',
  handle: 'maximiliana-okafor-featherstonehaugh',
  email: 'maximiliana.okafor-featherstonehaugh@meridian-research.dev',
  picture: null,
}

/** A picture to try the large one with: a warm hillside at dusk, as someone might choose. */
const HILLSIDE = `<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 120 120'><defs><linearGradient id='s' x1='0' y1='0' x2='0' y2='1'><stop offset='0' stop-color='#f4cfa6'/><stop offset='1' stop-color='#e29a78'/></linearGradient></defs><rect width='120' height='120' fill='url(#s)'/><circle cx='80' cy='44' r='15' fill='#fbe6cb'/><path d='M0 78 Q28 60 58 72 T120 66 V120 H0Z' fill='#7c8f74'/><path d='M0 94 Q38 78 78 92 T120 86 V120 H0Z' fill='#3f5a4f'/><path d='M0 108 Q46 98 120 106 V120 H0Z' fill='#2b3f38'/></svg>`
export const SAMPLE_PICTURE = `data:image/svg+xml,${encodeURIComponent(HILLSIDE)}`

export type WayKind = 'passkey' | 'email' | 'github' | 'google' | 'apple'
/** The accounts one may link, to sign in with. */
export type LinkKind = 'github' | 'google' | 'apple'
export const LINKABLE: readonly { readonly kind: LinkKind; readonly title: string }[] = [
  { kind: 'github', title: 'GitHub' },
  { kind: 'google', title: 'Google' },
  { kind: 'apple', title: 'Apple' },
]

/** One way into the account. */
export interface Way {
  readonly id: string
  readonly kind: WayKind
  readonly title: string
  /** Who it is, or where it's kept, and when it was added. */
  readonly note: string
}

export const waysOf = (person: Person): readonly Way[] => [
  { id: 'passkey-mac', kind: 'passkey', title: `Passkey on ${device.this}`, note: 'iCloud Keychain · added 2 December' },
  { id: 'email', kind: 'email', title: 'A code by email', note: person.email },
  { id: 'github', kind: 'github', title: 'GitHub', note: `@${person.handle === 'mara' ? 'mokafor' : person.handle}` },
]

const LINKED_AS: Readonly<Record<LinkKind, string>> = {
  github: '@mokafor',
  google: 'mara.okafor@gmail.com',
  apple: 'mara@icloud.com',
}

/** Where the account stands on this computer. */
export type Phase =
  | 'in'
  | 'out'
  /** The code shown, waiting on the browser. */
  | 'code'
  /** The code ran out before the browser confirmed it. */
  | 'ranOut'

/**
 * Why the account is signed out here: the person chose to, here; or not: their session here was ended from another of
 * their computers, it ran out unused, or this computer was unlinked from another.
 */
export type OutReason = 'chose' | 'ended' | 'expired' | 'removed'

/** What the account knows of why it was signed out, when it wasn't chosen here: from where, and when, as the cloud says. */
export const ELSEWHERE = { from: 'Mac mini', at: 'today at 13:40' }

/** A computer linked to the account: signed in to it, and reachable from anywhere where its relay is on. */
export interface Computer {
  readonly id: string
  readonly name: string
  readonly kind: 'laptop' | 'desktop' | 'server'
  /** This computer. */
  readonly here?: boolean
  /** Its relay is on: Reach this computer from anywhere. */
  readonly relay: boolean
  /** When it was last seen, as the person reads it; null while it is online. */
  readonly seen: string | null
}

export const COMPUTERS: readonly Computer[] = [
  { id: 'here', name: 'MacBook Pro', kind: 'laptop', here: true, relay: true, seen: null },
  { id: 'mini', name: 'Mac mini', kind: 'desktop', relay: true, seen: null },
  { id: 'build', name: 'build-box', kind: 'server', relay: false, seen: '3 days ago' },
  { id: 'thinkpad', name: 'ThinkPad X1 Carbon', kind: 'laptop', relay: false, seen: '26 November' },
]

/** Deleting: asked, or waiting on the passkey that confirms it. */
export type Deleting = null | 'ask' | 'passkey'

export interface AccountState {
  readonly phase: Phase
  readonly person: Person
  readonly ways: readonly Way[]
  /** The day the account is deleted, where deleting it is under way. */
  readonly deletion: string | null
  readonly deleting: Deleting
  /** Why it is signed out, where it is: chosen here, or not. */
  readonly outReason: OutReason | null
  /** The bar's line on a sign-out not chosen here, put aside. */
  readonly noticeAside: boolean
  readonly computers: readonly Computer[]
  /** A computer asked to be unlinked, its dialog open. */
  readonly unlinking: string | null
  /** A way being linked or added, waiting on the browser or the passkey. */
  readonly linking: string | null
}

export const CODE = 'KX4-27Q'
export const NEXT_CODE = 'R7M-4PW'
/** Today is 6 December 2026: 30 days on. */
export const DELETED_ON = '5 January'
export const DELETED_ON_FULL = '5 January 2027'
export const CODE_SECONDS = 600

/** The lab's moments, as its bar jumps to them. */
export type Moment = 'in' | 'deleting' | 'scheduled' | 'out' | 'code' | 'ranOut' | 'ended' | 'expired' | 'removed'

export const MOMENTS: readonly { readonly key: Moment; readonly label: string }[] = [
  { key: 'in', label: 'Signed in' },
  { key: 'deleting', label: 'Deleting' },
  { key: 'scheduled', label: 'Deletion scheduled' },
  { key: 'out', label: 'Signed out' },
  { key: 'code', label: 'Signing in' },
  { key: 'ranOut', label: 'Code ran out' },
  { key: 'ended', label: 'Ended elsewhere' },
  { key: 'expired', label: 'Sign-in ran out' },
  { key: 'removed', label: 'Unlinked elsewhere' },
]

/** Signed out without choosing to: the reasons that aren't the person's own press here. */
export const unchosen = (reason: OutReason | null): reason is 'ended' | 'expired' | 'removed' =>
  reason === 'ended' || reason === 'expired' || reason === 'removed'

export const momentOf = (state: AccountState): Moment =>
  state.phase === 'out' && unchosen(state.outReason)
    ? state.outReason
    : state.phase !== 'in'
      ? state.phase
      : state.deleting !== null
        ? 'deleting'
        : state.deletion !== null
          ? 'scheduled'
          : 'in'

const startOf = (person: Person): AccountState => ({
  phase: 'in',
  person,
  ways: waysOf(person),
  deletion: null,
  deleting: null,
  outReason: null,
  noticeAside: false,
  computers: COMPUTERS,
  unlinking: null,
  linking: null,
})

export const stateAt = (moment: Moment, person: Person): AccountState => {
  const start = startOf(person)
  switch (moment) {
    case 'in':
      return start
    case 'deleting':
      return { ...start, deleting: 'ask' }
    case 'scheduled':
      return { ...start, deletion: DELETED_ON }
    case 'out':
      return { ...start, phase: 'out' }
    case 'code':
      return { ...start, phase: 'code' }
    case 'ranOut':
      return { ...start, phase: 'ranOut' }
    case 'ended':
    case 'expired':
    case 'removed':
      return { ...start, phase: 'out', outReason: moment }
  }
}

export interface AccountModel {
  readonly state: AccountState
  /** Seconds the code shown still works. */
  readonly left: number
  readonly code: string
  readonly setName: (name: string) => void
  readonly setHandle: (handle: string) => void
  readonly setPicture: (picture: string | null) => void
  readonly signOut: () => void
  readonly signIn: () => void
  readonly cancelSignIn: () => void
  /** The browser confirmed the code: signed in. The lab's bar plays the browser. */
  readonly confirm: () => void
  readonly askDelete: () => void
  readonly closeDelete: () => void
  /** Confirmed with a passkey: deleted in 30 days. */
  readonly delete: () => void
  readonly cancelDeletion: () => void
  readonly link: (kind: LinkKind) => void
  readonly unlink: (id: string) => void
  readonly addPasskey: () => void
  readonly askUnlinkComputer: (id: string) => void
  readonly closeUnlinkComputer: () => void
  /** Unlinks a computer: it signs out, and its relay goes off. */
  readonly unlinkComputer: (id: string) => void
  /** Puts the bar's line on a sign-out not chosen here aside. */
  readonly putNoticeAside: () => void
}

/** Why a handle won't do, or null. */
export const handleProblem = (handle: string, own: string): string | null => {
  if (handle === own) return null
  if (handle.length < 2) return 'A handle has at least 2 characters.'
  if (handle.length > 39) return 'A handle has at most 39 characters.'
  if (!/^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$/.test(handle))
    return 'Use lowercase letters, numbers and hyphens, starting and ending with a letter or number.'
  if (['admin', 'althar', 'support', 'mara-okafor', 'team'].includes(handle)) return `@${handle} is taken.`
  return null
}

export function useAccount(moment: Moment, person: Person, onMoment: (moment: Moment) => void): AccountModel {
  const [state, setState] = useState<AccountState>(() => stateAt(moment, person))
  const [left, setLeft] = useState(CODE_SECONDS)
  const [code, setCode] = useState(CODE)
  const timers = useRef<number[]>([])
  const later = (ms: number, act: () => void) => {
    timers.current.push(window.setTimeout(act, ms))
  }
  useEffect(() => () => timers.current.forEach((one) => window.clearTimeout(one)), [])

  // The bar jumped to a moment, or to the other person: the account as it stands there.
  const [shown, setShown] = useState({ moment, person })
  if (shown.moment !== moment || shown.person !== person) {
    setShown({ moment, person })
    if (momentOf(state) !== moment || state.person.name !== person.name || state.person.picture !== person.picture) {
      setState(stateAt(moment, person))
      setLeft(CODE_SECONDS)
      setCode(CODE)
    }
  }
  // What the person did moved the account: the bar follows.
  useEffect(() => {
    const now = momentOf(state)
    if (now !== moment) onMoment(now)
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- follows the account only
  }, [state])

  // The code counts down while it waits; at nought it has run out.
  useEffect(() => {
    if (state.phase !== 'code') return
    const tick = window.setInterval(() => setLeft((was) => Math.max(0, was - 1)), 1000)
    return () => window.clearInterval(tick)
  }, [state.phase])
  useEffect(() => {
    if (state.phase === 'code' && left === 0) setState((was) => ({ ...was, phase: 'ranOut' }))
  }, [left, state.phase])

  const set = (next: Partial<AccountState>) => setState((was) => ({ ...was, ...next }))
  const setPerson = (next: Partial<Person>) =>
    setState((was) => {
      const person = { ...was.person, ...next }
      return { ...was, person, ways: was.ways.map((way) => (way.kind === 'email' ? { ...way, note: person.email } : way)) }
    })
  return {
    state,
    left,
    code,
    setName: (name) => setPerson({ name }),
    setHandle: (handle) => setPerson({ handle }),
    setPicture: (picture) => setPerson({ picture }),
    signOut: () => set({ phase: 'out', outReason: 'chose', deleting: null }),
    signIn: () => {
      setLeft(CODE_SECONDS)
      setCode((was) => (state.phase === 'ranOut' ? (was === CODE ? NEXT_CODE : CODE) : was))
      set({ phase: 'code' })
    },
    cancelSignIn: () => set({ phase: 'out' }),
    confirm: () => set({ phase: 'in', outReason: null, noticeAside: false }),
    askDelete: () => set({ deleting: 'ask' }),
    closeDelete: () => set({ deleting: null }),
    delete: () => {
      set({ deleting: 'passkey' })
      // The system's passkey sheet, as the lab plays it.
      later(1400, () => set({ deleting: null, deletion: DELETED_ON }))
    },
    cancelDeletion: () => set({ deletion: null }),
    link: (kind) => {
      set({ linking: kind })
      later(1600, () =>
        setState((was) => ({
          ...was,
          linking: null,
          ways: [
            ...was.ways,
            { id: kind, kind, title: LINKABLE.find((one) => one.kind === kind)!.title, note: `${LINKED_AS[kind]} · linked today` },
          ],
        })),
      )
    },
    unlink: (id) => setState((was) => ({ ...was, ways: was.ways.filter((way) => way.id !== id) })),
    askUnlinkComputer: (id) => set({ unlinking: id }),
    closeUnlinkComputer: () => set({ unlinking: null }),
    unlinkComputer: (id) => setState((was) => ({ ...was, unlinking: null, computers: was.computers.filter((one) => one.id !== id) })),
    putNoticeAside: () => set({ noticeAside: true }),
    addPasskey: () => {
      set({ linking: 'passkey-new' })
      later(1400, () =>
        setState((was) => ({
          ...was,
          linking: null,
          ways: [
            ...was.ways.filter((way) => way.kind === 'passkey'),
            { id: `passkey-${Date.now()}`, kind: 'passkey', title: 'Passkey in 1Password', note: 'Added today' },
            ...was.ways.filter((way) => way.kind !== 'passkey'),
          ],
        })),
      )
    },
  }
}

export const initialsOf = (name: string) =>
  name
    .split(/[\s-]+/)
    .filter((part) => part !== '')
    .slice(0, 2)
    .map((part) => part[0]!.toUpperCase())
    .join('')

export const minutes = (seconds: number) => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`
