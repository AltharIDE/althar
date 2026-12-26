/** Rule 6 of the comparison: how what moved on the web moves on native (README, "Passing"). */
import { type CaseNode, type Motion, type MotionKey, motionKey, type MotionValues } from './case'

const opacitySlack = 0.02
/** A motion value's tolerance is this share of its range over the web's samples… */
const motionShare = 0.01
/** …and never less than this: both sides round positions to 0.01 px, scale to 0.0001 and turns to 0.01°. */
const motionFloor = { px: 0.02, scale: 0.001, degrees: 0.1 }
/**
 * How far apart the sizes a moving thing settles at may be: two text engines add a line's advances up a few
 * hundredths of a pixel apart. How it gets to its size is still held to the values above.
 */
const motionRest = 0.25
/** Two colours are the same within this much on each 0–255 channel: each side rounds its own conversion to sRGB. */
const colourSlack = 1
/** Rounding: both sides write boxes to 0.01 px, so an edge on the limit may be over it by that. */
export const rounding = 0.005

export const named = (node: CaseNode) => `${node.role}${node.name ? ` "${node.name}"` : ''}`

const channels = (hex: string) => {
  const digits = hex.replace('#', '')
  const full = digits.length === 3 || digits.length === 4 ? digits.replace(/./g, '$&$&') : digits
  const values = (full.match(/../g) ?? []).map((pair) => Number.parseInt(pair, 16))
  return [values[0] ?? 0, values[1] ?? 0, values[2] ?? 0, values[3] ?? 255]
}
export const sameColour = (one: string, two: string) => {
  const a = channels(one)
  const b = channels(two)
  return a.every((value, at) => Math.abs(value - (b[at] ?? 0)) <= colourSlack)
}

/** A motion value: how it is read off an entry, and the least tolerance it has, however small its range. */
const motionValues: readonly { name: string; read: (entry: MotionValues) => number | undefined; floor: number }[] = [
  { name: 'dx', read: (entry) => entry.dx, floor: motionFloor.px },
  { name: 'dy', read: (entry) => entry.dy, floor: motionFloor.px },
  { name: 'scale', read: (entry) => entry.scale, floor: motionFloor.scale },
  { name: 'width', read: (entry) => entry.box?.width, floor: motionFloor.px },
  { name: 'height', read: (entry) => entry.box?.height, floor: motionFloor.px },
  { name: 'rotate', read: (entry) => entry.rotate, floor: motionFloor.degrees },
]

