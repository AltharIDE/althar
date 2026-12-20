import type { ChangedFile, DiffLine as ApiDiffLine } from '@althar/contracts'
import { DiffLineKind } from '@althar/ui/foundations'
import type { DiffLine } from '@althar/ui/thread'

import raw from './change.diff?raw'

/*
 * The lab's made-up change: "Watch pull request checks once per host", a
 * task on althar with its pull request open, written as a unified diff
 * (change.diff) and read here into files and hunks. Each hunk is a run of
 * lines under one `@@` header, named `path#n`; the directions put hunks, not
 * whole files, in their order.
 */

export interface Hunk {
  readonly id: string
  readonly path: string
  /** The lines as the kit's Diff draws them, the header first. */
  readonly lines: ReadonlyArray<DiffLine>
  readonly add: number
  readonly del: number
  /** The first and last line of the file as it is now that the hunk shows. */
  readonly from: number
  readonly to: number
}

export interface LabFile {
  readonly path: string
  readonly status: ChangedFile['status']
  readonly add: number
  readonly del: number
  readonly hunks: ReadonlyArray<Hunk>
  /** Made by a tool: listed last, its diff folded. */
  readonly generated: boolean
  readonly test: boolean
}

const header = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/

const parse = (text: string): ReadonlyArray<LabFile> =>
  text
    .split(/^diff --git /m)
    .filter((part) => part.trim() !== '')
    .map((part) => {
      const rows = part.split('\n')
      const path = (rows.find((row) => row.startsWith('+++ ')) ?? rows[0] ?? '').replace(/^\+\+\+ (b\/)?/, '').trim()
      const status: ChangedFile['status'] = rows.some((row) => row.startsWith('new file mode'))
        ? 'added'
        : rows.some((row) => row.startsWith('deleted file mode'))
          ? 'deleted'
          : 'modified'
      const hunks: Hunk[] = []
      let lines: DiffLine[] = []
      let old = 0
      let now = 0
      let first = 0
      const close = () => {
        if (lines.length === 0) return
        const add = lines.filter((line) => line.kind === DiffLineKind.Added).length
        const del = lines.filter((line) => line.kind === DiffLineKind.Removed).length
        hunks.push({ id: `${path}#${hunks.length}`, path, lines, add, del, from: first, to: Math.max(first, now - 1) })
        lines = []
      }
      let inHunk = false
      for (const row of rows) {
        const found = header.exec(row)
        if (found !== null) {
          close()
          old = Number(found[1])
          now = Number(found[2])
          if (old === 0) old = 1
          first = now
          inHunk = true
          lines.push({ kind: DiffLineKind.Hunk, text: row })
          continue
        }
        if (!inHunk || row.startsWith('\\')) continue
        if (row.startsWith('+')) lines.push({ kind: DiffLineKind.Added, new: now++, text: row.slice(1) })
        else if (row.startsWith('-')) lines.push({ kind: DiffLineKind.Removed, old: old++, text: row.slice(1) })
        else lines.push({ kind: DiffLineKind.Context, old: old++, new: now++, text: row.slice(1) })
      }
      // The split leaves a blank row at the end of each file's part: not a line of it.
      while (lines.length > 0) {
        const last = lines.at(-1)
        if (last?.kind === DiffLineKind.Context && last.text === '') lines.pop()
        else break
      }
      close()
      return {
        path,
        status,
        add: hunks.reduce((sum, hunk) => sum + hunk.add, 0),
        del: hunks.reduce((sum, hunk) => sum + hunk.del, 0),
        hunks,
        generated: path.endsWith('api.schema.json') || path.endsWith('schema.sql') || path.endsWith('measures.json'),
        test: path.includes('/tests/'),
      }
    })

export const FILES: ReadonlyArray<LabFile> = parse(raw)

export const fileOf = (path: string): LabFile | undefined => FILES.find((file) => file.path === path)

const HUNKS = new Map(FILES.flatMap((file) => file.hunks.map((hunk) => [hunk.id, hunk] as const)))

export const hunkOf = (id: string): Hunk => {
  const hunk = HUNKS.get(id)
  if (hunk === undefined) throw new Error(`review lab: no hunk ${id}`)
  return hunk
}

/** Every hunk of a file, by its path. */
export const hunksOf = (path: string): ReadonlyArray<string> => fileOf(path)?.hunks.map((hunk) => hunk.id) ?? []

export const TOTAL = {
  files: FILES.length,
  add: FILES.reduce((sum, file) => sum + file.add, 0),
  del: FILES.reduce((sum, file) => sum + file.del, 0),
}

/** The files as the task's snapshot lists them. */
export const changedFiles: ReadonlyArray<ChangedFile> = FILES.map((file) => ({
  path: file.path,
  from: null,
  status: file.status,
  add: file.add,
  del: file.del,
  binary: false,
  uncommitted: false,
}))

const API_KINDS = {
  [DiffLineKind.Hunk]: 'hunk',
  [DiffLineKind.Context]: 'context',
  [DiffLineKind.Added]: 'added',
  [DiffLineKind.Removed]: 'removed',
} as const

/** A file's diff as the runtime's GetFileDiff gives it, for today's change view. */
export const fileDiff = (path: string) => {
  const file = fileOf(path)
  const lines = (file?.hunks ?? []).flatMap((hunk) => hunk.lines)
  return {
    file: changedFiles.find((one) => one.path === path) ?? {
      path,
      from: null,
      status: 'modified' as const,
      add: 0,
      del: 0,
      binary: false,
      uncommitted: false,
    },
    lines: lines.map((line) => ({ ...line, kind: API_KINDS[line.kind] }) as ApiDiffLine),
    truncated: false,
  }
}
