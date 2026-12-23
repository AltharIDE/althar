import { win32 } from 'node:path'

import { WSL_DISTRO, wslEnvironment, wslProgram, wslText } from '@althar/transport-node'

import type { WslDistro, WslLook } from '../../../workspaces/workspaces'
import type { Ran, RunOptions } from '../setup'

/*
 * WSL's distros on this PC, as the window offers them for a workspace: read from where WSL keeps them for this Windows
 * user (the registry's Lxss key), never by asking wsl.exe for its list, which offers to install WSL where it isn't and
 * starts nothing it shouldn't. Which are running comes from wsl.exe, which says so without starting any.
 */

/** Where WSL keeps this Windows user's distros: one key under it each, and the default's id beside them. */
export const LXSS = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Lxss'

/** Distros a tool keeps for itself, as Docker Desktop, Rancher Desktop and Podman do: never a person's to work in. */
export const isToolDistro = (name: string) => /^(docker-desktop|rancher-desktop|podman-)/i.test(name)

/**
 * The distros `reg query <Lxss> /s` lists: each installed one (State 1) by its name, its WSL version (its own, else the
 * default's, else 2) and whether it's the default. Tools' own are left out, and the default comes first.
 */
export const distrosIn = (text: string): ReadonlyArray<Omit<WslDistro, 'running'>> => {
  const keys = new Map<string, Map<string, string>>()
  let key: Map<string, string> | undefined
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trimEnd()
    if (/^HKEY_/i.test(line)) {
      key = new Map()
      keys.set(win32.basename(line).toLowerCase(), key)
      continue
    }
    const value = /^\s+(\S+)\s+REG_\w+\s+(.*)$/.exec(line)
    if (value !== null && key !== undefined) key.set(value[1]!.toLowerCase(), value[2]!.trim())
  }
  const root = keys.get('lxss')
  const number = (value: string | undefined) => (value === undefined ? undefined : Number.parseInt(value, value.startsWith('0x') ? 16 : 10))
  const fallback = number(root?.get('defaultversion')) === 1 ? 1 : 2
  const defaultId = root?.get('defaultdistribution')?.toLowerCase()
  const distros: Array<Omit<WslDistro, 'running'>> = []
  for (const [id, values] of keys) {
    const name = values.get('distributionname')
    if (id === 'lxss' || name === undefined || !WSL_DISTRO.test(name) || isToolDistro(name)) continue
    const state = number(values.get('state'))
    if (state !== undefined && state !== 1) continue
    const version = number(values.get('version'))
    distros.push({ name, version: version === 1 ? 1 : version === 2 ? 2 : fallback, default: id === defaultId })
  }
  return distros.sort((a, b) => Number(b.default) - Number(a.default))
}

/** The running distros `wsl --list --running --quiet` names, of those known: whatever else it says (none are running) isn't one. */
export const runningIn = (output: Buffer | string, known: ReadonlyArray<string>): ReadonlySet<string> =>
  new Set(
    wslText(output)
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter((line) => known.includes(line)),
  )

/** Runs a Windows program by its path, as setup runs OpenSSH's: wsl.exe and reg.exe here. */
export type RunWindows = (program: string, args: ReadonlyArray<string>, options: RunOptions) => Promise<Ran>

/**
 * WSL as it is on this PC: installed where its key is there; its distros, and which run. Nothing where this isn't
 * Windows. A read that fails is WSL as not there, so the window offers to install it rather than an error.
 */
export const lookAtWsl = async (
  run: RunWindows,
  signal: AbortSignal,
  env: NodeJS.ProcessEnv = process.env,
  platform: NodeJS.Platform = process.platform,
): Promise<WslLook> => {
  if (platform !== 'win32') return { installed: false, distros: [] }
  const system = env.SystemRoot ?? 'C:\\Windows'
  const read = await run(win32.join(system, 'System32', 'reg.exe'), ['query', LXSS, '/s'], { signal, timeout: 10_000 })
  if (read.code !== 0) return { installed: false, distros: [] }
  const distros = distrosIn(read.stdout)
  if (distros.length === 0) return { installed: true, distros: [] }
  const listed = await run(wslProgram(undefined, env), ['--list', '--running', '--quiet'], {
    signal,
    timeout: 10_000,
    environment: wslEnvironment(env),
  })
  const running =
    listed.code === 0
      ? runningIn(
          listed.stdout,
          distros.map((one) => one.name),
        )
      : new Set<string>()
  return { installed: true, distros: distros.map((one) => ({ ...one, running: running.has(one.name) })) }
}
