import { ProjectInk } from '@althar/ui/foundations'

/*
 * A richer palette for a project's mark: the twelve muted inks the contract has, and twelve brighter ones beside them,
 * worked out in OKLCH to sit with them (lighter, a little more chroma, the hues the muted ones leave out). Still clear
 * of cobalt and violet, which say what runs and what waits on you. The new twelve are the lab's own: picking one shows
 * it here, and nothing is kept.
 */

export interface Ink {
  readonly id: string
  readonly name: string
  readonly hex: string
  /** Its hue, for the ring and the strip, which go round the wheel. */
  readonly hue: number
  /** One of the contract's twelve, which the project keeps. */
  readonly kept: ProjectInk | null
}

const ink = (id: string, name: string, hex: string, hue: number, kept: ProjectInk | null = null): Ink => ({ id, name, hex, hue, kept })

/** The muted twelve, as the contract has them. */
export const MUTED: ReadonlyArray<Ink> = [
  ink('rose', 'Rose', '#a24d5c', 11, ProjectInk.Rose),
  ink('brick', 'Brick', '#923b34', 27, ProjectInk.Brick),
  ink('clay', 'Clay', '#b4532a', 42, ProjectInk.Clay),
  ink('umber', 'Umber', '#6e4b3a', 47, ProjectInk.Umber),
  ink('sand', 'Sand', '#998a71', 80, ProjectInk.Sand),
  ink('ochre', 'Ochre', '#8a6d2f', 84, ProjectInk.Ochre),
  ink('olive', 'Olive', '#6b7330', 115, ProjectInk.Olive),
  ink('moss', 'Moss', '#4f7a4a', 142, ProjectInk.Moss),
  ink('slate', 'Slate', '#56616e', 253, ProjectInk.Slate),
  ink('teal', 'Teal', '#2f6f7a', 210, ProjectInk.Teal),
  ink('indigo', 'Indigo', '#4e5c96', 272, ProjectInk.Indigo),
  ink('plum', 'Plum', '#814a76', 335, ProjectInk.Plum),
]

/** The bright twelve, each over the muted one nearest its hue. */
export const BRIGHT: ReadonlyArray<Ink> = [
  ink('peony', 'Peony', '#d5848e', 12),
  ink('berry', 'Berry', '#a23954', 8),
  ink('tomato', 'Tomato', '#d05239', 33),
  ink('coral', 'Coral', '#d97c50', 45),
  ink('tangerine', 'Tangerine', '#df8b36', 62),
  ink('saffron', 'Saffron', '#ddac3f', 84),
  ink('citron', 'Citron', '#b3b94f', 112),
  ink('fern', 'Fern', '#54994d', 142),
  ink('jade', 'Jade', '#2f9379', 172),
  ink('lagoon', 'Lagoon', '#3c94a1', 208),
  ink('denim', 'Denim', '#4b6e96', 252),
  ink('orchid', 'Orchid', '#ad6299', 338),
]

/** All twenty-four, round the wheel. */
export const WHEEL: ReadonlyArray<Ink> = [...MUTED, ...BRIGHT].toSorted((a, b) => a.hue - b.hue || a.hex.localeCompare(b.hex))

export const inkById = (id: string): Ink | undefined => WHEEL.find((one) => one.id === id)
