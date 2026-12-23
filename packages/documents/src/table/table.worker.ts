import { markOf, rowsIn, separatorOf } from '@althar/contracts/delimited'

import { DocumentError } from '../worker/failure'
import { serveWorker, type Method } from '../worker/rpc'

export type TableMethods = {
  /** Reads a file's head and counts its rows. */
  readonly open: Method<
    { readonly bytes: ArrayBuffer; readonly name: string },
    { readonly head: ReadonlyArray<string>; readonly total: number }
  >
  /** The next so many rows, or fewer where it ends. */
  readonly next: Method<{ readonly most: number }, ReadonlyArray<ReadonlyArray<string>>>
}

let bytes = new Uint8Array()
let separator = 0
let used = 0

serveWorker<TableMethods>({
  open: (input) => {
    bytes = new Uint8Array(input.bytes)
    separator = separatorOf(input.name) ?? 0x2c
    const counted = rowsIn(bytes.subarray(markOf(bytes)), 1, separator, Number.POSITIVE_INFINITY, true, false)
    if (counted.broken !== null) throw new DocumentError('damaged', `Line ${counted.broken}`)
    const head = rowsIn(bytes.subarray(markOf(bytes)), 1, separator, 1, true)
    used = markOf(bytes) + head.used
    return { head: head.rows[0] ?? [], total: Math.max(0, counted.count - 1) }
  },
  next: ({ most }) => {
    const read = rowsIn(bytes.subarray(used), 1, separator, most, true)
    used += read.used
    return read.rows
  },
})