/** A part's name without its number among those of the name (`line span#4`). */
const nameOf = (part: string) => part.replace(/#\d+$/, '')
/** Its number: the first has none. */
const numberOf = (part: string) => Number(/#(\d+)$/.exec(part)?.[1] ?? 1)

/**
 * Native's motion with its parts of one name numbered as the web's are. Parts are numbered as they are first drawn,
 * which a frame's difference in when one comes changes for all after it: so those at rest (drawn in the last sample)
 * are paired by where they rest, the nearest two first, and those gone by then in their order. Where the two sides have
 * another number of a name at rest, that is a difference, and what is left has no pair.
 */
const numberedAsWeb = (web: Motion, native: Motion): { native: Motion; differences: string[] } => {
  const differences: string[] = []
  const named = (motion: Motion) => {
    const all = new Map<string, Map<string, MotionValues>>()
    motion.samples.forEach((sample, at) => {
      for (const entry of sample.nodes) {
        if (entry.part === undefined || entry.index !== undefined) continue
        const group = all.get(nameOf(entry.part)) ?? new Map<string, MotionValues>()
        all.set(nameOf(entry.part), group.set(entry.part, entry))
      }
      if (at < motion.samples.length - 1) return
      const here = new Set(sample.nodes.map((entry) => entry.part))
      for (const group of all.values()) for (const part of group.keys()) if (here.has(part)) resting.add(`${ids.get(motion)} ${part}`)
    })
    return all
  }
  const ids = new Map([
    [web, 'web'],
    [native, 'native'],
  ])
  const resting = new Set<string>()
  const ours = named(web)
  const theirs = named(native)
  const renamed = new Map<string, string>()
  for (const [name, webGroup] of ours) {
    const nativeGroup = theirs.get(name)
    if (!nativeGroup || (webGroup.size < 2 && nativeGroup.size < 2)) continue
    const split = (group: ReadonlyMap<string, MotionValues>, side: string) => {
      const parts = [...group.keys()]
      const rests = (part: string) => resting.has(`${side} ${part}`)
      return { rest: parts.filter(rests), gone: parts.filter((part) => !rests(part)) }
    }
    const one = split(webGroup, 'web')
    const two = split(nativeGroup, 'native')
    // Some say no box (what a script turns): those go by their numbers alone.
    if ([...one.rest.map((part) => webGroup.get(part)), ...two.rest.map((part) => nativeGroup.get(part))].some((part) => !part?.box))
      continue
    // Where as many rest on each side, by their places among themselves: all of them may stand off by as much (what only a
    // screen reader reads, in a view that scrolls).
    const middle = (parts: readonly string[], group: ReadonlyMap<string, MotionValues>, axis: 'x' | 'y') =>
      one.rest.length === two.rest.length && parts.length > 0
        ? parts.reduce((sum, part) => sum + group.get(part)!.box![axis], 0) / parts.length
        : 0
    const dx = middle(two.rest, nativeGroup, 'x') - middle(one.rest, webGroup, 'x')
    const dy = middle(two.rest, nativeGroup, 'y') - middle(one.rest, webGroup, 'y')
    const away = (a: string, b: string) => {
      const [x, y] = [webGroup.get(a)!.box!, nativeGroup.get(b)!.box!]
      return Math.hypot(x.x + dx - y.x, x.y + dy - y.y) + Math.abs(x.width - y.width) + Math.abs(x.height - y.height)
    }
    // Two in one place, to half a pixel (lines out of sight, not laid out), are told apart by their numbers.
    const pairs = one.rest
      .flatMap((a) => two.rest.map((b) => ({ a, b, away: Math.round(away(a, b) * 2), order: Math.abs(numberOf(a) - numberOf(b)) })))
      .toSorted((a, b) => a.away - b.away || a.order - b.order)
    const free = { web: new Set(one.rest), native: new Set(two.rest) }
    for (const { a, b } of pairs) {
      if (!free.web.has(a) || !free.native.has(b)) continue
      free.web.delete(a)
      free.native.delete(b)
      renamed.set(b, a)
    }
    two.gone.forEach((part, at) => renamed.set(part, one.gone[at] ?? `${part} (native’s)`))
    if (one.rest.length === two.rest.length) continue
    const alone = [...[...free.web].map((part) => `the web's "${part}"`), ...[...free.native].map((part) => `native's "${part}"`)]
    differences.push(`${one.rest.length} parts "${name}" rest on the web and ${two.rest.length} on native: ${alone.join(', ')} has no pair`)
    for (const part of free.native) renamed.set(part, `${part} (native’s)`)
  }
  const samples = native.samples.map((sample) => ({
    ...sample,
    nodes: sample.nodes.map((entry): typeof entry => {
      if (entry.part === undefined || entry.index !== undefined) return entry
      const { index: _, ...rest } = entry
      return { ...rest, part: renamed.get(entry.part) ?? entry.part }
    }),
  }))
  return { native: { ...native, samples }, differences }
}

/*
 * Rule 6: the same samples, and at each, the same things drawn with the same values: opacity within 0.02, each other
 * value within 1% of its range over the web's samples of that thing (with a floor for rounding; the size it settles
 * at may be 0.25 px off, and its way there is compared from it), and the same colours where both give them. A thing is a node by its index or a part by its name. Where the web passes the value
 * it settles at (a spring's overshoot, often under 1% of the range), native must pass it too, on the same side.
 * Where a thing is wholly transparent on both sides (its opacity is what it is painted at, all it is in counted), its
 * place there, `dx` and `dy`, isn't compared: nobody sees it. Seen on either side, it is. A part so transparent that
 * only one side draws in a sample isn't a difference there either, but at rest it is.
 */
export const compareMotion = (web: Motion | null, drawn: Motion | null, nodes: readonly CaseNode[]): string[] => {
  if (!web && !drawn) return []
  if (!web) return ["native has motion.json and the web hasn't"]
  if (!drawn) return ['motion.json is missing on native']
  const { native, differences } = numberedAsWeb(web, drawn)
  if (web.trigger !== native.trigger) differences.push(`the trigger is ${web.trigger} on the web and ${native.trigger} on native`)
  const label = (entry: MotionKey) => {
    if (entry.index === undefined) return `part "${entry.part}"`
    const node = nodes[entry.index]
    return node ? `${named(node)} [${entry.index}]` : `[${entry.index}]`
  }
  const ranges = new Map<string, number>()
  for (const { name, read } of motionValues) {
    const seen = new Map<string, number[]>()
    for (const sample of web.samples) {
      for (const entry of sample.nodes) {
        const value = read(entry)
        if (value !== undefined) seen.set(motionKey(entry), [...(seen.get(motionKey(entry)) ?? []), value])
      }
    }
    for (const [key, values] of seen) ranges.set(`${key} ${name}`, Math.max(...values) - Math.min(...values))
  }
  const value = (number: number) => `${Math.round(number * 1000) / 1000}`
  // Each thing's values where it starts and where it settles: its first and last samples, on each side.
  const ends = (motion: Motion) => {
    const found = new Map<string, { first: number; last: number }>()
    for (const sample of motion.samples) {
      for (const entry of sample.nodes) {
        for (const { name, read } of motionValues) {
          const one = read(entry)
          if (one === undefined || name === 'rotate') continue
          const key = `${motionKey(entry)} ${name}`
          found.set(key, { first: found.get(key)?.first ?? one, last: one })
        }
      }
    }
    return found
  }
  const webEnds = ends(web)
  const nativeEnds = ends(native)
  // Drawn on one side alone, a part nobody sees yet, or any more, is no difference; but at rest it is.
  const rest = web.samples.at(-1)
  for (const sample of web.samples) {
    const unseenAlone = (entry: MotionValues) => entry.opacity === 0 && sample !== rest
    const other = native.samples.find((one) => one.t === sample.t)
    if (!other) {
      differences.push(`native has no sample at ${sample.t} ms`)
      continue
    }
    const theirs = new Map(other.nodes.map((entry) => [motionKey(entry), entry]))
    for (const entry of sample.nodes) {
      const key = motionKey(entry)
      const twin = theirs.get(key)
      theirs.delete(key)
      if (!twin) {
        if (unseenAlone(entry) && entry.part !== undefined) continue
        differences.push(`at ${sample.t} ms, ${label(entry)} is drawn on the web and not on native`)
        continue
      }
      const off: string[] = []
      const unseen = entry.opacity === 0 && twin.opacity === 0
      if (Math.abs(entry.opacity - twin.opacity) > opacitySlack + rounding / 10) {
        off.push(`opacity ${value(entry.opacity)} → ${value(twin.opacity)} (±${opacitySlack})`)
      }
      for (const { name, read, floor } of motionValues) {
        const one = read(entry)
        const two = read(twin)
        if (one === undefined || two === undefined) continue
        if (unseen && (name === 'dx' || name === 'dy')) continue
        const slack = Math.max(motionShare * (ranges.get(`${key} ${name}`) ?? 0), floor)
        const ours = webEnds.get(`${key} ${name}`)
        const theirs = nativeEnds.get(`${key} ${name}`)
        // A turn is the same a whole turn on: -179° and 181° are a degree from 180°.
        const apart = name === 'rotate' ? Math.abs(((one - two + 540) % 360) - 180) : Math.abs(one - two)
        const rests = ours && theirs && (name === 'width' || name === 'height') ? theirs.last - ours.last : 0
        const sameWay = Math.abs(rests) <= motionRest + rounding && Math.abs(two - one - rests) <= slack
        // Values the slack apart to the digit are within it: their difference carries a float's own error.
        if (apart > slack + 1e-9 && !sameWay) off.push(`${name} ${value(one)} → ${value(two)} (±${value(slack)})`)
        if (name === 'rotate' || !ours || !theirs || web.settled === false) continue
        const past = one - ours.last
        if ((ours.first - ours.last) * past < 0 && Math.abs(past) > floor) {
          const theirsPast = two - theirs.last
          if (!(theirsPast * past > 0 && Math.abs(theirsPast) > floor)) {
            off.push(`${name} passes where it settles by ${value(past)} on the web, and by ${value(theirsPast)} on native`)
          }
        }
      }
      for (const name of ['color', 'background'] as const) {
        const one = entry[name]
        const two = twin[name]
        if (one && two && !sameColour(one, two)) off.push(`${name} ${one} → ${two}`)
      }
      if (off.length > 0) differences.push(`at ${sample.t} ms, ${label(entry)}: ${off.join(', ')}`)
    }
    for (const entry of theirs.values()) {
      if (unseenAlone(entry) && entry.part !== undefined) continue
      differences.push(`at ${sample.t} ms, native draws ${label(entry)}, which the web doesn't`)
    }
  }
  const extra = native.samples.filter((sample) => !web.samples.some((one) => one.t === sample.t)).map((sample) => `${sample.t}`)
  if (extra.length > 0) differences.push(`native has samples the web hasn't, at ${extra.join(', ')} ms`)
  return differences
}
