import { execFileSync } from 'node:child_process'
import { chmodSync, cpSync, existsSync, globSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, isAbsolute, join, relative, sep } from 'node:path'
import { pathToFileURL } from 'node:url'

import { build } from 'electron-builder'

import { adapterPatchFor, applyAdapterPatch, assertAdapterPatched } from './adapterPatch.ts'
import { LIPO_ARCH, macBuild, wrongArchs } from './archs.ts'
import { ADAPTERS, assertNoAgentPrograms, binariesFor, NATIVE, pruneAgentPrograms, prunePrebuilds, speechPackage } from './binaries.ts'
import { entitlementsFor } from './entitlements.ts'
import { joinFeeds, refresh } from './feed.ts'
import { assertNoWorldWritable, closeWrites } from './modes.ts'
import { fetchNode, NODE_IN_APP, nodeProgram } from './node.ts'
import { NOT_NOTARIZING, notarize, notaryAuth } from './notarize.ts'
import { NOTICES, writeNotices } from './notices.ts'

/*
 * Packages the desktop app from a build made with `bun run build:package`
 * (so without the end-to-end tests' hooks): on macOS, Althar.app, signed with
 * Althar's Developer ID under the hardened runtime and notarized where the
 * credentials are given, as a dmg and a zip with latest-mac.yml; on Linux,
 * an AppImage, deb and rpm, with latest-linux.yml for AppImage updates; on
 * Windows, an NSIS installer for x64 that installs for the person alone,
 * with no administrator's prompt, with latest.yml for its updates. All
 * artifacts go to out/dist (ADR-024). The bundles hold
 * everything but the agent adapters, which run as processes of their own and
 * are found in node_modules, so the app is staged with the bundles, the
 * icons, the menu bar's pictures, and a flat install of the adapters, the
 * speech engine and the updater alone, with the packages that carry the agents' own binaries
 * pinned to the versions the workspace runs, so the app ships what dev and
 * CI tested. Electron comes from the copy already installed, at the version
 * the app is tested on. The adapters run on a Node the app ships in its
 * resources (ADR-033, scripts/node.ts), as Althar's binary doesn't run as
 * Node: its `runAsNode` fuse is off.
 *
 * A Mac build is for one processor, this Mac's unless `--arch=arm64,x64`
 * names others: each is staged, packaged and checked on its own, with its
 * own Electron, Node, agents and speech engine, and every Mach-O file in it
 * is read with lipo, so a build with a program for the other processor
 * fails. Two builds' latest-mac.yml are joined into one, which the updater
 * picks its own Mac's packages from. One universal app would hold every
 * binary twice, about double the size.
 *
 * Signing: every executable in the app is signed on its own, deepest first,
 * with the hardened runtime and a secure timestamp, and given only the
 * entitlements it needs (scripts/entitlements.ts). The identity is ALTHAR_MAC_IDENTITY;
 * else, given CSC_LINK and CSC_KEY_PASSWORD (the certificate and its key as
 * a base64 .p12), the Developer ID electron-builder finds in the keychain of
 * its own it makes of them; else Althar's Developer ID where a keychain has
 * it: in CI, the keychain the release workflow made of the certificate
 * (CSC_KEYCHAIN). Without any, or
 * with ALTHAR_MAC_IDENTITY=-, the app is signed ad hoc, still hardened, and
 * opens only on the Mac that built it; in CI that, or a release without
 * Apple's notary credentials, fails instead. On Linux it makes an AppImage,
 * deb and rpm on the platform it runs on. The staged app includes the agent
 * adapters, speech engine and updater at the versions the workspace runs,
 * so the packages carry what dev and CI tested. On Windows it makes the
 * installer, unsigned for now: see `WINDOWS_SIGNING` below.
 */

const desktop = join(import.meta.dirname, '..')
const out = join(desktop, 'out')
const mac = process.platform === 'darwin'
const windows = process.platform === 'win32'
// Each system's packages are built on it: electron-builder has no deb, rpm or AppImage off Linux, and left to it the three-package check below would fail without saying why.
if (!mac && !windows && process.platform !== 'linux')
  throw new Error(`Althar is packaged on macOS, Windows or Linux, not on ${process.platform}.`)
