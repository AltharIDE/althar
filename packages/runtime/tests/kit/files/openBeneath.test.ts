import { mkdirSync, mkdtempSync, realpathSync, renameSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { beforeEach, describe, expect, it, vi } from 'vitest'

import { Effect } from 'effect'

import { homeCopyFile } from '../../../src/kit/files/homeCopyFile'
import { anchorOf, openBeneath } from '../../../src/kit/files/openBeneath'
import { diskPiece } from '../../../src/workspace/worktrees/fileBytes'

/*
 * A file opened beneath a folder others change as it is read: whatever takes the place of the folder, of one on the way
 * or of the file, between any two looks at the disk, a file outside it is never opened.
 */

/** Asked before every look at the disk by a path, so a test changes what is there between any two. */
const disk = vi.hoisted(() => ({ asked: () => {} }))
vi.mock('node:fs/promises', async (actual) => {
  const real = await actual<typeof import('node:fs/promises')>()
  const asking = <Look>(look: Look) =>
    (async (...given: ReadonlyArray<unknown>) => {
      disk.asked()
      return await (look as (...given: ReadonlyArray<unknown>) => Promise<unknown>)(...given)
    }) as Look
  return {
    ...real,
    lstat: asking(real.lstat),
    realpath: asking(real.realpath),
    open: asking(real.open),
  }
})

/** What stands in for Windows' keeper where a test says it is on Windows: whether it finds the file, and what it is asked. */
const standIn = vi.hoisted(() => ({ finds: undefined as undefined | ((names: ReadonlyArray<string>) => boolean) }))
vi.mock('@althar/provider-adapters', async (actual) => {
  const real = await actual<typeof import('@althar/provider-adapters')>()
  const keeperFinds: typeof real.keeperFinds = (path, folder, names, file) =>
    standIn.finds === undefined ? real.keeperFinds(path, folder, names, file) : Effect.succeed(standIn.finds(names))
  return { ...real, keeper: () => (standIn.finds === undefined ? real.keeper() : Effect.succeed('keeper.exe')), keeperFinds }
})

beforeEach(() => {
  standIn.finds = undefined
  disk.asked = () => {}
})

/** A folder, and another outside it laid out the same, so only which folder it is tells them apart. */
const folders = () => {
  const top = realpathSync(mkdtempSync(join(tmpdir(), 'althar-beneath-')))
  const [root, outside] = [join(top, 'in'), join(top, 'out')]
  for (const [folder, text] of [
    [root, 'inside'],
    [outside, 'secret'],
  ] as const) {
    mkdirSync(join(folder, 'docs'), { recursive: true })
    writeFileSync(join(folder, 'docs', 'a.pdf'), text)
  }
  return { root, outside }
}

type How = 'link' | 'folder'

/** Puts what is at `outside`, or a link to it, where `place` is, or back as it was. */
const swap = (place: string, outside: string, how: How) => {
  let out = false
  return (to: boolean) => {
    if (to === out) return
    out = to
    if (to) {
      renameSync(place, `${place}-kept`)
      if (how === 'link') symlinkSync(outside, place, 'junction')
      else renameSync(outside, place)
    } else {
      if (how === 'link') rmSync(place)
      else renameSync(place, outside)
      renameSync(`${place}-kept`, place)
    }
  }
}

const words = async (root: string) => {
  const anchor = await anchorOf(root)
  const file = anchor === null ? null : await openBeneath(anchor, ['docs', 'a.pdf']).catch(() => null)
  if (file === null) return null
  const text = await file.readFile('utf8')
  await file.close()
  return text
}

const readers: ReadonlyArray<readonly [string, (root: string) => Promise<string | null>]> = [
  ['openBeneath', words],
  ['homeCopyFile', async (root) => (await homeCopyFile(root, 'docs/a.pdf'))?.bytes.toString() ?? null],
  [
    'diskPiece',
    (root) =>
      Effect.runPromise(
        diskPiece(join(root, 'docs', 'a.pdf'), [root], { offset: 0, length: 10 }).pipe(
          Effect.map((piece) => Buffer.from(piece.bodyBase64, 'base64').toString()),
          Effect.orElseSucceed(() => null),
        ),
      ),
  ],
]

describe('a file opened beneath a folder', () => {
  it('is the one at its path, through no link', async () => {
    const { root, outside } = folders()
    expect(await words(root)).toBe('inside')
    rmSync(join(root, 'docs'), { recursive: true })
    symlinkSync(join(outside, 'docs'), join(root, 'docs'), 'junction')
    expect(await words(root)).toBeNull()
  })

  it('is none where a link stands in its own place, or a folder, or nothing', async () => {
    const { root, outside } = folders()
    const path = join(root, 'docs', 'a.pdf')
    rmSync(path)
    expect(await words(root)).toBeNull()
    symlinkSync(join(outside, 'docs', 'a.pdf'), path)
    expect(await words(root)).toBeNull()
    rmSync(path)
    mkdirSync(path)
    expect(await words(root)).toBeNull()
  })

  it('is none by a way that isn’t one of names', async () => {
    const { root } = folders()
    const anchor = await anchorOf(root)
    for (const pieces of [[], ['..', 'out', 'docs', 'a.pdf'], ['docs', '.', 'a.pdf'], ['docs', '', 'a.pdf'], ['../out/docs', 'a.pdf']])
      expect(anchor === null ? anchor : await openBeneath(anchor, pieces), pieces.join(' ')).toBeNull()
  })

  it.each(
    // A folder moved to `docs` is inside from then on, so only a link there leads out.
    readers.flatMap(([name, read]) =>
      (
        [
          ['link', '.'],
          ['folder', '.'],
          ['link', 'docs'],
        ] as const
      ).map(([how, place]) => [name, how, place, read] as const),
    ),
  )(
    'is never one outside, whenever what it is in is swapped and put back as it is found (%s, a %s at %s)',
    async (_name, how, place, read) => {
      const { root, outside } = folders()
      let looks = 0
      disk.asked = () => void (looks += 1)
      expect(await read(root)).toBe('inside')
      const outsides: Array<string> = []
      // Every way to have it swapped or not at each look at the disk, but the first, which says which folder is asked for.
      for (let way = 2; way < 2 ** looks; way += 2) {
        const put = swap(join(root, place), join(outside, place), how)
        let look = 0
        disk.asked = () => put(((way >> look++) & 1) === 1)
        const found = await read(root)
        disk.asked = () => {}
        put(false)
        if (found !== null && found !== 'inside') outsides.push(way.toString(2))
      }
      expect(outsides).toEqual([])
    },
  )

  it('is given on Windows only where its keeper finds it there', async () => {
    const { root } = folders()
    const { platform } = process
    Object.defineProperty(process, 'platform', { value: 'win32' })
    try {
      const asked: Array<ReadonlyArray<string>> = []
      for (const there of [true, false]) {
        standIn.finds = (names) => {
          asked.push(names)
          return there
        }
        expect(await words(root)).toBe(there ? 'inside' : null)
      }
      expect(asked).toEqual([
        ['docs', 'a.pdf'],
        ['docs', 'a.pdf'],
      ])
      // Names there that aren't one name: another folder's, or a stream of the file's.
      const anchor = await anchorOf(root)
      for (const pieces of [['docs\\a.pdf'], ['docs', 'a.pdf:kept']])
        expect(anchor === null ? anchor : await openBeneath(anchor, pieces)).toBeNull()
      expect(asked).toHaveLength(2)
    } finally {
      Object.defineProperty(process, 'platform', { value: platform })
    }
  })

  it.each(readers)('is none where the folder was a link already (%s)', async (_name, read) => {
    const { root, outside } = folders()
    swap(root, outside, 'link')(true)
    expect(await read(root)).toBeNull()
  })
})
