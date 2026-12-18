import { describe, expect, it } from 'vite-plus/test'

import { checkOfficePackage, UNPACKED } from '../../src/file/officePackage'
import { zip } from '../../src/testing/files'
import { failureOf } from '../../src/worker/failure'

const parts = { 'word/document.xml': '<w:document/>', 'word/styles.xml': '<w:styles/>' }

const said = (file: Uint8Array<ArrayBuffer>) => {
  try {
    checkOfficePackage(file.slice().buffer)
    return 'fine'
  } catch (error) {
    return failureOf(error)
  }
}

/** The file with what it says the size of its first part is, once unpacked, changed. */
const unpackingTo = (bytes: number) => {
  const file = zip(parts)
  const view = new DataView(file.buffer)
  const directory = view.getUint32(file.length - 22 + 16, true)
  view.setUint32(directory + 24, bytes, true)
  return file
}

describe('an Office file, before an engine has it', () => {
  it('is fine as its app writes it, with a comment at its end too', () => {
    expect(said(zip(parts))).toBe('fine')
    const commented = new Uint8Array([...zip(parts), ...new TextEncoder().encode('Made by a person')])
    expect(said(commented)).toBe('fine')
  })

  it('asks for its password where it is locked', () => {
    const locked = new Uint8Array(512)
    locked.set([0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1])
    expect(said(locked)).toBe('password')
  })

  it('isn’t opened where it would unpack to more than there is memory for', () => {
    expect(said(unpackingTo(UNPACKED - 100))).toBe('fine')
    expect(said(unpackingTo(UNPACKED + 1))).toBe('too-large')
  })

  it.each([
    ['nothing at all', new Uint8Array()],
    ['a few bytes', new Uint8Array(10)],
    ['words', new TextEncoder().encode('This was never a document, whatever its name says it is.')],
    ['one cut short', zip(parts).slice(0, -30)],
  ])('is damaged where it is %s', (_, file) => {
    expect(said(file)).toBe('damaged')
  })

  it('is damaged where its directory isn’t where it says, or ends early', () => {
    const moved = zip(parts)
    new DataView(moved.buffer).setUint32(moved.length - 22 + 16, 3, true)
    expect(said(moved)).toBe('damaged')
    const short = zip(parts)
    new DataView(short.buffer).setUint16(short.length - 22 + 10, 9, true)
    expect(said(short)).toBe('damaged')
  })
})
