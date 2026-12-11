import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { describe, expect, it } from 'vitest'

import { readAppIcon, writeAppIcon } from '../../../src/main/system/appIcon'
import { APP_ICONS, endOf, isOffered } from '../../../src/main/system/appIcons'

/* The icon the main process keeps in the profile's desktop.json. */

const profile = () => mkdtempSync(join(tmpdir(), 'althar-icon-'))

describe('the app icon kept in the profile', () => {
  it('is cobalt until one is chosen, or when what is kept is not an icon', async () => {
    const empty = profile()
    expect(await readAppIcon(empty)).toBe('cobalt')
    writeFileSync(join(empty, 'desktop.json'), '{"icon":"neon"}')
    expect(await readAppIcon(empty)).toBe('cobalt')
    writeFileSync(join(empty, 'desktop.json'), '[1]')
    expect(await readAppIcon(empty)).toBe('cobalt')
    writeFileSync(join(empty, 'desktop.json'), 'not json')
    expect(await readAppIcon(empty)).toBe('cobalt')
  })

  it('keeps a choice, and whatever else the file holds, making the profile where there is none', async () => {
    const at = join(profile(), 'new')
    await writeAppIcon(at, 'ink')
    expect(await readAppIcon(at)).toBe('ink')
    writeFileSync(join(at, 'desktop.json'), '{"icon":"ink","other":1}')
    await writeAppIcon(at, 'solid-dark')
    expect(JSON.parse(readFileSync(join(at, 'desktop.json'), 'utf8'))).toEqual({ icon: 'solid-dark', other: 1 })
  })

  it('keeps a Christmas icon until 15 January 2027, and is cobalt for it from then', async () => {
    const at = profile()
    const ends = new Date(2027, 0, 15)
    await writeAppIcon(at, 'cranberry')
    expect(await readAppIcon(at, new Date(2026, 11, 1))).toBe('cranberry')
    expect(await readAppIcon(at, new Date(ends.getTime() - 1))).toBe('cranberry')
    expect(await readAppIcon(at, ends)).toBe('cobalt')
    expect(await readAppIcon(at, new Date(2027, 11, 25))).toBe('cobalt')
    // The choice stays kept: only what is shown gives way.
    expect(JSON.parse(readFileSync(join(at, 'desktop.json'), 'utf8'))).toEqual({ icon: 'cranberry' })
  })

  it('is cobalt for Gingerbread or Cocoa, kept by 0.12.0 before Christmas’s set was knitted', async () => {
    const at = profile()
    for (const gone of ['gingerbread', 'cocoa']) {
      writeFileSync(join(at, 'desktop.json'), JSON.stringify({ icon: gone }))
      expect(await readAppIcon(at, new Date(2026, 11, 20))).toBe('cobalt')
    }
  })
})

describe('the icons offered', () => {
  const christmas = ['first-snow', 'silent-night', 'jumper', 'fireside', 'cranberry', 'spruce'] as const

  it('are every icon before 15 January 2027, and all but Christmas’s six from then', () => {
    const ends = new Date(2027, 0, 15)
    expect(APP_ICONS.filter((icon) => isOffered(icon, new Date(ends.getTime() - 1)))).toEqual([...APP_ICONS])
    expect(APP_ICONS.filter((icon) => isOffered(icon, ends))).toEqual(['cobalt', 'cobalt-dark', 'paper', 'ink', 'solid', 'solid-dark'])
    for (const icon of christmas) expect(endOf(icon)).toEqual(ends)
    expect(endOf('cobalt')).toBeUndefined()
  })

  it('each have a picture, drawn as an SVG and a PNG, and in the brand pack at 1024', () => {
    const here = join(__dirname, '../../..')
    for (const icon of APP_ICONS) {
      for (const file of [`resources/icons/${icon}.svg`, `resources/icons/${icon}.png`]) expect(existsSync(join(here, file))).toBe(true)
      for (const file of [`${icon}.svg`, `${icon}-1024.png`]) expect(existsSync(join(here, '../../brand/export/app-icon', file))).toBe(true)
    }
  })
})
