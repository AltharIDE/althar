import { execFileSync } from 'node:child_process'
import {
  appendFileSync,
  chmodSync,
  linkSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  renameSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs'
import * as fs from 'node:fs/promises'
import { join, parse } from 'node:path'

import { describe, expect, it, vi } from 'vitest'

import { privateDirectory, readPrivate, removePrivate, writePrivate } from '../src/privateFiles'
import { workerTestDirectory as temporary } from './workerTestFiles'

vi.mock(import('node:fs/promises'), async (importOriginal) => {
  const actual = await importOriginal()
  return { ...actual, open: vi.fn(actual.open), link: vi.fn(actual.link) }
})

describe('private durable host files', () => {
  it('publishes a complete private file, never clobbers on creation, replaces atomically and removes idempotently', async () => {
    const root = temporary()
    const file = join(root, 'private')
    expect(await writePrivate(file, 'first', false)).toBe(true)
    expect(await writePrivate(file, 'second', false)).toBe(false)
    expect((await readPrivate(file, 10))?.toString()).toBe('first')
    expect(await writePrivate(file, 'second', true)).toBe(true)
    expect(readFileSync(file, 'utf8')).toBe('second')
    if (process.platform !== 'win32') expect(statSync(file).mode & 0o777).toBe(0o600)
    expect(readdirSync(root)).toEqual(['private'])
    await removePrivate(file, 10)
    await removePrivate(file, 10)
    await removePrivate(join(root, 'missing/file'), 10)
    expect(await readPrivate(file, 10)).toBeNull()
    await expect(writePrivate(join(root, 'missing/file'), 'value', false)).rejects.toMatchObject({ code: 'ENOENT' })
    expect(readdirSync(root)).toEqual([])
  })

  it('tightens only its own directory and refuses non-directories and absent homes', async () => {
    const root = temporary()
    const directory = join(root, 'private')
    await expect(privateDirectory(parse(root).root, true)).rejects.toMatchObject({ code: 'UnsafePermissions' })
    mkdirSync(directory, { mode: 0o755 })
    await privateDirectory(directory, true)
    if (process.platform !== 'win32') expect(statSync(directory).mode & 0o777).toBe(0o700)
    const file = join(root, 'file')
    writeFileSync(file, '')
    await expect(privateDirectory(file)).rejects.toMatchObject({ code: 'UnsafePermissions' })
    await expect(privateDirectory(join(root, 'missing'))).rejects.toMatchObject({ code: 'NotInitialized' })
  })

  it.skipIf(process.platform === 'win32')('reads a private checkpoint replaced while its descriptor is open', async () => {
    const root = temporary()
    const checkpoint = join(root, 'setup.json')
    const staged = join(root, 'new.json')
    const original = vi.mocked(fs.open).getMockImplementation()!
    for (const mode of ['snapshot', true] as const) {
      writeFileSync(checkpoint, 'previous', { mode: 0o600 })
      writeFileSync(staged, 'next', { mode: 0o600 })
      vi.mocked(fs.open).mockImplementationOnce(async (...args) => {
        const opened = await original(...args)
        renameSync(staged, checkpoint)
        return opened
      })
      if (mode === 'snapshot') expect((await readPrivate(checkpoint, 10, mode))?.toString()).toBe('previous')
      else await expect(readPrivate(checkpoint, 10, mode)).rejects.toMatchObject({ code: 'UnsafePermissions' })
      expect((await readPrivate(checkpoint, 10, mode))?.toString()).toBe('next')
    }
  })

  it.skipIf(process.platform === 'win32')(
    'rejects exposed files, symlinks, multiply-linked master keys, oversized data and FIFOs without blocking',
    async () => {
      const root = temporary()
      const file = join(root, 'file')
      writeFileSync(file, 'secret', { mode: 0o600 })
      await expect(readPrivate(file, 5)).rejects.toMatchObject({ code: 'CorruptVault' })
      chmodSync(file, 0o644)
      await expect(readPrivate(file, 10)).rejects.toMatchObject({ code: 'UnsafePermissions' })
      chmodSync(file, 0o600)
      linkSync(file, join(root, 'hardlink'))
      await expect(readPrivate(file, 10, true)).rejects.toMatchObject({ code: 'UnsafePermissions' })
      await expect(readPrivate(file, 10, 'snapshot')).rejects.toMatchObject({ code: 'UnsafePermissions' })
      symlinkSync(file, join(root, 'link'))
      await expect(readPrivate(join(root, 'link'), 10)).rejects.toMatchObject({ code: 'UnsafePermissions' })
      symlinkSync(root, join(root, 'directory-link'))
      await expect(privateDirectory(join(root, 'directory-link'))).rejects.toMatchObject({ code: 'UnsafePermissions' })
      chmodSync(root, 0o755)
      await expect(privateDirectory(root)).rejects.toMatchObject({ code: 'UnsafePermissions' })
      chmodSync(root, 0o700)
      execFileSync('mkfifo', [join(root, 'fifo')])
      await expect(readPrivate(join(root, 'fifo'), 10)).rejects.toMatchObject({ code: 'UnsafePermissions' })
      await expect(readPrivate(root, 10)).rejects.toMatchObject({ code: 'UnsafePermissions' })
    },
  )

  it.skipIf(process.platform === 'win32')('refuses a file that grows past its limit while it is read', async () => {
    const root = temporary()
    const file = join(root, 'growing')
    writeFileSync(file, 'abc', { mode: 0o600 })
    const original = vi.mocked(fs.open).getMockImplementation()!
    vi.mocked(fs.open).mockImplementationOnce(async (...args) => {
      const handle = await original(...args)
      const stat = handle.stat.bind(handle)
      // Small as it is looked at, and longer by the time it is read.
      handle.stat = (async () => {
        const stats = await stat()
        appendFileSync(file, 'defghij')
        return stats
      }) as typeof handle.stat
      return handle
    })
    await expect(readPrivate(file, 5)).rejects.toMatchObject({ code: 'CorruptVault' })
  })

  it('passes on what it can’t say of a failure, a link refused for another reason, and a directory that can’t be synced', async () => {
    const root = temporary()
    const file = join(root, 'private')
    // A failure whose code isn't a name is passed on as it is.
    const odd = Object.assign(new Error('odd'), { code: 5 })
    vi.mocked(fs.open).mockRejectedValueOnce(odd)
    await expect(readPrivate(file, 10)).rejects.toBe(odd)
    // Creating refused for something other than the name being taken: nothing is published, nothing is left aside.
    vi.mocked(fs.link).mockRejectedValueOnce(Object.assign(new Error('not permitted'), { code: 'EPERM' }))
    await expect(writePrivate(file, 'value', false)).rejects.toMatchObject({ code: 'EPERM' })
    expect(readdirSync(root)).toEqual([])
    // Removing: its directory's sync failing for another reason than its being gone is said.
    if (process.platform !== 'win32') {
      const original = vi.mocked(fs.open).getMockImplementation()!
      vi.mocked(fs.open)
        .mockImplementationOnce(original)
        .mockRejectedValueOnce(Object.assign(new Error('input/output error'), { code: 'EIO' }))
      await expect(removePrivate(file, 10)).rejects.toMatchObject({ code: 'EIO' })
    }
  })
})