// Windows is x64 alone for now, which Windows on ARM runs emulated.
if (windows && process.arch !== 'x64') throw new Error(`The Windows installer is built for x64, not ${process.arch}.`)
// Windows and Linux are packaged for the machine's processor; a Mac for those --arch names, this one's by default. Apple silicon cross-builds the Intel app.
const asked = process.argv
  .slice(2)
  .find((arg) => arg.startsWith('--arch='))
  ?.slice('--arch='.length)
const arches = asked === undefined ? [process.arch] : asked.split(',')
if (!mac && asked !== undefined && asked !== process.arch)
  throw new Error(`Only a Mac build can be for another processor than this machine's.`)
for (const arch of arches) if (mac && LIPO_ARCH[arch] === undefined) throw new Error(`A Mac build is for arm64 or x64, not ${arch}.`)
/** The processors a Mac build is for, as electron-builder names them; checked below, before anything is packaged. */
type MacArch = 'arm64' | 'x64'
const dist = join(out, 'dist')
const resources = join(desktop, 'resources')
const own = JSON.parse(readFileSync(join(desktop, 'package.json'), 'utf8')) as {
  readonly productName: string
  readonly version: string
  readonly description: string
  readonly dependencies: Record<string, string>
}

/** Althar's Developer ID Application certificate, by the name electron-builder finds it by. */
const ALTHAR_IDENTITY = 'Balazs Otakomaiya (59A9XM7G7P)'
/** Where updates come from: the repository's GitHub Releases (ADR-024). */
const RELEASES = { provider: 'github', owner: 'AltharIDE', repo: 'althar' } as const

/**
 * The packages that name the agents' own programs, by the adapter that brings each: pinned at the versions the workspace
 * runs, so the program Althar downloads on first use (pinned from the same lockfile) is the one its adapter was built for.
 */
const BINARIES: Record<string, string> = {
  '@openai/codex': '@agentclientprotocol/codex-acp',
  '@anthropic-ai/claude-agent-sdk': '@agentclientprotocol/claude-agent-acp',
}

/*
 * WINDOWS_SIGNING: the slot for signing the Windows app and its installer
 * (DEV-78 left it unsigned; SmartScreen warns until it is signed). Fill in
 * `win` below with one of these, and release.yml's skipped "Sign" step
 * says which secrets the release environment then needs:
 *
 *   Azure Artifact Signing (Trusted Signing): `azureSignOptions: { publisherName,
 *   endpoint, codeSigningAccountName, certificateProfileName }`, from
 *   ALTHAR_WIN_PUBLISHER, ALTHAR_WIN_SIGNING_ENDPOINT, ALTHAR_WIN_SIGNING_ACCOUNT
 *   and ALTHAR_WIN_SIGNING_PROFILE, with AZURE_TENANT_ID, AZURE_CLIENT_ID and
 *   AZURE_CLIENT_SECRET in the environment for electron-builder to sign in with.
 *
 *   An OV certificate as a .pfx: WIN_CSC_LINK (base64) and WIN_CSC_KEY_PASSWORD,
 *   which electron-builder reads itself, and `signtoolOptions: { publisherName }`.
 *
 * Either way the publisher's name goes into app-update.yml, and from then on
 * the updater installs only an update signed by it; an unsigned app's
 * updater checks no signature, so the first signed release reaches it too.
 * electron-builder signs before it writes latest.yml, so the feed needs no
 * refreshing as the Mac's does.
 */

/** In CI (GitHub Actions sets CI=true), a release is signed and notarized, or it fails. */
const ci = process.env.CI === 'true'

/**
 * Who signs: the identity asked for; else, given a certificate in CSC_LINK,
 * whichever Developer ID electron-builder finds in the keychain it imports
 * it into (undefined); else Althar's where this Mac's keychain has it; else
 * nobody in particular ('-', ad hoc). electron-builder takes a certificate's
 * name without its kind.
 */
