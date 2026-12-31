import { chmodSync, mkdirSync, mkdtempSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, describe, expect, it } from 'vitest'

import { assertNoWorldWritable, closeWrites, writableByOthers } from '../../scripts/modes'

const made: Array<string> = []
afterEach(() => {
  for (const folder of made.splice(0)) rmSync(folder, { recursive: true, force: true })
})

/** An app as Electron's zip leaves it: files 0666 and 0777, a folder 0777, and what is right already. */
const app = () => {
  const root = mkdtempSync(join(tmpdir(), 'althar-modes-'))
  made.push(root)
  const file = (path: string, mode: number) => {
    writeFileSync(join(root, path), '')
    chmodSync(join(root, path), mode)
  }
  mkdirSync(join(root, 'locales'))
  chmodSync(join(root, 'locales'), 0o777)
  file('resources.pak', 0o666)
  file('althar', 0o777)
  file('chrome-sandbox', 0o4777)
  file('icudtl.dat', 0o644)
  file('locales/en-US.pak', 0o664)
  file('node', 0o755)
  file('private', 0o600)
  symlinkSync('althar', join(root, 'link'))
  return root
}
const mode = (root: string, path: string) => statSync(join(root, path)).mode & 0o7777

// Group and other write bits exist only on POSIX; Windows reports every file as 0666 and ignores chmod. The check runs only where Linux packages are made.
describe.skipIf(process.platform === 'win32')('the modes of what ships', () => {
  it('names every file and folder the group or others may write, and not a symlink', () => {
    const root = app()
    expect(writableByOthers(root).map((path) => path.slice(root.length + 1))).toEqual(
      expect.arrayContaining(['resources.pak', 'althar', 'chrome-sandbox', 'locales', 'locales/en-US.pak']),
    )
    expect(writableByOthers(root)).toHaveLength(5)
  })

  it('fails with the paths of what is writable', () => {
    expect(() => assertNoWorldWritable(app())).toThrow(/group or others may write:\n(  .+\n)*  resources\.pak/)
  })

  it('closes the writes and changes nothing else: executables stay executable, a setuid bit stays', () => {
    const root = app()
    closeWrites(root)
    expect(() => assertNoWorldWritable(root)).not.toThrow()
    expect(mode(root, 'resources.pak')).toBe(0o644)
    expect(mode(root, 'althar')).toBe(0o755)
    expect(mode(root, 'chrome-sandbox')).toBe(0o4755)
    expect(mode(root, 'locales')).toBe(0o755)
    expect(mode(root, 'locales/en-US.pak')).toBe(0o644)
    expect(mode(root, 'icudtl.dat')).toBe(0o644)
    expect(mode(root, 'node')).toBe(0o755)
    expect(mode(root, 'private')).toBe(0o600)
  })
})
