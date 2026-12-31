import { execFileSync } from 'node:child_process'
import { chmodSync, cpSync, existsSync, globSync, mkdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join, relative } from 'node:path'

import { adapterPatchFor, applyAdapterPatch, assertAdapterPatched } from '../../../desktop/scripts/adapterPatch.ts'
import {
  ADAPTERS,
  assertNoAgentPrograms,
  binariesFor,
  NATIVE,
  pruneAgentPrograms,
  prunePrebuilds,
  speechPackage,
} from '../../../desktop/scripts/binaries.ts'
import { fetchNode, NODE_IN_APP, nodeProgram } from '../../../desktop/scripts/node.ts'
import { NOTICES } from '../../../desktop/scripts/notices.ts'
import { writeNotices } from './notices.ts'
import { RUNTIME_PROGRAM } from './program.ts'
import { BUNDLES_OWN, type Carried, carriedIn, reached } from './runtimes.ts'

/*
 * What a packaged native Althar carries beside its program (crates/shell/src/resources.rs finds it): the runtime, dictation's and the
 * computer's processes as apps/desktop builds them for a package, what web content injects, the Node they all run on, and a flat
 * install of the packages they load: the agents' adapters, the terminals' node-pty, sharp, the speech engine and the computer's
 * driver, each pinned at the version the workspace runs, as Electron's package carries them (apps/desktop/scripts/package.ts).
 * CEF isn't among them: it comes the first time a page opens. The runtime in Rust goes beside the bundle, or in its place, where
 * the build is asked for it (runtimes.ts).
 */

const root = join(import.meta.dirname, '..', '..', '..', '..')
export const desktop = join(root, 'apps', 'desktop')
const native = join(root, 'apps', 'native')
const windows = process.platform === 'win32'

const own = JSON.parse(readFileSync(join(desktop, 'package.json'), 'utf8')) as {
  readonly productName: string
  readonly version: string
  readonly description: string
  readonly dependencies: Record<string, string>
}
export const { productName, version, description } = own

const carried = carriedIn(process.env)

/**
 * The app's packages, less Electron's own updater, as the native app has its own (crates/shell/src/updates), and less what a
 * bundle that isn't there would load.
 */
const PACKAGES = [...ADAPTERS, ...NATIVE].filter(
  (name) => name !== 'electron-updater' && (carried !== 'rust' || !BUNDLES_OWN.includes(name)),
)

/** The packages that name the agents' own programs, by the adapter that brings each, pinned as Electron's package pins them. */
const PINNED: Record<string, string> = {
  '@openai/codex': '@agentclientprotocol/codex-acp',
  '@anthropic-ai/claude-agent-sdk': '@agentclientprotocol/claude-agent-acp',
}

/** The processes' bundles in `dist`: `assets` holds the chunks they share. */
const BUNDLES = ['runtime', 'speech', 'computer', 'assets', 'overlay', 'viewer']

/** The TypeScript runtime's entry: what a package with the Rust in its place leaves out, with every chunk only it loads. */
const BUNDLE = 'runtime/runtime.js'
/** What the app runs on Node all the same: dictation, the computer, and what a report says of the agents (`runtime/agents.js`). */
const ENTRIES = ['runtime/agents.js', 'speech/speech.js', 'computer/worker.js']

/** What a package has besides its packages and its Node, by which runtime it carries. */
const filesOf = (carries: Carried): ReadonlyArray<string> => [
  ...(carries === 'rust' ? [] : [BUNDLE]),
  ...(carries === 'node' ? [] : [`runtime/${RUNTIME_PROGRAM}`]),
  ...ENTRIES,
  'overlay/overlay.js',
  'overlay/diagram.js',
  'viewer/index.html',
]

const CLAUDE_ADAPTER = join('node_modules', '@agentclientprotocol', 'claude-agent-acp')

const versionAt = (path: string) => (JSON.parse(readFileSync(path, 'utf8')) as { readonly version: string }).version

/** The folder of `name`, found from the package.json at `from` by the folders Node looks in. */
const folderOf = (from: string, name: string) => {
  const found = (createRequire(from).resolve.paths(name) ?? [])
    .map((folder) => join(folder, name))
    .find((path) => existsSync(join(path, 'package.json')))
  if (found === undefined) throw new Error(`No ${name}, found from ${from}`)
  // Bun installs each package behind a link: what it depends on is found from where it really is.
  return realpathSync(found)
}

/** Builds the processes' bundles afresh, as a package has them: without the end-to-end tests' hooks. */
export const buildBundles = () => {
  for (const name of BUNDLES) rmSync(join(desktop, 'dist', name), { recursive: true, force: true })
  for (const args of [
    ['vite.node.config.ts', '--mode', 'package'],
    ['vite.overlay.config.ts'],
    ['vite.ground.config.ts'],
    ['vite.chip.config.ts'],
  ])
    execFileSync('bunx', ['vp', 'build', '--config', ...args], { cwd: desktop, stdio: 'inherit', shell: windows })
  // The app's own beside them: what draws its diagrams, and the page that shows a file.
  for (const config of ['vite.diagram.config.ts', 'vite.viewer.config.ts'])
    execFileSync('bunx', ['vp', 'build', '--config', config], { cwd: native, stdio: 'inherit', shell: windows })
}