const signer = (): string | undefined => {
  const asked = process.env.ALTHAR_MAC_IDENTITY?.trim()
  if (asked !== undefined && asked !== '') return asked.replace(/^Developer ID Application:\s*/, '')
  if (process.env.CSC_LINK !== undefined && process.env.CSC_LINK !== '') return undefined
  const found = execFileSync('security', ['find-identity', '-v', '-p', 'codesigning'], { encoding: 'utf8' })
  if (found.includes(`Developer ID Application: ${ALTHAR_IDENTITY}`)) return ALTHAR_IDENTITY
  if (ci) throw new Error('Nothing to sign with: in CI, give the Developer ID certificate as CSC_LINK and CSC_KEY_PASSWORD.')
  process.stdout.write(`This Mac's keychain has no Developer ID Application: ${ALTHAR_IDENTITY}, so the app is signed ad hoc.\n`)
  return '-'
}
const identity = mac ? signer() : undefined
const adHoc = mac && identity === '-'
if (mac && ci && adHoc) throw new Error('A release from CI is signed with a Developer ID, not ad hoc.')
const auth = mac && !adHoc ? notaryAuth(process.env) : null
if (mac && ci && auth === null) throw new Error(NOT_NOTARIZING)
if (mac && !adHoc && auth === null) process.stdout.write(`${NOT_NOTARIZING}\n`)

const require = createRequire(import.meta.url)
const versionAt = (path: string) => (JSON.parse(readFileSync(path, 'utf8')) as { readonly version: string }).version

/**
 * A package's version as the workspace has it, found from the adapter that
 * depends on it, as Node would find it: what dev and CI run. By the folders
 * Node looks in, since not every package lets its package.json be resolved.
 */
const installed = (name: string, adapter: string) => {
  const folders = createRequire(require.resolve(`${adapter}/package.json`)).resolve.paths(name) ?? []
  const found = folders.map((folder) => join(folder, name, 'package.json')).find((path) => existsSync(path))
  if (found === undefined) throw new Error(`The workspace has no ${name} for ${adapter}`)
  return versionAt(found)
}
const pinnedFor = (arch: string) => ({
  ...Object.fromEntries(Object.entries(BINARIES).map(([name, adapter]) => [name, installed(name, adapter)])),
  // The speech engine's binaries for this platform, at the version of the engine itself, which names them only as ^ ranges.
  [speechPackage(process.platform, arch)]: own.dependencies['sherpa-onnx-node'] ?? '',
})

/** Where a package is, found from the package.json at `from` as Node would: by the folders Node looks in. */
const folderOf = (stage: string, from: string, name: string) => {
  const found = (createRequire(from).resolve.paths(name) ?? [])
    .map((folder) => join(folder, name))
    .find((path) => {
      const inside = relative(stage, path)
      return !isAbsolute(inside) && inside !== '..' && !inside.startsWith(`..${sep}`) && existsSync(join(path, 'package.json'))
    })
  if (found === undefined) throw new Error(`The package has no ${name}, found from ${relative(stage, from)}`)
  return found
}

/** The Claude adapter, in the staged and the packaged app. */
const CLAUDE_ADAPTER = join('node_modules', '@agentclientprotocol', 'claude-agent-acp')

rmSync(out, { recursive: true, force: true })

const assertPlatformBinaries = (app: string, arch: string) => {
  for (const binary of binariesFor(process.platform, arch)) {
    const parent = folderOf(app, join(app, 'package.json'), binary.parent)
    const program = join(folderOf(app, join(parent, 'package.json'), binary.name), binary.file)
    if (!existsSync(program)) throw new Error(`The package is missing ${relative(app, program)}`)
  }
}

/** That the packaged app has the licences of what it is made with. */
const assertNotices = (app: string) => {
  if (!existsSync(join(app, NOTICES))) throw new Error(`The package is missing ${NOTICES}`)
}

