import { createHash } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from 'vite-plus/test'

import { entriesOf, withNeeds } from '../../scripts/feed'
import { ASKED } from '../../src/main/updates/trial'
import { developerIdIn } from '../../../native/scripts/package/mac'
import { glibcIn, needsOn } from '../../../native/scripts/package/needs'
import { EVERY, filesFor, updaterTakes, wrongIn } from '../../../native/scripts/package/releaseFiles'
import { shipsNative } from '../../../native/scripts/package/storeKnown'
import { pinsIn } from '../../../native/scripts/package/webEngine'

/* What a native release goes out with (release.yml): which version is one, the files it carries, and who signs a Mac's. */

const root = join(import.meta.dirname, '../../../..')
const { version } = JSON.parse(readFileSync(join(root, 'apps/desktop/package.json'), 'utf8')) as { readonly version: string }

test('a version is native from the one the switch names on, and none is while it names none', () => {
  expect(['0.12.0', '0.13.1', '9.0.0'].map((one) => shipsNative(one, null))).toEqual([false, false, false])
  // A patch to an older line stays the app that line is.
  expect(['0.13.4', '0.14.0', '0.14.1', '1.0.0'].map((one) => shipsNative(one, '0.14.0'))).toEqual([false, true, true, true])
})

/** A folder with every file of a release, and the feeds electron-builder writes for them. */
const release = () => {
  const folder = mkdtempSync(join(tmpdir(), 'althar-release-'))
  for (const { names, feed } of EVERY) {
    for (const name of names) writeFileSync(join(folder, name), `the bytes of ${name}`)
    const files = feed.packages.map((name) => {
      const bytes = readFileSync(join(folder, name))
      const map = name.endsWith('.AppImage') ? '\n    blockMapSize: 12' : ''
      return { name, sha512: createHash('sha512').update(bytes).digest('base64'), size: bytes.length, map }
    })
    const [first] = files
    writeFileSync(
      join(folder, feed.name),
      `version: ${version}\nfiles:\n${files.map(({ name, sha512, size, map }) => `  - url: ${name}\n    sha512: ${sha512}\n    size: ${size}${map}\n`).join('')}` +
        `path: ${first?.name}\nsha512: ${first?.sha512}\nreleaseDate: '2026-12-23T00:00:00.000Z'\n`,
    )
  }
  return folder
}

test('a release is every system’s files and nothing else, each feed saying what is beside it', () => {
  const folder = release()
  try {
    expect(wrongIn(folder, EVERY)).toEqual([])
    rmSync(join(folder, `Althar-${version}-x64-mac.zip.blockmap`))
    writeFileSync(join(folder, `Althar-${version}-x64-setup.exe`), 'another installer')
    writeFileSync(join(folder, 'notes.txt'), '')
    expect(wrongIn(folder, EVERY)).toEqual([
      `Althar-${version}-x64-mac.zip.blockmap is missing.`,
      'notes.txt is no file of a release.',
      expect.stringContaining(`Althar-${version}-x64-setup.exe is 17 bytes; the feed says`),
      `Althar-${version}-x64-setup.exe's digest isn't the feed's.`,
    ])
  } finally {
    rmSync(folder, { recursive: true, force: true })
  }
})

test('a feed says what its version needs of a computer, and is read as before', () => {
  const feed = `version: ${version}\nfiles:\n  - url: a.AppImage\n    sha512: abc\n    size: 3\npath: a.AppImage\nsha512: abc\n`
  const said = withNeeds(feed, needsOn('linux'))
  expect(said).toBe(`${feed}minimumGlibc: '2.34'\ntrial: '1'\n`)
  expect(entriesOf(said)).toEqual(entriesOf(feed))
  expect(withNeeds(feed, needsOn('darwin'))).toContain("minimumSystemVersion: '22.6.0'")
  expect(withNeeds(feed, needsOn('win32'))).toBe(`${feed}trial: '1'\n`)
})