/** Fails where the resources lack a program for this processor, or carry an agent's own, which comes on first use. */
export const assertResources = (resources: string, arch: string) => {
  assertAdapterPatched(join(resources, CLAUDE_ADAPTER))
  for (const binary of binariesFor(process.platform, arch)) {
    const parent = folderOf(join(resources, 'package.json'), binary.parent)
    const program = join(folderOf(join(parent, 'package.json'), binary.name), binary.file)
    if (!program.startsWith(realpathSync(resources)) || !existsSync(program))
      throw new Error(`The package has no ${binary.name}'s ${binary.file}`)
  }
  for (const name of filesOf(carried)) if (!existsSync(join(resources, name))) throw new Error(`The package has no ${name}`)
  if (carried === 'rust' && existsSync(join(resources, BUNDLE))) throw new Error('The package has the runtime it leaves out')
  if (!existsSync(join(resources, NODE_IN_APP, 'bin', nodeProgram(process.platform)))) throw new Error('The package has no Node')
  if (!existsSync(join(resources, NOTICES))) throw new Error('The package has no notices of what it is made with')
  assertNoAgentPrograms(resources)
}

/** Lays the resources out in `resources` for a processor, with the runtime in Rust built for it where the package carries it. */
export const stageResources = async (resources: string, arch: string, runtime?: string) => {
  mkdirSync(resources, { recursive: true })
  const dist = join(desktop, 'dist')
  // With no bundle, none of what it alone loads: of the shared chunks and the runtime's own folder, what the others reach.
  const kept = carried === 'rust' ? reached(dist, ENTRIES) : undefined
  const ships = (path: string) => {
    if (path.endsWith('.map')) return false
    const at = relative(dist, path).replaceAll('\\', '/')
    return kept === undefined || !/^(?:assets|runtime)\//.test(at) || kept.has(at)
  }
  for (const name of BUNDLES) cpSync(join(dist, name), join(resources, name), { recursive: true, filter: ships })
  if (runtime !== undefined) {
    cpSync(runtime, join(resources, 'runtime', RUNTIME_PROGRAM))
    chmodSync(join(resources, 'runtime', RUNTIME_PROGRAM), 0o755)
  }
  const adapterIn = (name: string) => folderOf(join(desktop, 'package.json'), name)
  const pinned: Record<string, string> = {
    ...Object.fromEntries(
      Object.entries(PINNED).map(([name, adapter]) => [
        name,
        versionAt(join(folderOf(join(adapterIn(adapter), 'package.json'), name), 'package.json')),
      ]),
    ),
    [speechPackage(process.platform, arch)]: own.dependencies['sherpa-onnx-node'] ?? '',
  }
  writeFileSync(
    join(resources, 'package.json'),
    `${JSON.stringify(
      {
        name: 'althar',
        productName,
        version,
        type: 'module',
        dependencies: Object.fromEntries(PACKAGES.map((name) => [name, own.dependencies[name]])),
        overrides: pinned,
      },
      null,
      2,
    )}\n`,
  )
  // npm, for a flat node_modules with the optional packages of the processor asked for (npm.cmd on Windows, which only a shell runs).
  execFileSync(
    windows ? 'npm.cmd' : 'npm',
    ['install', '--omit=dev', '--no-audit', '--no-fund', '--no-package-lock', `--os=${process.platform}`, `--cpu=${arch}`],
    { cwd: resources, stdio: 'inherit', shell: windows },
  )
  // npm skips bun's patches: the Claude adapter's is applied here.
  applyAdapterPatch(join(resources, CLAUDE_ADAPTER), adapterPatchFor(root, own.dependencies['@agentclientprotocol/claude-agent-acp']))
  if (PACKAGES.includes('node-pty')) prunePrebuilds(resources, process.platform, arch)
  pruneAgentPrograms(resources)
  // node-pty's helper that starts a shell comes from the registry without leave to run.
  for (const helper of globSync('node_modules/node-pty/prebuilds/*/spawn-helper', { cwd: resources }))
    chmodSync(join(resources, helper), 0o755)
  for (const [name, wanted] of Object.entries(pinned)) {
    const staged = versionAt(join(resources, 'node_modules', name, 'package.json'))
    if (staged !== wanted) throw new Error(`The package has ${name} ${staged}, but the workspace runs ${wanted}`)
  }
  // Kept where Electron's package keeps its own, so it is fetched once.
  const node = await fetchNode(join(desktop, 'node_modules', '.cache', 'althar-node'), process.platform, arch)
  const program = join(resources, NODE_IN_APP, 'bin', nodeProgram(process.platform))
  mkdirSync(dirname(program), { recursive: true })
  cpSync(join(node, 'bin', nodeProgram(process.platform)), program)
  cpSync(join(node, 'LICENSE'), join(resources, NODE_IN_APP, 'LICENSE'))
  // The licences of all of it, from what is there and what the bundles' maps say they were made of.
  const bundles = BUNDLES.map((name) => join(desktop, 'dist', name))
  writeNotices(resources, bundles, process.platform, arch, runtime !== undefined)
  assertResources(resources, arch)
}
