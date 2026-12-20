/*
 * CSV and TSV as RFC 4180 reads them, from their bytes, a row at a time: so
 * a long file is read a piece at a time, and a page of it never waits for
 * the rest. A cell in quotes holds separators, line ends and doubled quotes;
 * a quote inside a cell that isn't quoted is a character like any other, as
 * spreadsheets read it. A row ends at LF, CRLF or a CR alone, and a blank
 * line is no row. What can't be a table stops it, at the line the row that
 * breaks it starts on: a quote never closed, more after a closing quote than
 * a separator or a line's end, or a NUL, which text never holds. Every byte
 * that means something here is ASCII, which no byte of a longer UTF-8
 * character is, so the bytes are read as they are and only a cell's own are
 * decoded.
 */

const QUOTE = 0x22
const CR = 0x0d
const LF = 0x0a
const NUL = 0x00

const COMMA = 0x2c
const TAB = 0x09

/** The separator a file's name says: a comma for .csv, a tab for .tsv; null for any other. */
export const separatorOf = (path: string): number | null => {
  const extension = /\.([a-z]+)$/i.exec(path)?.[1]?.toLowerCase()
  return extension === 'csv' ? COMMA : extension === 'tsv' ? TAB : null
}

/** How many bytes a byte order mark takes at the start of `bytes`: 3 where there is one, else none. */
export const markOf = (bytes: Uint8Array) => (bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf ? 3 : 0)

/** The rows read from a run of bytes, and where they stopped. */
export interface Rows {
  /** The rows read whole, each its cells; none where only counted. */
  readonly rows: Array<ReadonlyArray<string>>
  /** How many were read whole. */
  readonly count: number
  /** The bytes they took, blank lines after them too: where the next row starts. */
  readonly used: number
  /** The line the next row starts on. */
  readonly line: number
  /** Where it stopped being a table: the line the row that broke it starts on; null where nothing did. */
  readonly broken: number | null
}

const decoder = new TextDecoder()

/** The most of a cell kept, in characters: a table shows no more of one, and its source has it whole. */
export const CELL_KEPT = 4096

/** As many bytes as a cell kept can take: a character takes at most four, and a doubled quote two. */
const CELL_BYTES = CELL_KEPT * 4

/**
 * A cell's text: a quoted one without its quotes, its doubled quotes made one; one longer than CELL_KEPT cut short
 * with …, decoded no further than that, so a cell of megabytes is never read whole into a row.
 */
const cellOf = (bytes: Uint8Array, from: number, to: number, quoted: boolean, doubled: boolean) => {
  const read = decoder.decode(bytes.subarray(from, Math.min(to, from + CELL_BYTES)))
  const text = quoted && doubled ? read.replaceAll('""', '"') : read
  if (text.length <= CELL_KEPT) return text
  // Never half of a character two units long.
  const unit = text.charCodeAt(CELL_KEPT - 1)
  return `${text.slice(0, unit >= 0xd800 && unit <= 0xdbff ? CELL_KEPT - 1 : CELL_KEPT)}…`
}

/** Where one row from `at` ends: past its line's end, with its cells and the line ends it took; or why it couldn't. */
type RowEnd =
  | { readonly kind: 'row'; readonly next: number; readonly lines: number; readonly cells: ReadonlyArray<string>; readonly blank: boolean }
  | { readonly kind: 'more' }
  | { readonly kind: 'broken' }

/**
 * One row from `at`. Where `last` is false more bytes follow, so a row the bytes end inside waits for them (`more`); where
 * it is true they are the file's last, and a row they end inside is its last row, or, inside a quote, where it breaks.
 */
const rowAt = (bytes: Uint8Array, at: number, separator: number, last: boolean, keep: boolean): RowEnd => {
  const cells: Array<string> = []
  const length = bytes.length
  let lines = 0
  let j = at
  for (;;) {
    // A cell from j.
    if (j < length && bytes[j] === QUOTE) {
      let k = j + 1
      let doubled = false
      for (;;) {
        if (k >= length) return last ? { kind: 'broken' } : { kind: 'more' }
        const byte = bytes[k]
        if (byte === QUOTE) {
          if (k + 1 >= length && !last) return { kind: 'more' }
          if (bytes[k + 1] !== QUOTE) break
          doubled = true
          k += 2
          continue
        }
        if (byte === NUL) return { kind: 'broken' }
        if (byte === LF || (byte === CR && bytes[k + 1] !== LF)) lines += 1
        k += 1
      }
      if (keep) cells.push(cellOf(bytes, j + 1, k, true, doubled))
      j = k + 1
      if (j >= length) return { kind: 'row', next: j, lines, cells, blank: false }
      const after = bytes[j]
      if (after === separator) {
        j += 1
        continue
      }
      if (after !== CR && after !== LF) return { kind: 'broken' }
    } else {
      let k = j
      while (k < length) {
        const byte = bytes[k]
        if (byte === separator || byte === CR || byte === LF) break
        if (byte === NUL) return { kind: 'broken' }
        k += 1
      }
      if (k >= length && !last) return { kind: 'more' }
      if (keep) cells.push(cellOf(bytes, j, k, false, false))
      j = k
      if (j >= length) return { kind: 'row', next: j, lines, cells, blank: false }
      if (bytes[j] === separator) {
        j += 1
        continue
      }
    }
    // The row's line ends at j: a CR alone, CRLF or LF. A CR the bytes end on may be half of a CRLF. A line with nothing on it is blank.
    const blank = j === at
    if (bytes[j] === CR) {
      if (j + 1 >= length && !last) return { kind: 'more' }
      j += bytes[j + 1] === LF ? 2 : 1
    } else j += 1
    return { kind: 'row', next: j, lines: lines + 1, cells, blank }
  }
}

/**
 * The rows in `bytes`, which start where a row does, on line `line`, at most `most` of them. Where `last` is false more
 * bytes follow, and a row they end inside is left for them; where it is true they are the file's last. With `keep`
 * false, rows are only counted.
 */
export const rowsIn = (bytes: Uint8Array, line: number, separator: number, most: number, last: boolean, keep = true): Rows => {
  const rows: Array<ReadonlyArray<string>> = []
  let count = 0
  let used = 0
  let on = line
  while (used < bytes.length && count < most) {
    const row = rowAt(bytes, used, separator, last, keep)
    if (row.kind === 'more') break
    if (row.kind === 'broken') return { rows, count, used, line: on, broken: on }
    used = row.next
    on += row.lines
    if (row.blank) continue
    count += 1
    if (keep) rows.push(row.cells)
  }
  // The blank lines after the last row read are no row of the next.
  while (used < bytes.length && (bytes[used] === LF || bytes[used] === CR)) {
    if (bytes[used] === CR && used + 1 >= bytes.length && !last) break
    on += bytes[used] === LF || bytes[used + 1] !== LF ? 1 : 0
    used += 1
  }
  return { rows, count, used, line: on, broken: null }
}
