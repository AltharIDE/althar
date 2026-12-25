// @vitest-environment node
import { existsSync, mkdtempSync, readdirSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { describe, expect, it, vi } from 'vitest'

import { holdsProfile, quits } from '../../../src/main/quit/takingOver'
import { unpackedIn } from '../../../src/main/system/unpacked'

/* Althar opened again while it quits: the launch waits for the one quitting to go, and opens in its place. */

const folder = () => mkdtempSync(join(tmpdir(), 'althar-taking-over-'))

describe('a launch', () => {
  it('holds the profile at once where nobody does, whatever one that crashed as it quit said', () => {
    const at = folder()
    quits(at)
    expect(holdsProfile(() => true, at, 1_000, vi.fn())).toBe('at once')
    expect(readdirSync(at)).toEqual([])
  })

  it('hands itself to the Althar that is open, waiting for nothing', () => {
    const wait = vi.fn()
    expect(holdsProfile(() => false, folder(), 1_000, wait)).toBe(false)
    expect(wait).not.toHaveBeenCalled()
  })

  it('takes the place of one that is quitting, once it has gone', () => {
    const at = folder()
    quits(at)
    let looks = 0
    expect(holdsProfile(() => (looks += 1) > 3, at, 1_000, vi.fn())).toBe('after')
    expect(looks).toBe(4)
    expect(existsSync(join(at, 'quitting'))).toBe(false)
  })

  it('waits no longer than one takes to quit', () => {
    const at = folder()
    quits(at)
    const wait = vi.fn()
    expect(holdsProfile(() => false, at, 1_000, wait)).toBe(false)
    expect(wait).toHaveBeenCalledTimes(10)
  })
})

it('knows the folder an AppImage was unpacked in', () => {
  expect(unpackedIn('/tmp/appimage_extracted_ab12/usr/althar')).toBe('/tmp/appimage_extracted_ab12')
  expect(unpackedIn('/tmp/.mount_AltharX/althar')).toBeUndefined()
})
