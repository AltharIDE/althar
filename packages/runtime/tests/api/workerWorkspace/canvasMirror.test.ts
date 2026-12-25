import { mkdir, readFile, readdir, symlink, truncate, writeFile } from 'node:fs/promises'
import { join } from 'node:path'

import { CANVASES_FOLDER } from '@althar/contracts'
import { MAX_WORKER_FILE_BYTES, MAX_WORKER_LISTED_FILES } from '@althar/worker-protocol/agent-runs'
import { expect, it } from 'vitest'

import { homeCanvasFiles, mirrorCanvases, readHomeCanvases } from '../../../src/api/workerWorkspace/canvasMirror'
import { workerTestDirectory } from '../../support/workerTestFiles'

const canvas = (name: string) => `${CANVASES_FOLDER}/${name}`
const bytes = (text: string) => Buffer.from(text)

it('keeps a workspace-only canvas during a partial checkpoint and removes it after a complete one', async () => {
  const root = workerTestDirectory()
  const kept = canvas('outline/index.html')
  const added = canvas('outline/style.css')
  const stale = canvas('draft/index.html')
  const outside = join(root, '.althar', 'notes.md')
  await mirrorCanvases(
    root,
    new Map([
      [kept, bytes('outline')],
      [stale, bytes('draft')],
    ]),
  )
  await writeFile(outside, 'notes')

  const checkpoint = new Map([
    [kept, bytes('outline')],
    [added, bytes('body {}')],
  ])
  await mirrorCanvases(root, checkpoint, false)
  expect(await readFile(join(root, stale), 'utf8')).toBe('draft')
  expect(await readFile(join(root, added), 'utf8')).toBe('body {}')

  await mirrorCanvases(root, checkpoint)
  expect(await homeCanvasFiles(root)).toEqual([kept, added])
  expect(await readHomeCanvases(root)).toEqual([
    { path: kept, bytes: bytes('outline') },
    { path: added, bytes: bytes('body {}') },
  ])
  expect(await readFile(outside, 'utf8')).toBe('notes')
})

it('uploads regular canvas files and leaves unreadable file entries out of the upload', async () => {
  const root = workerTestDirectory()
  expect(await readHomeCanvases(root)).toEqual([])
  const large = canvas('large.png')
  const regular = canvas('small.txt')
  await mirrorCanvases(
    root,
    new Map([
      [large, bytes('')],
      [regular, bytes('canvas')],
    ]),
  )
  await truncate(join(root, large), MAX_WORKER_FILE_BYTES + 1)
  await symlink(join(root, regular), join(root, canvas('shortcut.txt')), 'file')

  expect(await homeCanvasFiles(root)).toEqual([large, regular])
  expect(await readHomeCanvases(root)).toEqual([{ path: regular, bytes: bytes('canvas') }])
})

it('returns no upload when a nested canvas folder exceeds the worker’s list limit', async () => {
  const root = workerTestDirectory()
  const nested = join(root, canvas('boards'))
  await mkdir(nested, { recursive: true })
  for (let index = 0; index < MAX_WORKER_LISTED_FILES; index += 1) {
    await writeFile(join(nested, `board-${index}.html`), '')
  }
  expect(await homeCanvasFiles(root)).toHaveLength(MAX_WORKER_LISTED_FILES)
  await writeFile(join(nested, 'one-more.html'), '')

  expect(await homeCanvasFiles(root)).toBeUndefined()
  expect(await readHomeCanvases(root)).toEqual([])
})

it('preserves a destination that is a directory and clears the failed temporary write', async () => {
  const root = workerTestDirectory()
  const folder = join(root, canvas('outline'))
  await mkdir(join(folder, 'index.html'), { recursive: true })

  await expect(mirrorCanvases(root, new Map([[canvas('outline/index.html'), bytes('canvas')]]))).rejects.toThrow()
  expect(await readdir(folder)).toEqual(['index.html'])
})

it.each([
  ['a file beside canvases', '.althar/notes.md', bytes('notes')],
  ['an oversized canvas', canvas('large.png'), Buffer.alloc(MAX_WORKER_FILE_BYTES + 1)],
] as const)('rejects %s from a worker checkpoint', async (_name, path, content) => {
  const root = workerTestDirectory()
  await expect(mirrorCanvases(root, new Map([[path, content]]))).rejects.toThrow('the workspace won’t keep')
  expect(await readdir(root)).toEqual([])
})
