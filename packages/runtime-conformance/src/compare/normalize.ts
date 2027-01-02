import type { Ran } from '../scenario/run'
import { ID } from '../scenario/tables'

/*
 * What a run made that is its own alone, made alike: its ids, named by the order they first come in, and its folder.
 * The clock stands still and the ids are seeded, so times are compared as they are, and durations are none; an id is
 * named all the same, as of two things made at once either may come first.
 */

const UUID = /\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b/g

/**
 * A place's checkpoint in a log, a folder's grant, a tool server's token, the folder what is sent with a message is copied
 * into: random by the store or the computer, not by the seed.
 */
const RANDOM = /\b([0-9a-f]{48}|[0-9a-f]{32}|[0-9a-f]{24}|(?<=\.althar\/attachments\/)[0-9a-f]{12})\b/g

/** A helper's step in its task's run, named by the end of the helper's id, which its row says whole. */
const HELPERS = /\bhelper:[0-9a-f]{12}\b/g

/** A drafted review's comment: the end of an id of its own, made as the drafts of two leads at work at once come. */
const COMMENT = /\bc[0-9a-f]{12}\b/g

/** A temporary folder's own ending (`mkdtemp`), and the port a server of Althar's was given. */
const TEMPORARY = /(<run>\/tmp\/[\w.-]*-)[A-Za-z0-9]{6}\b/g
/** The folder the harness's worker keeps its tasks' in, wherever this computer has its temporary ones. */
const WORKERS = /(?<=\/)(althar-worker-of-the-harness-)[A-Za-z0-9]{6}\b/g
/** A certificate, whose key was made as the run began. */
const CERTIFICATE = /-----BEGIN CERTIFICATE-----.*?-----END CERTIFICATE-----/gs
const PORT = /\b(127\.0\.0\.1|localhost|althar\.local):\d+/g
/** The port a worker's computer gave what a run serves there, as a run on the harness's worker says it, and its refusal: five digits, which none a scenario chooses has. */
const WORKERS_PORT = /(\bbox:|\bon port )\d{5}\b/g

/**
 * Whether a field says where something is in the workspace's order of changes: a cursor, the places its logs stand at, an
 * object's `at`. A task's card is worked out again once what moved it has gathered for a moment (the runtime's
 * cardWatcher.ts), so how many changes say `card`, and where among the others, is a matter of time, and with it every
 * place after. The changes themselves are compared object by object (`objectByObject`), the cards that moved apart from them.
 */
const isOrder = (field: string, value: unknown) =>
  field === 'cursor' || field === 'positions' || (field === 'at' && typeof value === 'number')

/** A change as the rules here read it: its log, what it is of, and the command it names, where it names one. */
export interface Changed {
  readonly log: unknown
  readonly kind: unknown
  readonly id: unknown
  readonly command: unknown
}

/**
 * Whether a change's cause is compared, asked with each window's changes, those between one settle and the next, in
 * turn. A change names the command it was made under only while that is still being answered (the ledger's
 * `ChangeCause`), so what the turn a command started writes names it or not by which comes first, the write or the
 * answer: from the window of a turn's first change on, the commands named in its log by then aren't compared. One given after is.
 */
export const causesTold = () => {
  const before = new Map<unknown, Set<unknown>>()
  const raced = new Set<unknown>()
  return (window: ReadonlyArray<Changed>): ((change: Changed) => boolean) => {
    for (const { log, command } of window)
      if (command !== null && command !== undefined) before.set(log, (before.get(log) ?? new Set()).add(command))
    for (const { log, kind } of window) if (kind === 'turn_delivery') for (const one of before.get(log) ?? []) raced.add(one)
    return ({ command }) => !raced.has(command)
  }
}

/**
 * A window's changes with each object's own in the order they were made, and the objects in the order of what theirs
 * say: what is at work at once, as a step's setup and its session, writes in no order, and what one thing went through is
 * compared all the same.
 */
export const objectByObject = <A>(
  window: ReadonlyArray<A>,
  of: (one: A) => Pick<Changed, 'kind' | 'id'>,
  said: (one: A) => string,
): ReadonlyArray<A> => {
  const objects = new Map<string, Array<A>>()
  for (const one of window) {
    const { kind, id } = of(one)
    const object = JSON.stringify([kind, id])
    objects.set(object, [...(objects.get(object) ?? []), one])
  }
  return [...objects.values()]
    .map((changes) => ({ changes, by: changes.map(said).join('\n') }))
    .toSorted((a, b) => (a.by < b.by ? -1 : a.by > b.by ? 1 : 0))
    .flatMap(({ changes }) => changes)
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
      .replace(COMMENT, (id) => name(id, 'comment'))
      .replace(HELPERS, 'helper:*')
      .replace(TEMPORARY, '$1*')
      .replace(WORKERS, '$1*')
      .replace(CERTIFICATE, '<certificate>')
      .replace(PORT, '$1:*')
      .replace(WORKERS_PORT, '$1*')
  }
  return { named: (text) => through(text, made), ordered: (text) => through(text, (_, kind) => `${kind}#`) }
}