/** The app, staged for a processor in out/stage/<arch>, with that processor's binaries. */
const stageFor = (arch: string) => {
  const stage = join(out, 'stage', arch)
  const pinned = pinnedFor(arch)
  mkdirSync(stage, { recursive: true })
  cpSync(join(desktop, 'dist'), join(stage, 'dist'), { recursive: true, filter: (path) => !path.endsWith('.map') })
  cpSync(join(resources, 'icons'), join(stage, 'resources', 'icons'), { recursive: true, filter: (path) => !path.endsWith('.md') })
  cpSync(join(resources, 'tray'), join(stage, 'resources', 'tray'), { recursive: true })
  writeFileSync(
    join(stage, 'package.json'),
    `${JSON.stringify(
      {
        name: 'althar',
        productName: own.productName,
        version: own.version,
        description: own.description,
        homepage: 'https://althar.ai',
        // Electron uses this as the window's app_id/WM_CLASS on Linux; kept the .desktop file's name, so windows associate with the entry.
        desktopName: 'althar.desktop',
        type: 'module',
        main: 'dist/main/main.js',
        dependencies: Object.fromEntries([...ADAPTERS, ...NATIVE].map((name) => [name, own.dependencies[name]])),
        overrides: pinned,
      },
      null,
      2,
    )}\n`,
  )
  // npm, for a flat node_modules the adapters' own lookups find their way through, with the optional packages of the processor asked for. On Windows npm is npm.cmd, which only a shell runs.
  execFileSync(
    windows ? 'npm.cmd' : 'npm',
    ['install', '--omit=dev', '--no-audit', '--no-fund', '--no-package-lock', `--os=${process.platform}`, `--cpu=${arch}`],
    { cwd: stage, stdio: 'inherit', shell: windows },
  )
  // This install is npm's, which skips bun's patches: the Claude adapter's is applied here, or the app would not get plan usage before a turn's first figure.
  applyAdapterPatch(
    join(stage, CLAUDE_ADAPTER),
    adapterPatchFor(join(desktop, '..', '..'), own.dependencies['@agentclientprotocol/claude-agent-acp']),
  )
  prunePrebuilds(stage, process.platform, arch)
  // The agents' own programs, which npm installed with their adapters: they come on first use, pinned, and never ship.
  pruneAgentPrograms(stage)
  // node-pty's helper that starts a shell comes from the registry without leave to run, so no terminal would open; it is given it here.
  for (const helper of globSync('node_modules/node-pty/prebuilds/*/spawn-helper', { cwd: stage })) chmodSync(join(stage, helper), 0o755)
  for (const [name, version] of Object.entries(pinned)) {
    const staged = versionAt(join(stage, 'node_modules', name, 'package.json'))
    if (staged !== version) throw new Error(`The package has ${name} ${staged}, but the workspace runs ${version}`)
  }

  assertPlatformBinaries(stage, arch)
  assertNoAgentPrograms(stage)
  // The licences of what is in it, bundled or beside it, from the maps the build left in dist: no licence that may not ship gets past.
  writeNotices(stage, join(desktop, 'dist'))
  return stage
}

/*
 * electron-builder gives every executable but Althar's own binary the same
 * entitlements. This signs as it would, with @electron/osx-sign, but gives
 * each its own.
 */
const osxSign = createRequire(createRequire(require.resolve('electron-builder')).resolve('app-builder-lib')).resolve('@electron/osx-sign')
type SignOptions = { readonly app: string; readonly optionsForFile?: (file: string) => Record<string, unknown> }
const signEach = (arch: string) => async (options: SignOptions) => {
  const { signAsync } = (await import(pathToFileURL(osxSign).href)) as { signAsync: (options: SignOptions) => Promise<void> }
  await signAsync({
    ...options,
    optionsForFile: (file) => ({
      ...options.optionsForFile?.(file),
      entitlements: [...entitlementsFor(relative(options.app, file), adHoc, arch)],
    }),
  })
}

const electron = dirname(require.resolve('electron/package.json'))
// Electron's own installer is idempotent: it fetches the binary where it is missing and leaves a complete install alone. It runs every time, because bun can install Electron without its postinstall, and a partial extraction can leave the metadata (path.txt, dist/version) without the executable.
execFileSync(process.execPath, ['install.js'], { cwd: electron, stdio: 'inherit' })
const electronVersion = readFileSync(join(electron, 'dist', 'version'), 'utf8').trim()

/** The installed Electron for this machine's processor; for the other, none, and electron-builder fetches the same version's build for it, checked against Electron's digests. */
const electronFor = (arch: string): { readonly electronDist?: string } =>
  arch === process.arch ? { electronDist: join(electron, 'dist') } : {}

/** Each Mac build's latest-mac.yml, as electron-builder wrote it and stapling refreshed it, joined into one once all are made. */
const macFeeds: Array<string> = []

