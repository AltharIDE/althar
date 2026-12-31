import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { lstatSync, readdirSync, readFileSync, readlinkSync } from 'node:fs'
import { join, relative } from 'node:path'

import { dashed, type Home } from '../process/home'

/*
 * What a run left on the disk beside its profile: each file and folder with its mode and what is in it, and of each
 * repository what git says of it, never the files git keeps itself, which two gits write alike or not: its worktrees, its
 * refs, its own config, its hooks, and what isn't committed.
 */

/** Where a runtime works for the person: the profile is compared as its tables, and what is temporary isn't. */
const PLACES = ['folders', 'home', 'repositories', 'worktrees']

/** The home's own litter, which no runtime of Althar's makes. */
const PASSED_OVER = new Set(['.gitconfig', '.cache', '.bun', '.npm'])

const mode = (bits: number) => (bits & 0o777).toString(8)

/** What a file holds, or its digest where that is long: one of text that names the run's folder says it as every run would. */
const digest = (bytes: Buffer, root: string) => {
  const text = bytes.toString('utf8')
  if (bytes.length <= 400) return text
  const alike = text.includes(root) ? text.replaceAll(root, '<run>') : bytes
  return createHash('sha256').update(alike).digest('hex')
}

/**
 * An index of git's kept beside its repositories, as what it stages: the rest of it is when git looked at each file, and
 * which one that is on this disk. None where a file is no index, or one written in a way git doesn't by default.
 */
export const stagedIn = (bytes: Buffer): ReadonlyArray<string> | null => {
  if (bytes.length < 12 || bytes.toString('latin1', 0, 4) !== 'DIRC' || bytes.readUInt32BE(4) !== 2) return null
  const staged: Array<string> = []
  let at = 12
  for (let left = bytes.readUInt32BE(8); left > 0; left -= 1) {
    const end = bytes.indexOf(0, at + 62)
    const stage = (bytes.readUInt16BE(at + 60) >> 12) & 3
    staged.push(
      `${bytes.readUInt32BE(at + 24).toString(8)} ${bytes.toString('hex', at + 40, at + 60)} ${stage} ${bytes.toString('utf8', at + 62, end)}`,
    )
    // Each is padded with one to eight zeros, to a whole eight bytes.
    at += (end - at + 8) & ~7
  }
  return staged
}

/** What git says at `path`, or that it won't. */
const said = (home: Home, path: string, ...args: ReadonlyArray<string>) => {
  try {
    return execFileSync('git', args, {
      cwd: path,
      env: { ...home.env, GIT_OPTIONAL_LOCKS: '0' },
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
    })
      .split('\n')
      .filter((line) => line !== '')
  } catch {
    return ['refused']
  }
}

/** The repository's hooks, each with its mode, but the samples git makes. */
const hooksOf = (git: string, root: string) => {
  try {
    return readdirSync(join(git, 'hooks'))
      .filter((name) => !name.endsWith('.sample'))
      .toSorted()
      .map((name) => `${mode(lstatSync(join(git, 'hooks', name)).mode)} ${name} ${digest(readFileSync(join(git, 'hooks', name)), root)}`)
  } catch {
    return []
  }
}

/** Each path a run left, under its folder, and what is there. */
export const diskOf = (home: Home): Readonly<Record<string, unknown>> => {
  const disk: Record<string, unknown> = {}
  const look = (path: string) => {
    const at = relative(home.root, path).replaceAll(dashed(home.root), '<run->')
    const found = lstatSync(path)
    if (found.isSymbolicLink()) {
      disk[at] = `link ${readlinkSync(path)}`
      return
    }
    if (!found.isDirectory()) {
      const bytes = readFileSync(path)
      disk[at] = { mode: mode(found.mode), holds: stagedIn(bytes) ?? digest(bytes, home.root) }
      return
    }
    disk[at] = `folder ${mode(found.mode)}`
    const inside = readdirSync(path).toSorted()
    if (inside.includes('.git')) {
      const repository = lstatSync(join(path, '.git')).isDirectory()
      disk[`${at} git`] = {
        head: said(home, path, 'symbolic-ref', '-q', 'HEAD'),
        status: said(home, path, 'status', '--porcelain', '--ignored'),
        ...(repository
          ? {
              worktrees: said(home, path, 'worktree', 'list', '--porcelain'),
              refs: said(home, path, 'for-each-ref', '--format=%(refname) %(objectname) %(symref)'),
              config: said(home, path, 'config', '--local', '--list'),
              hooks: hooksOf(join(path, '.git'), home.root),
            }
          : {}),
      }
    }
    for (const name of inside) if (name !== '.git' && !(at === 'home' && PASSED_OVER.has(name))) look(join(path, name))
  }
  for (const place of PLACES) look(join(home.root, place))
  return disk
}
