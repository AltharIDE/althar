import { randomBytes } from 'node:crypto'
import { mkdirSync, readFileSync, renameSync, unlinkSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

/*
 * What Althar keeps of its own beside the person's agents, `mcp-sync.json` and `skill-sync.json`: what it wrote in the
 * person's files is known only from there, so one that can't be read is never taken for an empty one, which would be
 * written over it.
 */

/** One of its files: undefined only where there is none. One there that can't be read is an error that says so. */
export const readKept = (folder: string, name: string): Readonly<Record<string, unknown>> | undefined => {
  const path = join(folder, name)
  let read: unknown
  try {
    read = JSON.parse(readFileSync(path, 'utf8'))
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'ENOENT') return undefined
  }
  if (typeof read !== 'object' || read === null || Array.isArray(read))
    throw new Error(`Althar can’t read what it keeps in ${path}, so it changes nothing in your agents until it can.`)
  return read as Readonly<Record<string, unknown>>
}

/** Writes one of its files whole or not at all: beside it first, then in its place. Only the person reads it, as it may hold what they wrote out there. */
export const writeKept = (folder: string, name: string, kept: object) => {
  mkdirSync(folder, { recursive: true })
  const next = join(folder, `${name}.${randomBytes(6).toString('hex')}.tmp`)
  try {
    writeFileSync(next, `${JSON.stringify(kept, null, 2)}\n`, { mode: 0o600, flush: true })
    renameSync(next, join(folder, name))
  } catch (error) {
    try {
      unlinkSync(next)
    } catch {
      // Never written, or gone already.
    }
    throw error
  }
}
