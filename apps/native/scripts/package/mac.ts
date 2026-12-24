import { execFileSync } from 'node:child_process'
import { chmodSync, cpSync, mkdirSync, mkdtempSync, readdirSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, relative } from 'node:path'

import { machOFiles } from '../../../desktop/scripts/archs.ts'

import { OLDEST_MAC } from './needs.ts'

/*
 * Althar.app: the program, the web helper in app bundles of its own among the frameworks, as Chromium wants the program that starts
 * CEF (crates/web-helper/macos/bundles.sh says why), and the resources. Signed deepest first, each program under the hardened
 * runtime with only what it needs, with Althar's Developer ID where there is one, or ad hoc.
 */

const APP_ID = 'dev.althar.app'
const HELPER = 'Althar Web Helper'
/** The helper's own bundle, and one for each kind of subprocess Chromium starts by another name. */
const KINDS = ['', ' (Renderer)', ' (GPU)', ' (Plugin)', ' (Alerts)']

type Plist = string | boolean | ReadonlyArray<Plist> | { readonly [key: string]: Plist }

const escaped = (text: string) => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
const said = (value: Plist): string => {
  if (typeof value === 'string') return `<string>${escaped(value)}</string>`
  if (typeof value === 'boolean') return value ? '<true/>' : '<false/>'
  if (Array.isArray(value)) return `<array>${value.map(said).join('')}</array>`
  return `<dict>${Object.entries(value)
    .map(([key, held]) => `<key>${escaped(key)}</key>${said(held as Plist)}`)
    .join('')}</dict>`
}
const plist = (value: Plist) =>
  `<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n<plist version="1.0">${said(value)}</plist>\n`

const common = (name: string, id: string, version: string) => ({
  CFBundleExecutable: name,
  CFBundleIdentifier: id,
  CFBundleName: name,
  CFBundleDisplayName: name,
  CFBundleInfoDictionaryVersion: '6.0',
  CFBundlePackageType: 'APPL',
  CFBundleVersion: version,
  CFBundleShortVersionString: version,
  LSMinimumSystemVersion: OLDEST_MAC,
  NSSupportsAutomaticGraphicsSwitching: true,
})

/** What an Electron Althar that updated itself into this one opens it by, in the app: where each of its versions looks. */
export const OPENS = join('Contents', 'Frameworks', 'Squirrel.framework', 'Resources', 'ShipIt')

/**
 * Puts it there. Electron's updater (Squirrel.Mac's ShipIt) has moved itself away with the old app by the time it opens the new one,
 * so from macOS 11 on it runs the new app's own copy at the path it was itself started from: `ShipIt <a word> <the app>`, waited
 * for. Without one the update is in place and Althar stays closed. Opening is all it is ever asked here, so the system's own `open`
 * does it. The versions that look for it are out, so it stays for as long as anyone may come from one.
 */
const layOpens = (app: string, version: string) => {
  const framework = join(app, 'Contents', 'Frameworks', 'Squirrel.framework')
  const resources = join(framework, 'Versions', 'A', 'Resources')
  mkdirSync(resources, { recursive: true })
  symlinkSync('A', join(framework, 'Versions', 'Current'))
  symlinkSync(join('Versions', 'Current', 'Resources'), join(framework, 'Resources'))
  writeFileSync(
    join(resources, 'Info.plist'),
    plist({
      CFBundleIdentifier: `${APP_ID}.opens`,
      CFBundleName: 'Squirrel',
      CFBundleInfoDictionaryVersion: '6.0',
      CFBundlePackageType: 'FMWK',
      CFBundleVersion: version,
      CFBundleShortVersionString: version,
    }),
  )
  writeFileSync(join(app, OPENS), '#!/bin/sh\nexec /usr/bin/open "$2"\n')
  chmodSync(join(app, OPENS), 0o755)
}

/** Lays out the bundle's programs and its Info.plist, as electron-builder writes Electron's: the resources are staged by the caller. */
export const layOut = (
  app: string,
  built: { readonly program: string; readonly helper: string; readonly icon: string },
  version: string,
) => {
  const contents = join(app, 'Contents')
  mkdirSync(join(contents, 'MacOS'), { recursive: true })
  mkdirSync(join(contents, 'Resources'), { recursive: true })
  cpSync(built.program, join(contents, 'MacOS', 'Althar'))
  chmodSync(join(contents, 'MacOS', 'Althar'), 0o755)
  cpSync(built.icon, join(contents, 'Resources', 'icon.icns'))
  writeFileSync(
    join(contents, 'Info.plist'),
    plist({
      ...common('Althar', APP_ID, version),
      CFBundleIconFile: 'icon.icns',
      CFBundleURLTypes: [{ CFBundleURLName: 'Althar', CFBundleURLSchemes: ['althar'], CFBundleTypeRole: 'Editor' }],
      LSApplicationCategoryType: 'public.app-category.developer-tools',
      NSHighResolutionCapable: true,
      NSHumanReadableCopyright: 'Althar',
      NSMicrophoneUsageDescription: 'Althar listens only while you dictate into a message, and turns what you say into text on this Mac.',
      NSPrincipalClass: 'NSApplication',
    }),
  )
  layOpens(app, version)
  for (const kind of KINDS) {
    const name = `${HELPER}${kind}`
    const bundle = join(contents, 'Frameworks', `${name}.app`, 'Contents')
    mkdirSync(join(bundle, 'MacOS'), { recursive: true })
    cpSync(built.helper, join(bundle, 'MacOS', name))
    chmodSync(join(bundle, 'MacOS', name), 0o755)
    const suffix = kind.replace(/[ ()]/g, '').toLowerCase()
    writeFileSync(
      join(bundle, 'Info.plist'),
      plist({ ...common(name, `${APP_ID}.web${suffix === '' ? '' : `.${suffix}`}`, version), LSUIElement: true }),
    )
  }
}

