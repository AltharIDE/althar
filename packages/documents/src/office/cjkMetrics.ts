/*
 * The widths of Chinese, Japanese and Korean text, without a font for it. A real one is tens of megabytes, and the
 * system has one of its own; but the engines measure lines with the faces they are handed alone, and text they have no
 * face for gets the width of a missing glyph, so it wraps and lines up wrong. These characters are all one em wide and
 * their halfwidth forms half of one, so a face that says only that, with nothing drawn in it, is under a kilobyte: the
 * engines lay lines out by it, and the canvas paints the words with the system's own font.
 */

/** The characters it covers: first, last, and which of its glyphs they get. */
const FULL = 1
const HALF = 2
const RANGES: ReadonlyArray<readonly [number, number, number]> = [
  [0x2e80, 0xa4cf, FULL],
  [0xa960, 0xa97f, FULL],
  [0xac00, 0xd7a3, FULL],
  [0xf900, 0xfaff, FULL],
  [0xfe30, 0xfe4f, FULL],
  [0xff01, 0xff60, FULL],
  [0xff61, 0xffdc, HALF],
  [0xffe0, 0xffe6, FULL],
  [0x20000, 0x3fffd, FULL],
]

const EM = 1000
const ASCENT = 900
const DESCENT = 260

type Field = readonly [bytes: 1 | 2 | 4, value: number]
const u16 = (...values: ReadonlyArray<number>): ReadonlyArray<Field> => values.map((value) => [2, value & 0xffff])
const u32 = (...values: ReadonlyArray<number>): ReadonlyArray<Field> => values.map((value) => [4, value >>> 0])

const written = (fields: ReadonlyArray<Field>): Uint8Array => {
  const view = new DataView(new ArrayBuffer(fields.reduce((length, [bytes]) => length + bytes, 0)))
  let at = 0
  for (const [bytes, value] of fields) {
    if (bytes === 4) view.setUint32(at, value)
    else if (bytes === 2) view.setUint16(at, value)
    else view.setUint8(at, value)
    at += bytes
  }
  return new Uint8Array(view.buffer)
}

const tables = (): ReadonlyArray<readonly [string, Uint8Array]> => {
  const codes = [...u16(13, 0), ...u32(16 + 12 * RANGES.length, 0, RANGES.length), ...RANGES.flatMap((range) => u32(...range))]
  return [
    [
      'OS/2',
      written([
        ...u16(4, EM, 400, 5, 0, ...Array<number>(10).fill(0)),
        ...u16(0, 0, 0, 0, 0),
        ...u32(0, 0, 0, 0),
        ...u32(0),
        ...u16(0x40, 0x2e80, 0xffff, ASCENT, -DESCENT, 0, ASCENT, DESCENT),
        ...u32(0, 0),
        ...u16(500, 700, 0, 0x20, 1),
      ]),
    ],
    ['cmap', written([...u16(0, 1, 3, 10), ...u32(12), ...codes])],
    ['glyf', written(u32(0))],
    [
      'head',
      written([...u32(0x00010000, 0x00010000, 0, 0x5f0f3cf5), ...u16(0, EM), ...u32(0, 0, 0, 0), ...u16(0, 0, 0, 0, 0, 8, 2, 0, 0)]),
    ],
    ['hhea', written([...u32(0x00010000), ...u16(ASCENT, -DESCENT, 0, EM, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 3)])],
    ['hmtx', written(u16(EM / 2, 0, EM, 0, EM / 2, 0))],
    ['loca', written(u16(0, 0, 0, 0))],
    ['maxp', written([...u32(0x00010000), ...u16(3, ...Array<number>(13).fill(0))])],
    ['post', written([...u32(0x00030000, 0), ...u16(0, 0), ...u32(0, 0, 0, 0, 0)])],
  ]
}

const sumOf = (bytes: Uint8Array): number => {
  let sum = 0
  for (let at = 0; at < bytes.length; at += 4)
    sum = (sum + (((bytes[at] ?? 0) << 24) | ((bytes[at + 1] ?? 0) << 16) | ((bytes[at + 2] ?? 0) << 8) | (bytes[at + 3] ?? 0))) >>> 0
  return sum
}

const build = (): Uint8Array<ArrayBuffer> => {
  const all = tables()
  let at = 12 + 16 * all.length
  const directory: Array<Field> = [...u32(0x00010000), ...u16(all.length, 128, 3, 16 * all.length - 128)]
  const placed = all.map(([name, bytes]) => {
    const start = at
    directory.push(...[...name].map((letter): Field => [1, letter.charCodeAt(0)]), ...u32(sumOf(bytes), start, bytes.length))
    at += Math.ceil(bytes.length / 4) * 4
    return { bytes, start }
  })
  const font = new Uint8Array(at)
  font.set(written(directory))
  for (const { bytes, start } of placed) font.set(bytes, start)
  return font
}

const kept: { font: Uint8Array<ArrayBuffer> | undefined } = { font: undefined }

/** The face, as a font file's bytes: a copy each time, since an engine may take what it is given. */
export const cjkMetrics = (): ArrayBuffer => {
  kept.font ??= build()
  return kept.font.slice().buffer
}

/** Whether these bytes are that face, which has nothing to draw. */
export const isCjkMetrics = (bytes: ArrayBufferView | ArrayBuffer): boolean => {
  kept.font ??= build()
  return bytes.byteLength === kept.font.byteLength
}

/** What the canvas draws such text with: the system's own face, by the full names it has on each. */
export const SYSTEM_CJK = [
  'PingFangSC-Regular',
  'HiraginoSans-W3',
  'AppleSDGothicNeo-Regular',
  'Microsoft YaHei',
  'Yu Gothic Regular',
  'Malgun Gothic',
  'Noto Sans CJK SC',
  'Noto Sans SC Regular',
  'WenQuanYi Micro Hei',
]
  .map((name) => `local("${name}")`)
  .join(', ')