test('a program needs the newest glibc it asks for, but for what it can do without', () => {
  const said = [
    '  0x0040: Version: 1  File: libc.so.6  Cnt: 3',
    '  0x0050:   Name: GLIBC_2.39  Flags: WEAK  Version: 24',
    '  0x0060:   Name: GLIBC_2.4  Flags: none  Version: 2',
    '  0x0070:   Name: GLIBC_2.34  Flags: none  Version: 3',
  ].join('\n')
  expect(glibcIn(said)).toBe('2.34')
  expect(glibcIn('')).toBe('0')
  // What it names otherwise counts too: the packed addresses, which nothing before 2.36 can read, and any name not known here.
  expect(glibcIn(`${said}\n  0x0080:   Name: GLIBC_ABI_DT_RELR  Flags: none  Version: 35`)).toBe('2.36')
  expect(glibcIn(`${said}\n  0x0080:   Name: GLIBC_ABI_NEWER  Flags: none  Version: 35`)).toBe('99')
})

test('electron-updater takes each system’s package from its feed, and the site’s Download none of the symbols', () => {
  const folder = release()
  try {
    const takes = (platform: string, arch: string) =>
      updaterTakes(readFileSync(join(folder, filesFor(platform, [arch]).feed.name), 'utf8'), platform, arch)
    expect(takes('darwin', 'arm64')).toEqual({ file: `Althar-${version}-arm64-mac.zip`, embedded: false })
    expect(takes('darwin', 'x64')).toEqual({ file: `Althar-${version}-x64-mac.zip`, embedded: false })
    expect(takes('win32', 'x64')).toEqual({ file: `Althar-${version}-x64-setup.exe`, embedded: false })
    expect(takes('linux', 'x64')).toEqual({ file: `Althar-${version}.AppImage`, embedded: true })
  } finally {
    rmSync(folder, { recursive: true, force: true })
  }
  const symbols = EVERY.flatMap(({ names }) => names).filter((name) => name.includes('symbols'))
  expect(symbols).toHaveLength(4)
  // How apps/site/src/lib/download.ts knows an installer.
  expect(symbols.filter((name) => /-arm64\.dmg$|-x64\.dmg$|\.AppImage$|\.exe$/.test(name))).toEqual([])
})

test('a Mac’s package is signed by the Developer ID its keychain holds, whatever else is in it', () => {
  const [other, ours] = ['A'.repeat(40), 'B'.repeat(40)]
  const said = `  1) ${other} "Apple Development: Someone (AAAAAAAAAA)"\n  2) ${ours} "Developer ID Application: Someone (BBBBBBBBBB)"\n     2 valid identities found\n`
  expect(developerIdIn(said)).toBe(ours)
  expect(developerIdIn('     0 valid identities found\n')).toBeUndefined()
})

test('the web engine each system is pinned to is read from the app’s own source', () => {
  const pins = pinsIn(readFileSync(join(root, 'apps/native/crates/web/src/install.rs'), 'utf8'))
  expect(pins.map(({ platform }) => platform)).toEqual(expect.arrayContaining(['linux64', 'macosarm64', 'macosx64', 'windows64']))
  for (const { url, size, sha256 } of pins) {
    expect(url).toMatch(/^https:\/\/cef-builds\.spotifycdn\.com\/cef_binary_[\w.%]+-[\w.%]+_\w+_minimal\.tar\.bz2$/)
    expect(size).toBeGreaterThan(100_000_000)
    expect(sha256).toHaveLength(64)
  }
})

test('the native app and its Windows installer are tried by the flag the Electron app asks by, and leave word where it looks', () => {
  const [app, installer] = ['crates/app/src/trial.rs', 'scripts/package/installer.nsh'].map((file) =>
    readFileSync(join(root, 'apps/native', file), 'utf8'),
  )
  expect(app).toContain(`"${ASKED}"`)
  expect(installer).toContain(`" ${ASKED}'`)
  expect(installer).toContain(String.raw`$LOCALAPPDATA\althar-updater\cant-open-`)
})
