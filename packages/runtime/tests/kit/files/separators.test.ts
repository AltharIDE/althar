import { posix, win32 } from 'node:path'

import { describe, expect, it } from 'vitest'

import { asHere } from '../../../src/kit/files/separators'

describe('a whole path as this system writes one', () => {
  const onWindows = (path: string) => asHere(path, '\\', (one) => win32.isAbsolute(one))

  it('has Windows’ own separators there, however it was given', () => {
    expect(onWindows('D:/w/task/kestrel/report.pdf')).toBe('D:\\w\\task\\kestrel\\report.pdf')
    expect(onWindows('D:\\w\\task\\kestrel\\report.pdf')).toBe('D:\\w\\task\\kestrel\\report.pdf')
  })

  it('leaves one named from a repository, and any elsewhere, as it was given', () => {
    expect(onWindows('docs/report.pdf')).toBe('docs/report.pdf')
    expect(asHere('/w/a\\b.pdf', '/', (one) => posix.isAbsolute(one))).toBe('/w/a\\b.pdf')
  })
})
