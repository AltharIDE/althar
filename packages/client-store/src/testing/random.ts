/*
 * Random numbers from a seed, the same every run (mulberry32): a test that picks at random picks the same each time it
 * runs with a seed, and says the seed where it fails.
 */
export const seeded = (seed: number) => {
  let state = seed >>> 0
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0
    let t = state
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296
  }
  return {
    /** A number from 0 up to 1. */
    next,
    /** A whole number from 0 up to `below`. */
    below: (below: number) => Math.floor(next() * below),
    /** One of them; undefined for none. */
    pick: <A>(among: ReadonlyArray<A>): A | undefined => among[Math.floor(next() * among.length)],
    /** True this part of the time. */
    chance: (part: number) => next() < part,
    /** Them in an order of its own. */
    shuffle: <A>(among: ReadonlyArray<A>): ReadonlyArray<A> => {
      const order = [...among]
      for (let index = order.length - 1; index > 0; index -= 1) {
        const other = Math.floor(next() * (index + 1))
        ;[order[index], order[other]] = [order[other] as A, order[index] as A]
      }
      return order
    },
  }
}

export type Random = ReturnType<typeof seeded>
