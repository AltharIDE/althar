/*
 * How evenly what moves is seen to move (README.md, "How evenly it moves"). A count of frames can't say: each may come on
 * time and yet show the content where it stood a moment before or after the moment the frame is seen at, and that is what an
 * eye that follows it sees shake. So each frame is held to where what moves should be as the display shows it. How far it
 * is behind by the same time in every frame is lag, which is said apart; what is left of it is judder.
 */

/** What moves, in one frame a display showed: when it was seen, in ms, and where it had what moves. */
export interface Shown {
  readonly at: number
  /** In px for what is scrolled; for a motion, the moment of its own time it was drawn at, in ms. */
  readonly stands: number
}

export interface Judder {
  /** Frames seen while it moved, and how many of the display's own went by with none new. */
  readonly frames: number
  readonly missed: number
  /** How long after the hand it is, in ms: the same in each frame. */
  readonly lag: number
  /** How far it is seen from where it should be with that lag, at the 95th percentile and at most. */
  readonly off: number
  readonly offMost: number
  /** How far each step is from the one it should have taken since the frame before, at the 95th percentile and at most. */
  readonly uneven: number
  readonly unevenMost: number
}

const sorted = (all: ReadonlyArray<number>) => all.toSorted((one, other) => one - other)
export const share = (all: ReadonlyArray<number>, of: number) => sorted(all)[Math.min(all.length - 1, Math.ceil(all.length * of) - 1)] ?? 0

/** One wheel event of a trackpad: when the pad felt it, when the app hears it, and how far the content goes for it. */
export interface Delta {
  readonly felt: number
  readonly heard: number
  readonly by: number
}

/** A flick: what a hand does on a trackpad, and where the content should be at each moment for it. */
export interface Flick {
  readonly deltas: ReadonlyArray<Delta>
  readonly stands: (at: number) => number
  /** Once it is under way and until it creeps, in ms: what is judged. */
  readonly judged: readonly [number, number]
}

/** The same in every run: a small generator of numbers from 0 to 1. */
const numbers = (seed: number) => () => {
  seed = (seed + 0x6d2b79f5) | 0
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296
}

/**
 * The fingers are on the pad for `HELD` ms, quickening to `speed` px a second, and let go: the content runs on, slowing by
 * the same share in each ms, as a Mac's does (`EASES`). The pad says where the fingers are each `every` ms and what is run on
 * after at the same beat, neither in step with any display; each is felt up to `shakes` ms off its beat, and heard 1 to
 * 1 + `shakes` ms after that.
 *
 * The pad's beat is what is taken for one here, not one measured on a Mac: what a person's own says is in the diagnostics.
 */
export const flick = ({ speed = 2400, every = 8, shakes = 1.5, seed = 7 } = {}): Flick => {
  const HELD = 240
  const EASES = 325
  const LASTS = 1500
  const reached = (speed / 1000) * (HELD / 2)
  const stands = (at: number) => {
    if (at <= 0) return 0
    // Quickens evenly, to its speed as it is let go.
    if (at <= HELD) return ((speed / 1000) * at * at) / (2 * HELD)
    return reached + (speed / 1000) * EASES * (1 - Math.exp(-(Math.min(at, LASTS) - HELD) / EASES))
  }
  const next = numbers(seed)
  const deltas: Delta[] = []
  let was = 0
  let last = 0
  for (let n = 1; n * every <= LASTS; n++) {
    const felt = n * every + (next() * 2 - 1) * shakes
    const heard = Math.max(last, felt + 1 + next() * shakes)
    // A pad says whole tenths of a pixel; what is left over goes with the next.
    const by = Math.round((stands(felt) - was) * 10) / 10
    was += by
    last = heard
    deltas.push({ felt, heard, by })
  }
  return { deltas, stands, judged: [60, 1100] }
}

/** Where `should` has it `lag` before each frame, against where the frame has it: how far off, and by how much each step. */
const against = (frames: ReadonlyArray<Shown>, should: (at: number) => number, lag: number) => {
  const off = frames.map(({ at, stands }) => stands - should(at - lag))
  return { off, uneven: off.slice(1).map((one, i) => Math.abs(one - (off[i] ?? 0))) }
}

/** The display's frames of `every` ms that went by with no new one between the first and the last. */
const missedIn = (frames: ReadonlyArray<Shown>, every: number) =>
  frames.slice(1).reduce((sum, { at }, i) => sum + Math.max(0, Math.round((at - (frames[i]?.at ?? at)) / every) - 1), 0)

const told = (frames: ReadonlyArray<Shown>, every: number, lag: number, { off, uneven }: ReturnType<typeof against>): Judder => {
  const far = off.map(Math.abs)
  return {
    frames: frames.length,
    missed: missedIn(frames, every),
    lag,
    off: share(far, 0.95),
    offMost: Math.max(0, ...far),
    uneven: share(uneven, 0.95),
    unevenMost: Math.max(0, ...uneven),
  }
}

/** `frames` while what is scrolled is short of `end`, in px. */
export const shownTo = (frames: ReadonlyArray<Shown>, end: number) => {
  const there = frames.findIndex(({ stands }) => stands > end - 1)
  return there === -1 ? frames : frames.slice(0, there)
}

/** What is scrolled, in px: each frame against where `flick` has it, at the lag that puts them nearest. */
export const scrolledUnevenly = (all: ReadonlyArray<Shown>, { stands, judged: [from, to] }: Flick, every: number): Judder => {
  const frames = all.filter(({ at }) => at >= from && at <= to)
  let best = { lag: 0, square: Number.POSITIVE_INFINITY }
  for (let lag = -10; lag <= 120; lag += 0.25) {
    const square = against(frames, stands, lag).off.reduce((sum, one) => sum + one * one, 0)
    if (square < best.square) best = { lag, square }
  }
  return told(frames, every, best.lag, against(frames, stands, best.lag))
}

/**
 * A motion, in ms of its own time: how far from the moment a frame is seen at the time is that it was drawn for. The same in
 * every frame is lag, and its middle is taken for it. A step's unevenness is how much more or less of the motion went by in
 * it than of time.
 */
export const movedUnevenly = (frames: ReadonlyArray<Shown>, every: number): Judder => {
  const lag = share(
    frames.map(({ at, stands }) => at - stands),
    0.5,
  )
  return told(
    frames,
    every,
    lag,
    against(frames, (at) => at, lag),
  )
}
