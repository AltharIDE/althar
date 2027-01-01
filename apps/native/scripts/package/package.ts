import { execFileSync } from 'node:child_process'
import { appendFileSync, chmodSync, cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { loadEnv } from 'vite-plus'

import { macBuild, wrongArchs } from '../../../desktop/scripts/archs.ts'
import { joinFeeds, refresh, withNeeds } from '../../../desktop/scripts/feed.ts'
import { NOT_NOTARIZING, notarize, notaryAuth } from '../../../desktop/scripts/notarize.ts'
import { agedWords } from '../order/age.ts'
import { beforeAppImage } from './beforeAppImage.ts'
import { layOut, signApp, signDmg, signer } from './mac.ts'
import { assertGlibc, needsOn } from './needs.ts'
import { electronBuilder, nsisOf } from './nsis.ts'
import { buildProgram, buildRuntime, PROFILE, RUNTIME_PROGRAM } from './program.ts'
import { carriedIn, idsIn, lacking } from './runtimes.ts'
import { assertStoreKnown } from './storeKnown.ts'
import { assertResources, buildBundles, description, desktop, productName, stageResources, version } from './stage.ts'
import { assertNames, keepSymbols, stripped, SYMBOLS_ENV } from './symbols.ts'
import { windowsHelper } from './windowsHelper.ts'

/*
 * Packages the native app as Electron's is packaged (apps/desktop/scripts/package.ts), so a person's Althar updates into it: the same
 * app id, names, places and feeds. On macOS, Althar.app as a dmg and a zip with latest-mac.yml; on Linux an AppImage, a deb and an rpm
 * with latest-linux.yml; on Windows the NSIS installer with latest.yml, for the person alone. Each on its own system, into
 * apps/native/out/dist:
 *
 *   bun run package                      # what this system's people install
 *   bun run package --dir                # the app's folder alone, not its installers
 *   bun run package --arch=arm64,x64     # a Mac's, for each processor (each built with its own Rust target)
 *
 * The app's folder is laid out here (stage.ts, mac.ts) and handed to electron-builder prepackaged, which makes the installers and the
 * feeds and puts no Electron in them. CEF is in none: the app fetches it the first time a page opens.
 *
 * It carries the TypeScript runtime, unless ALTHAR_PACKAGE_RUNTIME says `both` or `rust` (runtimes.ts).
 *
 * Signing on macOS: ALTHAR_MAC_IDENTITY, a Developer ID Application's name or hash in the keychain, or the one in the keychain that
 * CSC_KEYCHAIN names; without either the app is signed ad hoc, still hardened, and opens only on the Mac that built it. Notarizing: notarytool's
 * credentials, as Electron's package reads them (notarize.ts). In CI a release needs both, unless `--unsigned` says it is a check. On
 * Windows the installer is unsigned, as Electron's is for now: WINDOWS_SIGNING there says what fills it in, and `windowsSigning` below
 * is the same slot.
 */

const native = join(import.meta.dirname, '..', '..')
const out = join(native, 'out')
const dist = join(out, 'dist')
const mac = process.platform === 'darwin'
const windows = process.platform === 'win32'
const args = process.argv.slice(2)
const folderOnly = args.includes('--dir')
const unsigned = args.includes('--unsigned')
const arches = (args.find((arg) => arg.startsWith('--arch='))?.slice('--arch='.length) ?? process.arch).split(',')
if (!mac && (arches.length > 1 || arches[0] !== process.arch)) throw new Error("Only a Mac's build can be for another processor.")
const ci = process.env.CI === 'true'

const identity = signer()
const auth = mac && identity !== '-' ? notaryAuth(process.env) : null
if (mac && ci && !unsigned && identity === '-')
  throw new Error('A release from CI is signed: give the Developer ID in ALTHAR_MAC_IDENTITY, or its keychain in CSC_KEYCHAIN.')
if (mac && ci && !unsigned && auth === null) throw new Error(NOT_NOTARIZING)

if (ci && !unsigned && process.env.ALTHAR_TRIAL_FAILS !== undefined) throw new Error('ALTHAR_TRIAL_FAILS builds an app nobody can move to.')

if (ci && !unsigned && process.env.ALTHAR_MAC_NO_TEAM !== undefined)
  throw new Error('ALTHAR_MAC_NO_TEAM signs an app for the Mac that built it.')

// Before the hour a release takes: a person must be able to go back to the Electron app.
const lastElectron = ci && !unsigned ? assertStoreKnown() : undefined

const RUST: Readonly<Record<string, string>> = { arm64: 'aarch64-apple-darwin', x64: 'x86_64-apple-darwin' }
const target = process.env.CARGO_TARGET_DIR ?? join(native, 'target')

const env = {
  ...process.env,
  // From apps/desktop/.env too, as the bundle's build reads them.
  ...idsIn(loadEnv('package', desktop, 'ALTHAR_')),
  ...SYMBOLS_ENV,
  ALTHAR_APP_VERSION: version,
  // Where the app sends whoever it can't open a window for (crates/app/src/unopened.rs).
  ...(lastElectron === undefined ? {} : { ALTHAR_LAST_ELECTRON: lastElectron }),
}

/** Builds the app and its web helper for a processor; the folder they are in. Windows' helper is put together after (windowsHelper.ts). */
const buildPrograms = (arch: string) => {
  const cross = arch !== process.arch
  const triple = RUST[arch]
  if (cross && triple === undefined) throw new Error(`A Mac's build is for arm64 or x64, not ${arch}.`)
  const processor = cross ? ['--target', triple ?? ''] : []
  buildProgram(processor, env)
  if (!windows)
    execFileSync('cargo', ['build', '--locked', '--profile', PROFILE, '-p', 'althar-web-helper', ...processor], {
      cwd: native,
      stdio: 'inherit',
      env,
    })
  return join(target, ...(cross ? [triple ?? ''] : []), PROFILE)
}

/** Which runtime it carries. */
const carried = carriedIn(process.env)
const warn = (line: string) => console.warn(`${process.env.GITHUB_ACTIONS === 'true' ? '::warning::' : ''}${line}`)
if (carried !== 'node') for (const line of lacking(env)) warn(line)

/** The runtime in Rust built for a processor, as it ships, its symbols kept beside the app's; none where the package has none. */
const runtimeFor = (arch: string, symbols: string, build: string) => {
  if (carried === 'node') return undefined
  const programs = buildRuntime(arch === process.arch ? undefined : RUST[arch], env)
  named.push({ symbols: keepSymbols(programs, symbols, `${build}-runtime`, 'althar-runtime'), program: join(programs, RUNTIME_PROGRAM) })
  if (process.platform !== 'linux') return join(programs, RUNTIME_PROGRAM)
  // Apart from what cargo built, which it would find changed.
  const ships = join(out, 'programs', RUNTIME_PROGRAM)
  mkdirSync(join(out, 'programs'), { recursive: true })
  cpSync(join(programs, RUNTIME_PROGRAM), ships)
  assertGlibc(ships)
  stripped(ships)
  return ships
}

const build = await electronBuilder()

const resources = join(desktop, 'resources')
/**
 * What goes in here signs the installer and the app on Windows, as WINDOWS_SIGNING says in apps/desktop/scripts/package.ts. The web
 * helper's DLLs are signed with it then, by `signExts` naming those of HELPER_FILES (windowsHelper.ts), or no page opens.
 */
const windowsSigning = {}

/** What the web helper's CEF, once fetched, and GPUI need of a Linux system, by each family's names. */
const DEB = [
  'libxkbcommon0',
  'libxkbcommon-x11-0',
  'libfontconfig1',
  'libvulkan1',
  'libnss3',
  'libgbm1',
  'libasound2 | libasound2t64',
  'libatk1.0-0 | libatk1.0-0t64',
  'libatk-bridge2.0-0 | libatk-bridge2.0-0t64',
  'libcups2 | libcups2t64',
  'libxcomposite1',
  'libxdamage1',
  'libxfixes3',
  'libxrandr2',
  'libpango-1.0-0',
  'libcairo2',
  'xdg-utils',
]
const RPM = [
  'libxkbcommon',
  'libxkbcommon-x11',
  'fontconfig',
  'vulkan-loader',
  'nss',
  'mesa-libgbm',
  'alsa-lib',
  'atk',
  'at-spi2-atk',
  'cups-libs',
  'libXcomposite',
  'libXdamage',
  'libXfixes',
  'libXrandr',
  'pango',
  'cairo',
  'xdg-utils',
]

/** Makes the installers and the feed of a laid-out app. */
const installers = async (prepackaged: string, arch: string) => {
  const project = join(out, 'project')
  mkdirSync(project, { recursive: true })
  writeFileSync(
    join(project, 'package.json'),
    `${JSON.stringify({ name: 'althar', productName, version, description, homepage: 'https://althar.ai', desktopName: 'althar.desktop', main: 'none.js' })}\n`,
  )
  await build({
    projectDir: project,
    prepackaged,
    publish: 'never',
    [arch]: true,
    config: {
      appId: 'dev.althar.app',
      productName,
      copyright: 'Althar',
      directories: { output: dist },
      // Never fetched, as the app is prepackaged: electron-builder asks only that a version is said.
      electronVersion: '44.10.0',
      npmRebuild: false,
      nodeGypRebuild: false,
      publish: [{ provider: 'github', owner: 'AltharIDE', repo: 'althar' }],
      protocols: [{ name: productName, schemes: ['althar'] }],
      ...(mac
        ? {
            mac: {
              target: ['dmg', 'zip'].map((made) => ({ target: made, arch: [arch as 'arm64' | 'x64'] })),
              artifactName: '${productName}-${version}-${arch}-mac.${ext}',
              icon: join(resources, 'icon.icns'),
              identity: null,
            },
            dmg: { sign: false, artifactName: '${productName}-${version}-${arch}.${ext}' },
          }
        : windows
          ? {
              win: { target: [{ target: 'nsis', arch: ['x64'] }], icon: join(resources, 'icons', 'cobalt.png'), ...windowsSigning },
              nsis: nsisOf(productName),
            }
          : {
              linux: {
                target: ['AppImage', 'deb', 'rpm'],
                executableName: 'althar',
                icon: join(resources, 'icons', 'cobalt.png'),
                category: 'Development',
                maintainer: 'Althar <hello@althar.ai>',
                synopsis: 'Run software projects with AI coding agents',
                description: 'Althar is an environment for running software projects with AI coding agents.',
                syncDesktopName: true,
              },
              deb: {
                appArmorProfile: join(import.meta.dirname, 'apparmor-profile'),
                depends: DEB,
                recommends: ['libglib2.0-bin', 'mesa-vulkan-drivers', 'gnome-keyring | kwallet6 | kwallet'],
              },
              rpm: { depends: RPM, fpm: ['--rpm-tag', 'Recommends: gnome-keyring', '--rpm-tag', 'Recommends: mesa-vulkan-drivers'] },
            }),
    },
  })
}

rmSync(out, { recursive: true, force: true })
// Windows' program isn't laid out by the list. On a runner, said beside the run too.
const aged = windows ? undefined : agedWords()
if (aged !== undefined) warn(aged)
buildBundles()
const macFeeds: Array<string> = []
const named: Array<{ readonly symbols: string; readonly program: string }> = []
for (const arch of arches) {
  const programs = buildPrograms(arch)
  // What names a crash of this very build, beside the packages and in none of them.
  const made = `${productName}-${version}-${process.platform}-${arch}`
  const symbols = keepSymbols(programs, join(out, 'symbols'), made)
  named.push({ symbols, program: join(programs, windows ? 'althar-native.exe' : 'althar-native') })
  const runtime = runtimeFor(arch, join(out, 'symbols'), made)
  if (mac) {
    const made = macBuild(productName, version, arch)
    const app = join(dist, made.folder, `${productName}.app`)
    await stageResources(join(app, 'Contents', 'Resources'), arch, runtime)
    layOut(
      app,
      { program: join(programs, 'althar-native'), helper: join(programs, 'althar-web-helper'), icon: join(resources, 'icon.icns') },
      version,
    )
    const { read, wrong } = wrongArchs(app, arch)
    if (wrong.length > 0) throw new Error(`Programs for another processor than ${arch}: ${wrong.map(({ path }) => path).join(', ')}`)
    process.stdout.write(`Every one of the ${read} Mach-O files is for ${arch}.\n`)
    signApp(app, identity, arch)
    if (auth !== null) notarize(app, auth, join(out, 'notary'))
    process.stdout.write(`${app}\n`)
    if (folderOnly) continue
    await installers(app, arch)
    const dmg = join(dist, made.dmg)
    const feed = join(dist, 'latest-mac.yml')
    if (identity !== '-') signDmg(dmg, identity)
    if (auth !== null) notarize(dmg, auth, join(out, 'notary'))
    refresh(feed, dmg)
    // The next processor's feed is written over this one.
    macFeeds.push(readFileSync(feed, 'utf8'))
    const zip = join(dist, made.zip)
    // What the next update's difference is told by: a release carries it beside the zip.
    if (!existsSync(`${zip}.blockmap`)) throw new Error(`The packages are missing ${made.zip}.blockmap`)
    process.stdout.write(`${dmg}\n${zip}\n${zip}.blockmap\n`)
  } else {
    const app = join(dist, windows ? 'win-unpacked' : 'linux-unpacked')
    await stageResources(join(app, 'resources'), arch, runtime)
    if (windows) {
      cpSync(join(programs, 'althar-native.exe'), join(app, 'Althar.exe'))
      windowsHelper(app, PROFILE, env)
    } else {
      for (const [built, name] of [
        ['althar-native', 'althar'],
        ['althar-web-helper', 'althar-web-helper'],
      ] as const) {
        cpSync(join(programs, built), join(app, name))
        assertGlibc(join(app, name))
        stripped(join(app, name))
        chmodSync(join(app, name), 0o755)
      }
      writeFileSync(join(app, 'resources', 'before.sh'), beforeAppImage(lastElectron))
    }
    process.stdout.write(`${app}\n`)
    if (folderOnly) continue
    await installers(app, arch)
    // What the installers were made of, as electron-builder left it.
    assertResources(join(app, 'resources'), arch)
    const wanted = windows ? [`-setup.exe`, `-setup.exe.blockmap`, 'latest.yml'] : ['.AppImage', '.deb', '.rpm', 'latest-linux.yml']
    const names = readdirSync(dist)
    for (const end of wanted) {
      const name = names.find((one) => one.endsWith(end) || one === end.replace('.yml', `-${arch}.yml`))
      if (name === undefined) throw new Error(`The packages are missing ${end}`)
      process.stdout.write(`${join(dist, name)}\n`)
      if (end.endsWith('.yml'))
        writeFileSync(join(dist, name), withNeeds(readFileSync(join(dist, name), 'utf8'), needsOn(process.platform)))
    }
  }
}
if (mac && !folderOnly) {
  const feed = join(dist, 'latest-mac.yml')
  writeFileSync(feed, withNeeds(joinFeeds(macFeeds), needsOn(process.platform)))
  if (!existsSync(feed)) throw new Error('The packages are missing latest-mac.yml')
  process.stdout.write(`${feed}\n`)
}
// Said before the symbols are read, so that a runner tries the packages even where those name nothing (native-package.yml).
if (process.env.GITHUB_OUTPUT !== undefined) appendFileSync(process.env.GITHUB_OUTPUT, 'made=true\n')
for (const { symbols, program } of named) assertNames(symbols, program)
