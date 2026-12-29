import { realpath } from 'node:fs/promises'
import { isAbsolute, join, relative, resolve, sep } from 'node:path'

import type { FilePiece } from '@althar/contracts'
import { Clock, Effect } from 'effect'

import { DocumentRefused, NotFound } from '../../kit/errors/errors'
import { type Anchor, anchorOf, openBeneath } from '../../kit/files/openBeneath'
import { blobBase64, git } from '../../kit/git/git'

/*
 * A file's bytes as the window's viewer draws it (a PDF, a spreadsheet, a
 * video), a piece at a time, whatever it is: from a folder as it is now, a
 * piece read from the disk; or from git, as it was at a commit, which gives
 * a blob whole, so one is held while its pieces are asked for. A version
 * goes with each piece, so a file that changes between two is never drawn
 * as half of each. Only read; nothing is kept past the reading.
 */

/** Which piece is asked for: where it starts, how long it is, and which bytes the pieces before it were of. */
export interface PieceAsked {
  readonly offset: number
  readonly length: number
  readonly version?: string | undefined
}

/** The largest file read from git, which gives it whole: a code host takes none much larger but through Git LFS. */
export const BLOB_READ = 64 * 1024 * 1024

/** How much is held at once of files read whole, and how long after a piece was last asked for. */
const HELD_BYTES = 96 * 1024 * 1024
const HELD_FOR = 60_000

const gone = (path: string) => new NotFound({ kind: 'file', id: path })

const pieceOf = (bytes: Uint8Array, version: string, asked: PieceAsked): FilePiece => ({
  bytes: bytes.length,
  version,
  bodyBase64: Buffer.from(bytes.subarray(asked.offset, asked.offset + asked.length)).toString('base64'),
})

/**
 * Files read whole for their pieces, each held from its first piece to its last: let go as its last is given, a minute
 * after one was last asked for, or as others need the room, the one asked for longest ago first.
 */
export const heldFiles = () => {
  const held = new Map<string, { readonly version: string; readonly bytes: Uint8Array; readonly at: number }>()
  const makeRoom = (size: number, now: number) => {
    let total = size
    for (const one of held.values()) total += one.bytes.length
    for (const [key, one] of held) {
      if (total <= HELD_BYTES && now - one.at < HELD_FOR) break
      held.delete(key)
      total -= one.bytes.length
    }
  }
  return {
    size: () => held.size,
    /** A piece of the file `key` names: from what is held of the bytes `asked.version` names, else of those `read` reads now. */
    piece: <E, R>(
      key: string,
      asked: PieceAsked,
      read: Effect.Effect<{ readonly version: string; readonly bytes: Uint8Array }, E, R>,
    ): Effect.Effect<FilePiece, E, R> =>
      Effect.gen(function* () {
        const there = held.get(key)
        const file = there !== undefined && there.version === asked.version ? there : yield* read
        const now = yield* Clock.currentTimeMillis
        held.delete(key)
        makeRoom(file.bytes.length, now)
        if (asked.offset + asked.length < file.bytes.length) held.set(key, { version: file.version, bytes: file.bytes, at: now })
        return pieceOf(file.bytes, file.version, asked)
      }),
  }
}
export type HeldFiles = ReturnType<typeof heldFiles>

/** The folder of `folders` a file is in, and the way to it from there: the folders first, so each is the one allowed, whatever becomes of its place. */
const placed = async (path: string, folders: ReadonlyArray<string>) => {
  const anchors: Array<Anchor> = []
  for (const folder of folders) {
    const anchor = await anchorOf(folder)
    if (anchor !== null) anchors.push(anchor)
  }
  const real = await realpath(path)
  const anchor = anchors.find((one) => real.startsWith(`${one.path}${sep}`))
  return anchor === undefined ? null : { anchor, pieces: relative(anchor.path, real).split(sep) }
}

/**
 * A piece of a file on the disk inside one of `folders`, links followed, as it is now. Agents change those folders as it is
 * read, so the bytes are those of the file found there and of no other: one put in its way meanwhile gives nothing.
 */
export const diskPiece = (path: string, folders: ReadonlyArray<string>, asked: PieceAsked): Effect.Effect<FilePiece, NotFound> =>
  Effect.tryPromise({
    try: async () => {
      const place = await placed(path, folders)
      const file = place === null ? null : await openBeneath(place.anchor, place.pieces)
      if (file === null) throw new Error('No such file.')
      try {
        const info = await file.stat()
        const buffer = Buffer.alloc(Math.max(0, Math.min(asked.length, info.size - asked.offset)))
        let read = 0
        while (read < buffer.length) {
          const { bytesRead } = await file.read(buffer, read, buffer.length - read, asked.offset + read)
          if (bytesRead === 0) break
          read += bytesRead
        }
        return {
          bytes: info.size,
          version: `${info.ino}-${info.size}-${info.mtimeMs}`,
          bodyBase64: buffer.toString('base64', 0, read),
        }
      } finally {
        await file.close()
      }
    },
    catch: () => gone(path),
  })

/** What Git LFS commits in a file's place, naming the file it keeps apart. */
const LFS = /^version https:\/\/git-lfs\.github\.com\/spec\/v1\n(?:.*\n)*?oid sha256:([0-9a-f]{64})\n/

/** Where Git LFS keeps a file's bytes in a repository here, by its digest, whether or not they were fetched. */
const lfsPath = (root: string, digest: string) =>
  git(root, 'rev-parse', '--git-common-dir').pipe(
    Effect.map((common) => join(resolve(root, common), 'lfs', 'objects', digest.slice(0, 2), digest.slice(2, 4), digest)),
    Effect.orElseSucceed(() => null),
  )

/**
 * A piece of a file as a commit has it, in its repository at `root`: the blob's own bytes, or, of a file Git LFS keeps,
 * the file's, where they are on this computer. Nothing is fetched for it.
 */
export const blobPiece = (
  held: HeldFiles,
  root: string,
  commit: string,
  path: string,
  asked: PieceAsked,
): Effect.Effect<FilePiece, NotFound | DocumentRefused> =>
  Effect.gen(function* () {
    // A path in the commit's tree, from its top: none that climbs, or starts from the root.
    if (isAbsolute(path) || path.split('/').some((part) => part === '' || part === '.' || part === '..')) return yield* gone(path)
    const object = yield* git(root, 'rev-parse', '--verify', '--quiet', `${commit}:${path}`).pipe(Effect.mapError(() => gone(path)))
    const kind = yield* git(root, 'cat-file', '-t', object).pipe(Effect.orElseSucceed(() => ''))
    if (kind !== 'blob') return yield* gone(path)
    const size = Number(yield* git(root, 'cat-file', '-s', object).pipe(Effect.mapError(() => gone(path))))
    if (size > BLOB_READ) return yield* new DocumentRefused({ path, reason: 'too_large' })
    const read = blobBase64(root, object, BLOB_READ).pipe(
      Effect.mapBoth({
        onFailure: () => gone(path),
        onSuccess: (body) => ({ version: object, bytes: new Uint8Array(Buffer.from(body, 'base64')) }),
      }),
    )
    // Small enough to be what Git LFS leaves in a file's place.
    if (size < 1024) {
      const digest = LFS.exec(new TextDecoder().decode((yield* read).bytes))?.[1]
      const kept = digest === undefined ? null : yield* lfsPath(root, digest)
      if (kept !== null) return yield* diskPiece(kept, [resolve(kept, '..')], asked).pipe(Effect.mapError(() => gone(path)))
    }
    return yield* held.piece(`${root}\0${object}`, asked, read)
  })
