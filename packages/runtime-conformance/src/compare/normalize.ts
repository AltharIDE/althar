import type { Ran } from '../scenario/run'
import { ID } from '../scenario/tables'

/*
 * What a run made that is its own alone, made alike: its ids, named by the order they first come in, and its folder.
 * The clock stands still and the ids are seeded, so times are compared as they are, and durations are none; an id is
 * named all the same, as of two things made at once either may come first.
 */

const UUID = /\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b/g

/** A place's checkpoint in a log, a folder's grant, a tool server's token: random by the store or the computer, not by the seed. */
const RANDOM = /\b([0-9a-f]{48}|[0-9a-f]{32})\b/g

/** A temporary folder's own ending (`mkdtemp`), and the port a server of Althar's was given. */
const TEMPORARY = /(<run>\/tmp\/[\w.-]*-)[A-Za-z0-9]{6}\b/g
const PORT = /\b(127\.0\.0\.1|localhost):\d+/g

/**
 * Whether a field says where something is in the workspace's order of changes: a cursor, the places its logs stand at, an
 * object's `at`. A task's card is worked out again once what moved it has gathered for a moment (the runtime's
 * cardWatcher.ts), so how many changes say `card`, and where among the others, is a matter of time, and with it every
 * place after. The changes themselves are compared in each log's order, the cards that moved apart from them.
 */
const isOrder = (field: string, value: unknown) =>
  field === 'cursor' || field === 'positions' || (field === 'at' && typeof value === 'number')

/**
 * Whether a change's cause is compared, asked of each change in a log's order. A change names the command it was made
 * under only while that is still being answered (the ledger's `ChangeCause`), so what the turn a command started writes
 * names it or not by which comes first, the write or the answer: from a turn's first change on, the commands before it
 * aren't compared. One given after it is.
 */
export const causesTold = () => {
  const before = new Map<unknown, Set<unknown>>()
  const raced = new Set<unknown>()
  return (log: unknown, kind: unknown, command: unknown): boolean => {
    const commands = before.get(log) ?? new Set()
    before.set(log, commands)
    if (kind === 'turn_delivery') for (const one of commands) raced.add(one)
    if (command !== null && command !== undefined) commands.add(command)
    return !raced.has(command)
  }
}

export interface Naming {
  /** `text` with each id in it by its name, which it is given here where it has none. */
  readonly named: (text: string) => string
  /** As `named`, but an id with no name yet as its kind alone, naming none: what rows are put in order by before theirs are. */
  readonly ordered: (text: string) => string
}

export const naming = ({ root, known }: Pick<Ran, 'root' | 'known'>): Naming => {
  const names = new Map<string, string>()
  const counts = new Map<string, number>()
  const made = (id: string, kind: string) => {
    const count = (counts.get(kind) ?? 0) + 1
    counts.set(kind, count)
    names.set(id, `${kind}#${count}`)
    return `${kind}#${count}`
  }
  const through = (text: string, unnamed: (id: string, kind: string) => string) => {
    const name = (id: string, kind: string) => (known.has(id) ? id : (names.get(id) ?? unnamed(id, kind)))
    return text
      .replaceAll(root, '<run>')
      .replace(ID, (id, kind: string) => name(id, kind))
      .replace(UUID, (id) => name(id, 'uuid'))
      .replace(RANDOM, (id) => name(id, 'random'))
      .replace(TEMPORARY, '$1*')
      .replace(PORT, '$1:*')
  }
  return { named: (text) => through(text, made), ordered: (text) => through(text, (_, kind) => `${kind}#`) }
}

/** Whether a field of an answer isn't compared but for being there: its place in that order, or how the computer's disk stands. */
export const isApart = (field: string, value: unknown) => isOrder(field, value) || field === 'disk'

/** A value as JSON has it, each text in it through `text`, its keys too; of a field `apart`, only that it holds something. */
export const alike = (
  value: unknown,
  text: (text: string) => string,
  apart: (field: string, value: unknown) => boolean = () => false,
): unknown => {
  if (typeof value === 'string') return text(value)
  if (value instanceof Uint8Array) return Buffer.from(value).toString('hex')
  if (Array.isArray(value)) return value.map((one) => alike(one, text, apart))
  if (typeof value === 'object' && value !== null)
    return Object.fromEntries(
      Object.entries(value).flatMap(([field, one]) =>
        one === undefined ? [] : [[text(field), one !== null && apart(field, one) ? `<${field}>` : alike(one, text, apart)]],
      ),
    )
  return value
}
