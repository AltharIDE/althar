import type { Maker } from './state'

/*
 * What each model said of its own work, as it said it (entries/*.txt), and a
 * few facts of each entry. Put in as the entries come in.
 */
interface Said {
  readonly v1: string
  readonly v1Said: string
  readonly v2: string
  readonly v2Said: string
  /** What the person asks of the winner after the pick: something of the other's. */
  readonly borrow: string
  readonly v3: string
  readonly v3Said: string
  readonly part: string
  readonly partSaid: string
  readonly doing: string
}
export const NOTES: Readonly<Record<Maker, Said>> = {
  opus: {
    v1: 'The present is the page',
    v1Said: 'The present is the page: each class is a badly disguised pot you wrap, tag and write a note for.',
    v2: 'x',
    v2Said: 'x',
    borrow: 'x',
    v3: 'x',
    v3Said: 'x',
    part: 'The date leads, pots show the places left',
    partSaid: 'Every fact weighed the same; now the date leads, and three clay pots on a shelf show the places left.',
    doing: 'The present is the page: each class is a badly disguised pot you wrap, tag and write a note for.',
  },
  sol: {
    v1: 'A studio print becomes the card',
    v1Said: 'A clay-red studio print becomes a personal gift card as you choose a class and write your note.',
    v2: 'x',
    v2Said: 'x',
    borrow: 'x',
    v3: 'x',
    v3Said: 'x',
    part: 'x',
    partSaid: 'x',
    doing: 'A clay-red studio print becomes a personal gift card as you choose a class and write your note.',
  },
}
export const FACTS: Readonly<Record<Maker, { readonly added: number; readonly took: string }>> = {
  opus: { added: 218, took: '5m 45s' },
  sol: { added: 397, took: '6m 1s' },
}
export const REVIEWED: Readonly<Record<Maker, { readonly summary: string; readonly findings: ReadonlyArray<object> }>> = {
  opus: { summary: '', findings: [] },
  sol: { summary: '', findings: [] },
}
