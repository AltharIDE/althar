/** The longest run of one list in the other, by `key`: the places of each pair in both. */
const alike = <T>(one: ReadonlyArray<T>, two: ReadonlyArray<T>, key: (value: T) => string): ReadonlyArray<readonly [number, number]> => {
  const [a, b] = [one.map(key), two.map(key)]
  const wide = b.length + 1
  const long = new Uint16Array((a.length + 1) * wide)
  for (let i = a.length - 1; i >= 0; i -= 1)
    for (let j = b.length - 1; j >= 0; j -= 1)
      long[i * wide + j] = a[i] === b[j] ? long[(i + 1) * wide + j + 1]! + 1 : Math.max(long[(i + 1) * wide + j]!, long[i * wide + j + 1]!)
  const pairs: Array<readonly [number, number]> = []
  for (let [i, j] = [0, 0]; i < a.length && j < b.length;)
    if (a[i] === b[j]) pairs.push([i++, j++])
    else if (long[(i + 1) * wide + j]! >= long[i * wide + j + 1]!) i += 1
    else j += 1
  return pairs
}

/** What both lists have, in order, by `key`. */
export const paired = <T>(one: ReadonlyArray<T>, two: ReadonlyArray<T>, key: (value: T) => string): ReadonlyArray<readonly [T, T]> =>
  alike(one, two, key).map(([i, j]) => [one[i]!, two[j]!] as const)

/** The lines one has where the other has others, side by side: `''` where one has none. */
export const changes = (one: ReadonlyArray<string>, two: ReadonlyArray<string>): ReadonlyArray<readonly [string, string]> => {
  const out: Array<readonly [string, string]> = []
  let [i, j] = [0, 0]
  for (const [k, l] of [...alike(one, two, (line) => line), [one.length, two.length] as const]) {
    for (let at = 0; at < Math.max(k - i, l - j); at += 1) out.push([i + at < k ? one[i + at]! : '', j + at < l ? two[j + at]! : ''])
    ;[i, j] = [k + 1, l + 1]
  }
  return out
}

/** The changes that are only a line read in another place, by the line, and what is left of the rest without them. */
export const movedApart = (all: ReadonlyArray<readonly [string, string]>) => {
  const native = all.flatMap(([, line]) => (line === '' ? [] : [line]))
  const moved: string[] = []
  for (const [line] of all) {
    const at = line === '' ? -1 : native.indexOf(line)
    if (at < 0) continue
    native.splice(at, 1)
    moved.push(line)
  }
  const gone = (left: string[], line: string) => {
    const at = left.indexOf(line)
    if (at < 0) return line
    left.splice(at, 1)
    return ''
  }
  const [there, here] = [[...moved], [...moved]]
  const rest = all
    .map(([electron, line]) => [electron === '' ? '' : gone(there, electron), line === '' ? '' : gone(here, line)] as const)
    .filter(([electron, line]) => electron !== '' || line !== '')
  return { moved, rest }
}