for (const arch of arches) {
  const stage = stageFor(arch)
  // Kept beside the workspace's packages, so it is fetched once, not for every package.
  const node = await fetchNode(join(desktop, 'node_modules', '.cache', 'althar-node'), process.platform, arch)
  const made = macBuild(own.productName, own.version, arch)

  await build({
    projectDir: stage,
    // Packages are made here; they reach GitHub only through the release workflow, as a draft.
    publish: 'never',
    config: {
      appId: 'dev.althar.app',
      productName: own.productName,
      copyright: 'Althar',
      directories: { output: dist },
      electronVersion,
      ...electronFor(arch),
      // Plain files: the adapters run their own binaries, which can't be started from inside an archive.
      asar: false,
      npmRebuild: false,
      nodeGypRebuild: false,
      /*
       * Nothing may run Althar's binary as Node, or steer it through
       * NODE_OPTIONS or the inspector (ADR-033): the adapters run on the Node
       * the app ships, and need none of these.
       */
      electronFuses: { runAsNode: false, enableNodeOptionsEnvironmentVariable: false, enableNodeCliInspectArguments: false },
      files: ['**/*'],
      // On Linux, Electron's files come out of its zip as 0666 and 0777, so the packages would let any local user replace the program: closed before they are made from the unpacked app.
      ...(mac || windows ? {} : { afterPack: (context: { readonly appOutDir: string }) => closeWrites(context.appOutDir) }),
      // The Node the adapters run on, with its license: `resources/node/bin/node` (node.exe on Windows), where the window's process names it to the runtime.
      extraResources: [{ from: node, to: NODE_IN_APP, filter: [`bin/${nodeProgram(process.platform)}`, 'LICENSE'] }],
      // The provider written into app-update.yml and the platform's latest*.yml feed; publication itself stays in the release workflow.
      publish: [RELEASES],
      // Links that open Althar (althar://, the phone app's scheme too), named in the Mac app's Info.plist and the Linux packages'
      // desktop file, so the system hands Althar its links. Windows' installer names none of itself: resources/installer.nsh
      // does, below, and the app as it starts (src/main/windows/appLinks.ts).
      protocols: [{ name: own.productName, schemes: ['althar'] }],
      ...(mac
        ? {
            mac: {
              target: [
                { target: 'dmg', arch: [arch as MacArch] },
                { target: 'zip', arch: [arch as MacArch] },
              ],
              // With the processor in every name, x64's too, which electron-builder would leave out: the updater tells its Mac's from them.
              artifactName: '${productName}-${version}-${arch}-mac.${ext}',
              icon: join(resources, 'icon.icns'),
              category: 'public.app-category.developer-tools',
              ...(identity === undefined ? {} : { identity }),
              hardenedRuntime: true,
              gatekeeperAssess: false,
              sign: signEach(arch),
              notarize: false,
              extendInfo: {
                NSMicrophoneUsageDescription:
                  'Althar listens only while you dictate into a message, and turns what you say into text on this Mac.',
                ElectronSquirrelPreventDowngrades: true,
              },
            },
            dmg: { sign: !adHoc, artifactName: '${productName}-${version}-${arch}.${ext}' },
            afterSign: (context) => {
              if (auth !== null)
                notarize(join(context.appOutDir, `${context.packager.appInfo.productFilename}.app`), auth, join(out, 'notary'))
            },
          }
        : windows
          ? {
              win: {
                target: [{ target: 'nsis', arch: ['x64'] }],
                icon: join(resources, 'icons', 'cobalt.png'),
                // WINDOWS_SIGNING: `azureSignOptions` or `signtoolOptions` go here (see above).
              },
              nsis: {
                // One click, for the person alone, in %LOCALAPPDATA%\Programs\althar: no administrator's prompt, and no choices to make.
                oneClick: true,
                perMachine: false,
                allowElevation: false,
                createStartMenuShortcut: true,
                shortcutName: own.productName,
                // A name with no spaces, which GitHub would turn into dots on upload, away from the name latest.yml gives it.
                artifactName: '${productName}-${version}-x64-setup.${ext}',
                // The althar:// scheme named as Althar installs, and taken away as it uninstalls (not as it updates).
                include: join(resources, 'installer.nsh'),
              },
            }
          : {
              linux: {
                target: ['AppImage', 'deb', 'rpm'],
                icon: join(resources, 'icons', 'cobalt.png'),
                category: 'Development',
                maintainer: 'Althar <hello@althar.ai>',
                synopsis: 'Run software projects with AI coding agents',
                description: 'Althar is an environment for running software projects with AI coding agents.',
                syncDesktopName: true,
              },
              // gdbus, which asks the session bus whether the desktop shows a tray (main/edge/edge.ts, `findTray`): Debian ships it apart
              // from GLib itself. Fedora's glib2, which GTK brings, has it; an AppImage takes what the system has.
              deb: { recommends: ['libappindicator3-1', 'libglib2.0-bin', 'gnome-keyring | kwallet6 | kwallet'] },
              rpm: { fpm: ['--rpm-tag', 'Recommends: gnome-keyring'] },
            }),
    },
  })

  if (mac) {
    const dmg = join(dist, made.dmg)
    const feed = join(dist, 'latest-mac.yml')
    if (auth !== null) {
      notarize(dmg, auth, join(out, 'notary'))
      refresh(feed, dmg)
    }
    const app = join(dist, made.folder, `${own.productName}.app`)
    for (const path of [app, dmg, join(dist, made.zip), feed]) if (!existsSync(path)) throw new Error(`The package is missing ${path}`)
    // What ships, not only what was staged.
    const packaged = join(app, 'Contents', 'Resources', 'app')
    assertAdapterPatched(join(packaged, CLAUDE_ADAPTER))
    assertPlatformBinaries(packaged, arch)
    assertNoAgentPrograms(packaged)
    assertNotices(packaged)
    const { read, wrong } = wrongArchs(app, arch)
    if (wrong.length > 0)
      throw new Error(
        `The ${arch} app holds programs for another processor:\n${wrong.map(({ path, archs }) => `  ${path}: ${archs.join(' ')}`).join('\n')}`,
      )
    process.stdout.write(`\nEvery one of the ${read} Mach-O files in the ${arch} app has ${LIPO_ARCH[arch]}.\n`)
    // The next build writes a feed of its own over this one.
    macFeeds.push(readFileSync(feed, 'utf8'))
    process.stdout.write(`${app}\n${dmg}\n${join(dist, made.zip)}\n`)
  }
}