/** The Developer ID a keychain signs Althar by, out of what `security find-identity -v` says of it: its hash. */
export const developerIdIn = (said: string): string | undefined => /^\s*\d+\) ([0-9A-F]{40}) "Developer ID Application: /m.exec(said)?.[1]

/**
 * Who signs: ALTHAR_MAC_IDENTITY, a Developer ID Application's name or hash; else the one in the keychain CSC_KEYCHAIN names, as a
 * release's job makes one; else nobody (`-`, ad hoc).
 */
export const signer = (): string => {
  const asked = process.env.ALTHAR_MAC_IDENTITY?.trim() ?? ''
  if (asked !== '') return asked
  const keychain = process.env.CSC_KEYCHAIN ?? ''
  if (process.platform !== 'darwin' || keychain === '') return '-'
  const found = developerIdIn(execFileSync('security', ['find-identity', '-v', '-p', 'codesigning', keychain], { encoding: 'utf8' }))
  if (found === undefined) throw new Error(`${keychain} holds no Developer ID Application.`)
  return found
}

const JIT = 'com.apple.security.cs.allow-jit'
const UNSIGNED_MEMORY = 'com.apple.security.cs.allow-unsigned-executable-memory'
const ANY_LIBRARY = 'com.apple.security.cs.disable-library-validation'
const MICROPHONE = 'com.apple.security.device.audio-input'

/**
 * What a program in the app may do under the hardened runtime, by its path in it ('' for the app). Althar's own has no code it
 * writes: dictation's microphone alone. The Node runs V8, which on Intel needs unsigned memory too (apps/desktop's entitlements.ts).
 * It loads the runtime's native addons, signed as Althar is: signed ad hoc nothing has a team to match, so there it may load any.
 * The web helpers run V8 and load CEF, which Althar downloads and didn't sign.
 */
export const entitlementsFor = (inApp: string, adHoc: boolean, arch: string): ReadonlyArray<string> => {
  if (inApp === '') return [MICROPHONE]
  if (inApp === join('Contents', 'Resources', 'node', 'bin', 'node'))
    return [JIT, ...(arch === 'x64' ? [UNSIGNED_MEMORY] : []), ...(adHoc ? [ANY_LIBRARY] : [])]
  if (OPENS.startsWith(`${inApp}/`) && inApp.endsWith('.framework')) return []
  if (inApp.startsWith(join('Contents', 'Frameworks'))) return [JIT, ANY_LIBRARY]
  return []
}

/** Signs the disk image as the app in it is. */
export const signDmg = (dmg: string, identity: string) => {
  const keychain = process.env.CSC_KEYCHAIN ?? ''
  const from = keychain === '' ? [] : ['--keychain', keychain]
  execFileSync('codesign', ['--force', '--sign', identity, '--timestamp', ...from, dmg], { stdio: 'inherit' })
}

/** Signs the app as `identity` ('-' for ad hoc), from the keychain named in CSC_KEYCHAIN where one is, and checks the whole of it. */
export const signApp = (app: string, identity: string, arch: string) => {
  const adHoc = identity === '-'
  // A certificate a runner made for itself has no team to match either (ALTHAR_MAC_NO_TEAM=1, native-package.yml's move).
  const noTeam = adHoc || process.env.ALTHAR_MAC_NO_TEAM === '1'
  const scratch = mkdtempSync(join(tmpdir(), 'althar-sign-'))
  const keychain = process.env.CSC_KEYCHAIN
  const sign = (path: string) => {
    const given = entitlementsFor(relative(app, path), noTeam, arch)
    const file = join(scratch, 'entitlements.plist')
    writeFileSync(file, plist(Object.fromEntries(given.map((name) => [name, true]))))
    execFileSync(
      'codesign',
      [
        '--force',
        '--sign',
        identity,
        '--options',
        'runtime',
        // Apple's clock countersigns a release; an ad hoc signature takes none.
        adHoc ? '--timestamp=none' : '--timestamp',
        ...(adHoc || keychain === undefined || keychain === '' ? [] : ['--keychain', keychain]),
        // Ad hoc, a signature names its app by that one build's own hash, so no other could take its place as an update. A build
        // nobody else opens is named by its id alone instead: a release's requirement names Althar's certificate.
        ...(adHoc && path === app ? ['--requirements', `=designated => identifier "${APP_ID}"`] : []),
        '--entitlements',
        file,
        path,
      ],
      { stdio: ['ignore', 'inherit', 'inherit'] },
    )
  }
  const frameworks = join(app, 'Contents', 'Frameworks')
  // Every program and library in the resources, then the helpers' bundles, then the app round them.
  for (const file of machOFiles(join(app, 'Contents', 'Resources'))) sign(file)
  for (const bundle of readdirSync(frameworks)) sign(join(frameworks, bundle))
  sign(app)
  execFileSync('codesign', ['--verify', '--deep', '--strict', '--verbose=2', app], { stdio: 'inherit' })
}
