/*
 * The agents the scripted tests run, each at a pinned version, in a folder of the tests' own (`.scripted/tools`, which
 * git ignores): never the person's own install, and never a global one. A release Althar itself downloads (the
 * registry's `cli.download`) is fetched from the same repository by the same asset name, at the pinned tag, and checked
 * against the sha256 GitHub publishes for it; one a person installs with npm is installed with npm, scripts off, into
 * its own folder. A copy already there is used as it is.
 */
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { chmodSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { type AgentDefinition, isMusl } from '../../src/registry/registry'

/** Where the tests keep what they install and write: git-ignored, beside the package. */
export const WORK = join(dirname(fileURLToPath(import.meta.url)), '..', '..', '.scripted')

/** A pinned version: a release of the repository the registry names, by its tag, or an npm package. */
export type Pin =
  | { readonly from: 'release'; readonly tag: string }
  | { readonly from: 'npm'; readonly package: string; readonly version: string; readonly bin: string }

export interface Installed {
  /** The program, by its full path. */
  readonly command: string
  /** How it was pinned: `v2.6.7`, `@qwen-code/qwen-code@0.31.1`. */
  readonly pinned: string
  /** The sha256 of the archive it came from, where it is a release's. */
  readonly sha256?: string
}

const platformKey = () => `${process.platform}-${process.arch}${isMusl() ? '-musl' : ''}`

const sha256Of = (path: string) => createHash('sha256').update(readFileSync(path)).digest('hex')

/** A release's archive, checked against GitHub's sha256 for it, unpacked into the folder: the program at its root. */
const release = async (definition: AgentDefinition, tag: string, folder: string): Promise<Installed> => {
  const download = definition.cli?.download
  if (download === undefined || !('repository' in download)) throw new Error(`${definition.name} has no release Althar downloads`)
  const name = definition.cli?.name ?? definition.id
  const command = join(folder, process.platform === 'win32' ? `${name}.exe` : name)
  const kept = join(folder, 'sha256')
  if (existsSync(command) && existsSync(kept)) return { command, pinned: tag, sha256: readFileSync(kept, 'utf8').trim() }
  const asset = download.assets[platformKey()]
  if (asset === undefined) throw new Error(`${definition.name} has no release for ${platformKey()}`)
  const listed = (await (await fetch(`https://api.github.com/repos/${download.repository}/releases/tags/${tag}`)).json()) as {
    readonly assets?: ReadonlyArray<{ readonly name: string; readonly browser_download_url: string; readonly digest?: string }>
  }
  const found = listed.assets?.find((one) => one.name === asset)
  if (found === undefined) throw new Error(`${download.repository} ${tag} has no ${asset}`)
  mkdirSync(folder, { recursive: true })
  const archive = join(folder, asset)
  writeFileSync(archive, Buffer.from(await (await fetch(found.browser_download_url)).arrayBuffer()))
  const sha256 = sha256Of(archive)
  if (found.digest !== undefined && found.digest !== `sha256:${sha256}`)
    throw new Error(`${asset} of ${tag} is ${sha256}, and GitHub says ${found.digest}`)
  // Unpacked beside it first, so a copy half unpacked is never taken for one that is there.
  const unpacked = join(folder, 'unpacked')
  rmSync(unpacked, { recursive: true, force: true })
  mkdirSync(unpacked)
  if (asset.endsWith('.zip')) execFileSync('unzip', ['-q', archive, '-d', unpacked])
  else execFileSync('tar', ['-xzf', archive, '-C', unpacked])
  rmSync(archive)
  const at = join(unpacked, process.platform === 'win32' ? `${name}.exe` : name)
  if (!existsSync(at)) throw new Error(`${asset} has no ${name} at its root`)
  chmodSync(at, 0o755)
  renameSync(at, command)
  rmSync(unpacked, { recursive: true, force: true })
  writeFileSync(kept, `${sha256}\n`)
  return { command, pinned: tag, sha256 }
}

/** An npm package at one version, in a folder of its own, with no install script run: its program in `node_modules/.bin`. */
const npm = (pin: Extract<Pin, { readonly from: 'npm' }>, folder: string): Installed => {
  const command = join(folder, 'node_modules', '.bin', pin.bin)
  const pinned = `${pin.package}@${pin.version}`
  if (existsSync(command)) return { command, pinned }
  mkdirSync(folder, { recursive: true })
  writeFileSync(
    join(folder, 'package.json'),
    `${JSON.stringify({ private: true, description: 'A pinned agent for the scripted tests' })}\n`,
  )
  execFileSync('npm', ['install', '--no-audit', '--no-fund', '--ignore-scripts', '--save-exact', pinned], {
    cwd: folder,
    stdio: ['ignore', 'ignore', 'inherit'],
  })
  if (!existsSync(command)) throw new Error(`${pinned} installed no ${pin.bin}`)
  return { command, pinned }
}

/** The agent's program at its pinned version, installed where it isn't there yet. */
export const install = (definition: AgentDefinition, pin: Pin): Promise<Installed> => {
  const folder = join(WORK, 'tools', definition.id, pin.from === 'release' ? pin.tag : pin.version)
  return pin.from === 'release' ? release(definition, pin.tag, folder) : Promise.resolve(npm(pin, folder))
}
