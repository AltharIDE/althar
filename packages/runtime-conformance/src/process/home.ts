import { execFileSync } from 'node:child_process'
import { chmodSync, cpSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type Seed, seeded } from './seeds'

/*
 * A run's own folder, and in it all a runtime and its agents touch: the profile, a copy of the seed's; the home their
 * settings and git's are read from; the temporary folder; and the repositories a scenario opens. Nothing of the
 * person's is read, and two runs differ in this one path.
 */

export interface Home {
  readonly root: string
  readonly profile: string
  readonly env: Readonly<Record<string, string>>
  /** A repository of its own by this name, with one commit on `main`, the same in every run. */
  readonly repository: (name: string) => string
  readonly remove: () => void
}

/** Opens every folder in `folder` to its owner: the runtime keeps a skill's read-only, and what is in one can't be removed. */
const writable = (folder: string) => {
  chmodSync(folder, 0o700)
  for (const entry of readdirSync(folder, { withFileTypes: true })) if (entry.isDirectory()) writable(join(folder, entry.name))
}

export const homeOn = async (seed: Seed, clock: string): Promise<Home> => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-run-')))
  const inside = (name: string) => join(root, name)
  for (const name of ['home', 'tmp', 'worktrees', 'logs', 'repositories']) mkdirSync(inside(name))
  const from = await seeded(seed)
  const profile = inside('profile')
  if (from !== undefined) cpSync(from, profile, { recursive: true })
  writeFileSync(
    join(inside('home'), '.gitconfig'),
    '[user]\n\tname = Test\n\temail = test@althar.test\n[init]\n\tdefaultBranch = main\n[maintenance]\n\tauto = false\n[gc]\n\tauto = 0\n',
  )
  const env = {
    PATH: process.env.PATH ?? '',
    HOME: inside('home'),
    TMPDIR: inside('tmp'),
    SHELL: '/bin/sh',
    LANG: 'C.UTF-8',
    TZ: 'UTC',
    // What git writes is dated by the clock the run starts on, so the same work makes the same commits.
    GIT_AUTHOR_DATE: clock,
    GIT_COMMITTER_DATE: clock,
    GIT_CEILING_DIRECTORIES: root,
    ALTHAR_PROFILE: profile,
    ALTHAR_WORKTREES: inside('worktrees'),
    ALTHAR_CHOSEN_WORKTREES: '',
    ALTHAR_LOGS: inside('logs'),
  }
  return {
    root,
    profile,
    env,
    repository: (name) => {
      const path = join(inside('repositories'), name)
      mkdirSync(path)
      const git = (...args: ReadonlyArray<string>) => execFileSync('git', args, { cwd: path, env })
      git('init', '-q')
      writeFileSync(join(path, 'README.md'), `# ${name}\n`)
      git('add', '.')
      git('commit', '-q', '-m', 'Start')
      return path
    },
    remove: () => {
      writable(root)
      rmSync(root, { recursive: true, force: true, maxRetries: 5 })
    },
  }
}
