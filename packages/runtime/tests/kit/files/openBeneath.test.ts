import { mkdirSync, mkdtempSync, realpathSync, renameSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { beforeEach, describe, expect, it, vi } from 'vitest'

import { Effect } from 'effect'

import { homeCopyFile } from '../../../src/kit/files/homeCopyFile'
import { anchorOf, openBeneath } from '../../../src/kit/files/openBeneath'
import { diskPiece } from '../../../src/workspace/worktrees/fileBytes'

/*
 * A file opened beneath a folder others change as it is read: what happens to its path between the walk before it is
 * opened, the opening and the walk after never opens another file in its place.
 */

const during = vi.hoisted(() => ({ resolved: () => {}, before: () => {}, after: () => {} }))
vi.mock('node:fs/promises', async (actual) => {
  const real = await actual<typeof import('node:fs/promises')>()
  return {
    ...real,
    realpath: async (path: string) => {
      const found = await real.realpath(path)
      during.resolved()
      return found
    },
    open: async (...args: Parameters<typeof real.open>) => {
      during.before()
      const file = await real.open(...args)
      during.after()
      return file
    },
  }
})

beforeEach(() => {
  during.resolved = () => {}
  during.before = () => {}
  during.after = () => {}
})

const folders = () => {
  const top = realpathSync(mkdtempSync(join(tmpdir(), 'althar-beneath-')))
  const root = join(top, 'in')
  const outside = join(top, 'out')
  for (const folder of [join(root, 'docs'), outside]) mkdirSync(folder, { recursive: true })
  writeFileSync(join(root, 'docs', 'a.pdf'), 'inside')
  writeFileSync(join(outside, 'a.pdf'), 'secret')
  return { root, outside }
}

const words = async (root: string) => {
  const anchor = await anchorOf(root)
  const file = anchor === null ? null : await openBeneath(anchor, ['docs', 'a.pdf']).catch(() => null)
  if (file === null) return null
  const text = await file.readFile('utf8')
  await file.close()
  return text
}

describe('a file opened beneath a folder', () => {
  it('is the one at its path, through no link', async () => {
    const { root, outside } = folders()
    expect(await words(root)).toBe('inside')
    rmSync(join(root, 'docs'), { recursive: true })
    symlinkSync(outside, join(root, 'docs'))
    expect(await words(root)).toBeNull()
  })

  it('is none where its folder becomes a link out as it is opened, put back after or not', async () => {
    for (const back of [false, true]) {
      const { root, outside } = folders()
      const docs = join(root, 'docs')
      during.before = () => {
        renameSync(docs, `${docs}-kept`)
        symlinkSync(outside, docs)
      }
      during.after = () => {
        if (!back) return
        rmSync(docs)
        renameSync(`${docs}-kept`, docs)
      }
      expect(await words(root)).toBeNull()
    }
  })

  it('is none where it becomes a link itself, or is gone once opened', async () => {
    const { root, outside } = folders()
    const path = join(root, 'docs', 'a.pdf')
    during.before = () => {
      rmSync(path)
      symlinkSync(join(outside, 'a.pdf'), path)
    }
    expect(await words(root)).toBeNull()
    const other = folders()
    during.before = () => {}
    during.after = () => rmSync(join(other.root, 'docs', 'a.pdf'))
    expect(await words(other.root)).toBeNull()
  })

  /** Puts another folder, or a link to it, where the root was. */
  const replaced = (root: string, outside: string, how: 'link' | 'folder') => {
    renameSync(root, `${root}-kept`)
    if (how === 'link') symlinkSync(outside, root)
    else renameSync(outside, root)
  }
  /** Outside laid out as the root is, so only the root itself tells them apart. */
  const alike = () => {
    const { root, outside } = folders()
    mkdirSync(join(outside, 'docs'))
    writeFileSync(join(outside, 'docs', 'a.pdf'), 'secret')
    return { root, outside }
  }
  const readers: ReadonlyArray<readonly [string, (root: string) => Promise<unknown>]> = [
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

  it.each(readers)('is none where the folder itself is replaced, at any moment (%s)', async (_, read) => {
    expect(await read(alike().root)).toBe('inside')
    for (const how of ['link', 'folder'] as const)
      for (const when of ['resolved', 'before', 'after'] as const) {
        const { root, outside } = alike()
        during[when] = () => {
          during[when] = () => {}
          replaced(root, outside, how)
        }
        expect(await read(root), `${how}, ${when}`).toBeNull()
      }
  })

  it.each(readers)('is none where the folder was a link already (%s)', async (_, read) => {
    const { root, outside } = alike()
    replaced(root, outside, 'link')
    expect(await read(root)).toBeNull()
  })
})