if (mac) {
  const feed = join(dist, 'latest-mac.yml')
  writeFileSync(feed, joinFeeds(macFeeds))
  process.stdout.write(`${feed}\n`)
} else if (windows) {
  const installer = join(dist, `${own.productName}-${own.version}-x64-setup.exe`)
  const node = join(dist, 'win-unpacked', 'resources', NODE_IN_APP, 'bin', nodeProgram('win32'))
  for (const path of [installer, `${installer}.blockmap`, join(dist, 'latest.yml'), node])
    if (!existsSync(path)) throw new Error(`The package is missing ${path}`)
  // What ships, not only what was staged.
  const packaged = join(dist, 'win-unpacked', 'resources', 'app')
  assertAdapterPatched(join(packaged, CLAUDE_ADAPTER))
  assertPlatformBinaries(packaged, 'x64')
  assertNoAgentPrograms(packaged)
  assertNotices(packaged)
  process.stdout.write(`\n${installer}\n${installer}.blockmap\n${join(dist, 'latest.yml')}\n`)
} else {
  const made = readdirSync(dist).filter((name) => /\.(AppImage|deb|rpm)$/.test(name))
  if (made.length < 3) throw new Error(`The packages are missing: only ${made.length} were made (${made.join(', ')})`)
  const feed = join(dist, 'latest-linux.yml')
  if (!existsSync(feed)) throw new Error(`The package is missing ${feed}`)
  // What ships, not only what was staged: the unpacked app (linux-unpacked, or linux-arm64-unpacked) the packages are made from.
  const unpacked = readdirSync(dist).filter((name) => /^linux(-\w+)?-unpacked$/.test(name))
  if (unpacked.length === 0) throw new Error(`The package is missing the unpacked app in ${dist}`)
  for (const name of unpacked) {
    const packaged = join(dist, name, 'resources', 'app')
    assertAdapterPatched(join(packaged, CLAUDE_ADAPTER))
    assertPlatformBinaries(packaged, process.arch)
    assertNoAgentPrograms(packaged)
    assertNoWorldWritable(join(dist, name))
    assertNotices(packaged)
  }
  for (const name of made) process.stdout.write(`${join(dist, name)}\n`)
  process.stdout.write(`${feed}\n`)
}
