import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import type { Ran } from '../scenario/run'
import type { Scenario } from '../scenario/scenario'
import { dbDiff, tablesNamed } from './dbDiff'
import { type Difference, differencesIn } from './differences'
import { alike, naming } from './normalize'
import { transcriptOf } from './transcript'
import { withoutDone, withoutObserved, withoutReceipts } from './without'

/** A difference let be: where, `*` for anything, in one scenario or any, and why. */
export interface Accepted {
  readonly at?: string
  /** Or what one runtime keeps receipts of asking outside Althar and the other doesn't: neither's are compared (`withoutReceipts`). */
  readonly receipts?: string
  /** Or what one runtime observes for itself and the other doesn't, as `subject_type.kind`: neither's are compared (`withoutObserved`). */
  readonly observed?: string
  /** Or a kind of follow-up (`work_items.kind`) one runtime doesn't do all of yet: that it is done with isn't compared (`withoutDone`). */
  readonly owed?: string
  readonly scenario?: string
  /** What the first runtime has there and what the other, as the report shows each, where only that is let be. */
  readonly one?: string
  readonly other?: string
  readonly reason: string
}

/** The differences let be between the runtimes (apps/runtime/accepted.json): none, until one has a reason to be there. */
export const accepted = (): ReadonlyArray<Accepted> => {
  const file = join(import.meta.dirname, '../../../../apps/runtime/accepted.json')
  return (JSON.parse(readFileSync(file, 'utf8')) as { readonly accepted: ReadonlyArray<Accepted> }).accepted
}

const lets = ({ at, scenario, one, other }: Accepted, name: string) => {
  if (at === undefined) return () => false
  const pattern = new RegExp(
    `^${at
      .split('*')
      .map((part) => part.replace(/[$()*+.?[\\\]^{|}]/g, '\\$&'))
      .join('.*')}$`,
    's',
  )
  return (difference: Difference) =>
    (scenario === undefined || scenario === name) &&
    pattern.test(difference.at) &&
    (one === undefined || one === difference.one) &&
    (other === undefined || other === difference.other)
}

/**
 * Where two runs of a scenario differ, in what they answered, their feed, what their agents received, their stores and what
 * they left on the disk. `feedNames` is false where the scenario doesn't have their feeds compared (`transcriptOf`).
 */
export const compare = (
  name: string,
  one: Ran,
  other: Ran,
  letBe: ReadonlyArray<Accepted> = accepted(),
  feedNames = true,
): ReadonlyArray<Difference> => {
  const left = (of: 'receipts' | 'observed' | 'owed') =>
    new Set(letBe.flatMap((one) => (one[of] === undefined || (one.scenario ?? name) !== name ? [] : [one[of]])))
  const [receipts, observed, owed] = [left('receipts'), left('observed'), left('owed')]
  const read = (whole: Ran) => {
    const ran = withoutDone(withoutObserved(withoutReceipts(whole, receipts), observed), owed)
    const names = naming(ran)
    // The transcript first: the rows' new ids are named by where a client met them, where one did.
    const { answers, feed, agents } = transcriptOf(ran, names, feedNames)
    return { answers, feed, agents, tables: tablesNamed(ran, names), disk: alike(ran.disk, names.named) }
  }
  const [here, there] = [read(one), read(other)]
  const waived = letBe.map((one) => lets(one, name))
  return [
    ...differencesIn(here.answers, there.answers, 'answers › '),
    ...differencesIn(here.feed, there.feed, 'feed › '),
    ...differencesIn(here.agents, there.agents, 'agents › '),
    ...dbDiff(here.tables, there.tables),
    ...differencesIn(here.disk, there.disk, 'disk › '),
  ].filter((difference) => !waived.some((let_) => let_(difference)))
}

/** Whether a scenario has the feeds compared. */
export const comparesFeed = ({ compared }: Pick<Scenario, 'compared'>) => compared?.some((place) => place.startsWith('feed')) ?? true

/**
 * Those of them where a scenario has the two compared: all of them, unless it says where (`Scenario.compared`). How often a row
 * there was written is left out too, as a look beside it writes the same row.
 */
export const within = ({ compared }: Pick<Scenario, 'compared'>, differences: ReadonlyArray<Difference>): ReadonlyArray<Difference> =>
  compared === undefined
    ? differences
    : differences.filter(({ at }) => compared.some((place) => at.startsWith(place)) && !at.endsWith(' › revision'))

const SHOWN = 40

/** The differences as a person reads them, the first of them where there are many; empty where there are none. */
export const report = (name: string, one: Ran, other: Ran, differences: ReadonlyArray<Difference>): string =>
  differences.length === 0
    ? ''
    : [
        `${name}: ${one.program} and ${other.program} differ in ${differences.length} ${differences.length === 1 ? 'place' : 'places'}`,
        ...differences.slice(0, SHOWN).map((one) => `  ${one.at}\n    - ${one.one}\n    + ${one.other}`),
        ...(differences.length > SHOWN ? [`  and ${differences.length - SHOWN} more`] : []),
      ].join('\n')
