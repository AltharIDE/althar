import { useMemo, useSyncExternalStore } from 'react'

import { type Child, childrenAt, LANDING_ORDER, type Said, type Standing } from './run.ts'
import { lab, type Moment } from './state.ts'

/*
 * What the person did on the page, shown at once and kept until the moment
 * changes: messages sent to a task, an answer, a move, a landing pressed, a
 * decision on what happens while the week is out. The run reads through it.
 */

export type Sending = 'after' | 'now'

export interface Acts {
  readonly said: Readonly<Record<string, ReadonlyArray<Said & { readonly sending?: Sending }>>>
  readonly standing: Readonly<Record<string, Standing>>
  readonly where: Readonly<Record<string, string>>
  readonly moved: Readonly<Record<string, true>>
  /** What waits for the week while it's out: wait for it, or move the held ones to Codex. */
  readonly whileOut: 'wait' | 'codex' | null
  readonly landing: boolean
}

const EMPTY: Acts = { said: {}, standing: {}, where: {}, moved: {}, whileOut: null, landing: false }

let acts: Acts = EMPTY
let at: Moment = lab.get().moment
const listeners = new Set<() => void>()

const tell = () => {
  for (const listener of listeners) listener()
}

lab.subscribe(() => {
  if (lab.get().moment === at) return
  at = lab.get().moment
  acts = EMPTY
  tell()
})

const change = (next: Partial<Acts>) => {
  acts = { ...acts, ...next }
  tell()
}

export const act = {
  /** A message to a task's lead: after its turn, or at once. */
  say: (slug: string, text: string, sending: Sending) =>
    change({ said: { ...acts.said, [slug]: [...(acts.said[slug] ?? []), { from: 'you', text, ago: 0, sending }] } }),
  answer: (slug: string, text: string) =>
    change({
      said: { ...acts.said, [slug]: [...(acts.said[slug] ?? []), { from: 'you', text, ago: 0 }] },
      standing: { ...acts.standing, [slug]: 'working' },
    }),
  moveTo: (slug: string, where: string) =>
    change({
      where: { ...acts.where, [slug]: where },
      standing: { ...acts.standing, [slug]: 'working' },
      said: {
        ...acts.said,
        [slug]: [...(acts.said[slug] ?? []), { from: 'althar', text: `Moved to ${where}; it carries on from its last commit.`, ago: 0 }],
      },
    }),
  stop: (slug: string) => change({ standing: { ...acts.standing, [slug]: 'failed' } }),
  land: () => {
    const order = LANDING_ORDER[lab.get().moment]
    const standing = { ...acts.standing }
    for (const slug of order) if (standing[slug] === undefined) standing[slug] = 'landing'
    change({ landing: true, standing })
  },
  whileOut: (choice: 'wait' | 'codex') => {
    if (choice === 'wait') return change({ whileOut: 'wait' })
    const moved: Record<string, true> = {}
    const standing = { ...acts.standing }
    for (const one of childrenAt(lab.get().moment))
      if (one.standing === 'held') {
        moved[one.slug] = true
        standing[one.slug] = 'working'
      }
    change({ whileOut: 'codex', moved, standing })
  },
}

export const useActs = () =>
  useSyncExternalStore(
    (listener) => (listeners.add(listener), () => listeners.delete(listener)),
    () => acts,
  )

const SOL = { agent: 'codex' as const, model: 'gpt-6.2-sol', effort: 'high' }

/** The run's tasks as the person's presses left them. */
export const useRun = (moment: Moment): ReadonlyArray<Child> => {
  const now = useActs()
  return useMemo(() => byActs(moment, now), [moment, now])
}

const byActs = (moment: Moment, now: Acts): ReadonlyArray<Child> =>
  childrenAt(moment).map((one) => {
    const standing = now.standing[one.slug]
    const where = now.where[one.slug]
    const moved = now.moved[one.slug] === true
    const said = now.said[one.slug]
    return {
      ...one,
      ...(standing === undefined ? {} : { standing }),
      ...(standing === 'working' && one.asks !== undefined ? { asks: undefined } : {}),
      ...(where === undefined ? {} : { where }),
      ...(moved ? { moved: { to: SOL, until: 'Thursday 09:00' } } : {}),
      ...(said === undefined ? {} : { said: [...one.said, ...said] }),
    }
  })