/** What `GetLoad` says of the computer and of each piece of work on it that is the moment's: whose work it is stays. */
const LOAD = new Set(['cpu', 'memory', 'memoryUsed', 'swap', 'althar', 'history'])

/**
 * Whether a field of an answer isn't compared but for being there: its place in that order, how the computer's disk
 * stands, how much Althar's files take of it how hard it works, the port it gave what a run serves, or when a repository a call itself made or worked in was last worked on, which is the
 * disk's own time. One the scenario made is dated on the minute (`workedOn`, process/home.ts), and compared.
 */
export const isApart = (field: string, value: unknown, of: object) =>
  isOrder(field, value) ||
  isUnguessable(field, of) ||
  // A challenge's digest of its payload, which is beside it and compared: it may hold an id made in another order.
  (field === 'payloadDigest' && 'facts' in of) ||
  field === 'disk' ||
  // Which bytes a file a piece is read of has, told by where the disk has it and when it was written.
  (field === 'version' && 'bodyBase64' in of) ||
  // What a place takes differs by what each writes of its own: that it takes something, or nothing, is compared.
  (field === 'bytes' && 'approximate' in of && value !== 0) ||
  (field === 'port' && 'why' in of && of.why === 'preview_unreached') ||
  (LOAD.has(field) && ('memoryUsed' in of || 'processes' in of)) ||
  (field === 'worked' && Number(value) % 60_000 !== 0) ||
  isWorkers(field, of)

/**
 * What a pairing code made is random in: a bearer, its link and its hash. What it says is compared as a device reads it (devices.ts).
 */
const CODE = new Set(['code', 'link', 'tokenHash'])
/** What of an answer nobody could guess, a key made as the run began or a challenge's: only that it is there is compared. */
const isUnguessable = (field: string, of: object) =>
  (CODE.has(field) && 'tokenHash' in of && 'link' in of) || (field === 'nonce' && 'expiresAt' in of)

/** What a worker is signed with, a key made as the run began, and where this computer may be reached; and what its code says. */
const SIGNED = new Set(['authority', 'certificate', 'port', 'addresses'])
const isWorkers = (field: string, of: object) =>
  (SIGNED.has(field) && 'serverName' in of) ||
  (field === 'addresses' && 'enabled' in of) ||
  (field === 'code' && 'expiresAt' in of && 'id' in of)

type Fields = (value: object) => ReadonlyArray<[string, unknown]>

const said =
  (fields: Fields) =>
  (
    value: unknown,
    text: (text: string) => string,
    apart: (field: string, value: unknown, of: object) => boolean = () => false,
  ): unknown => {
    const each = (one: unknown): unknown => {
      if (typeof one === 'string') return text(one)
      if (one instanceof Uint8Array) return Buffer.from(one).toString('hex')
      if (Array.isArray(one)) return one.map(each)
      if (typeof one === 'object' && one !== null)
        return Object.fromEntries(
          fields(one).flatMap(([field, held]) =>
            held === undefined ? [] : [[text(field), held !== null && apart(field, held, one) ? `<${field}>` : each(held)]],
          ),
        )
      return one
    }
    return each(value)
  }

/**
 * A value as JSON has it, each text in it through `text`, its keys too; of a field `apart`, only that it holds something. Its
 * fields go in the order of their names, whichever order its runtime wrote them in, so the ids in it are named alike.
 */
export const alike = said((value) => Object.entries(value).toSorted(([a], [b]) => (a < b ? -1 : 1)))

/** As `alike`, of a table's row: its columns stay in their order, which the rows are put in order by. */
export const rowAlike = said(Object.entries)

/** A value with each object's fields by their names, so what is named in turn is named alike whichever order they came in. */
export const byName = (value: unknown): unknown =>
  Array.isArray(value)
    ? value.map(byName)
    : typeof value === 'object' && value !== null
      ? Object.fromEntries(
          Object.entries(value)
            .toSorted(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
            .map(([field, one]) => [field, byName(one)]),
        )
      : value

/**
 * A value as text to put it in order by: each object's fields by their names, as two runtimes may write the same one's in
 * another order, which says nothing. What is compared is the value itself.
 */
export const placed = (value: unknown): string =>
  JSON.stringify(value, (_, one: unknown) =>
    typeof one === 'object' && one !== null && !Array.isArray(one)
      ? Object.fromEntries(Object.entries(one).toSorted(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
      : one,
  )
