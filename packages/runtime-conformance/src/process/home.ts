import { execFileSync } from 'node:child_process'
import {
  appendFileSync,
  chmodSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  realpathSync,
  renameSync,
  rmSync,
  symlinkSync,
  utimesSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, delimiter, dirname, join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import type { HostAct } from '@althar/connectors/testing'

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
  /** A folder as a scenario says it, by its name: its path. */
  readonly folder: (name: string, made: Folder) => string
  /** What the person does on the disk themselves, done. */
  readonly byHand: (done: ByHand) => void
  /** The commit a folder is on. */
  readonly commitAt: (folder: string) => string
  /** What other people do on the fake code host, for it to take before it next answers. */
  readonly onHost: (acts: ReadonlyArray<HostAct>) => void
  readonly remove: () => void
}

/** What the person does on the disk between a runtime's steps: a file written, its folders with it, `<run>` as in a folder's files; a path removed, whatever is there, or moved; git run at one. */
export type ByHand =
  | { readonly write: string; readonly text: string }
  | { readonly erase: string }
  | { readonly move: string; readonly to: string }
  /** `dated` is when what it commits was written and committed, else as the scenario starts. */
  | { readonly git: ReadonlyArray<string>; readonly at: string; readonly dated?: string }

/** A folder made for a scenario, a repository or not. */
export interface Folder {
  /**
   * What is in it, each file by its path there; one that ends in `/` is a folder, and one of a script (`#!`) can be run. In
   * both, `<run>` is the run's own folder, and `<run->` that folder as Claude Code names a session's after it; `<tools>` is the address of
   * a tool server of the person's own, made for the run (toolServer.ts).
   */
  readonly files?: Readonly<Record<string, string>>
  /** Databases in it, as another tool keeps one, each by its path there and the SQL that makes it, `<run>` as in its files. */
  readonly databases?: Readonly<Record<string, ReadonlyArray<string>>>
  /** Links in it, each to a path beside it or in it. */
  readonly links?: Readonly<Record<string, string>>
  /** A repository on main: with no commit yet, or with what is in it as its first. */
  readonly git?: 'started' | 'committed'
  /** Its remotes, by name. */
  readonly remotes?: Readonly<Record<string, string>>
  /** Branches from its first commit. */
  readonly branches?: ReadonlyArray<string>
  /** Refs of its own, as a remote's branches a fetch brought, each at a commit it names. */
  readonly tracked?: Readonly<Record<string, string>>
  /** Files there once it is committed, which git has not. */
  readonly after?: Readonly<Record<string, string>>
}

/** Writes files in a folder, by their paths. */
const written = (path: string, files: Readonly<Record<string, string>> = {}) => {
  for (const [name, text] of Object.entries(files)) {
    if (name.endsWith('/')) mkdirSync(join(path, name), { recursive: true })
    else {
      mkdirSync(dirname(join(path, name)), { recursive: true })
      writeFileSync(join(path, name), text)
      if (text.startsWith('#!')) chmodSync(join(path, name), 0o755)
    }
  }
}

/** The run's folder as Claude Code names the folder of a session's file after where it ran. */
export const dashed = (root: string) => root.replaceAll(/[^A-Za-z0-9]/g, '-')

/** Opens every folder in `folder` to its owner: the runtime keeps a skill's read-only, and what is in one can't be removed. */
const writable = (folder: string) => {
  chmodSync(folder, 0o700)
  for (const entry of readdirSync(folder, { withFileTypes: true })) if (entry.isDirectory()) writable(join(folder, entry.name))
}

/** Dates what git touches in a repository as it is used, each repository a minute after the one before: it says when it was last worked on. */
const workedOn = (git: string, clock: string, place: number) => {
  const at = new Date(Date.parse(clock) + place * 60_000)
  for (const name of ['HEAD', 'index', 'logs/HEAD']) if (existsSync(join(git, name))) utimesSync(join(git, name), at, at)
}

/** What a profile's own run had beside it, which its record and git name by where it is. */
const BESIDE = ['worktrees', 'repositories']

/** Says a copy's folders where git names them: a worktree's `.git` file, and its repository's `gitdir` for it. */
const linkedAgain = (folder: string, from: string, to: string) => {
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    const path = join(folder, entry.name)
    if (entry.isDirectory()) linkedAgain(path, from, to)
    else if (entry.isFile() && (entry.name === '.git' || entry.name === 'gitdir'))
      writeFileSync(path, readFileSync(path, 'utf8').replaceAll(from, to))
  }
}

/** Says a copy's folders where its record names them. */
const recordedAgain = (profile: string, from: string, to: string) => {
  const db = new DatabaseSync(join(profile, 'althar.sqlite'))
  const quoted = (name: unknown) => `"${String(name)}"`
  try {
    for (const { name: table } of db
      .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND sql NOT LIKE 'CREATE VIRTUAL%'")
      .all())
      for (const { name: column, type } of db.prepare(`SELECT name, type FROM pragma_table_info(?)`).all(String(table)))
        if (type === 'TEXT')
          db.prepare(
            `UPDATE ${quoted(table)} SET ${quoted(column)} = replace(${quoted(column)}, ?, ?) WHERE instr(${quoted(column)}, ?) > 0`,
          ).run(from, to, from)
  } finally {
    db.close()
  }
}

/**
 * A run's folder, its profile a copy of the one at `from`, or none yet. What that one's run had beside it, its projects'
 * repositories and its tasks' folders, is copied with it, and named where the copy is: a run that moved, removed or
 * committed in the seed's own would change what every other run finds.
 */
export const homeOn = (from: string | undefined, clock: string): Home => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-run-')))
  const inside = (name: string) => join(root, name)
  for (const name of ['home', 'tmp', 'worktrees', 'logs', 'repositories', 'folders']) mkdirSync(inside(name))
  const profile = inside('profile')
  if (from !== undefined) {
    cpSync(from, profile, { recursive: true })
    const seeds = dirname(realpathSync(from))
    const had = BESIDE.filter((name) => existsSync(join(seeds, name)))
    // Its repositories go beside the run's own, which a scenario may name as the seed did.
    const theirs: ReadonlyArray<readonly [string, string]> = [
      [join(seeds, 'repositories'), inside('seeded')],
      [seeds, root],
    ]
    for (const name of had)
      cpSync(join(seeds, name), inside(name === 'repositories' ? 'seeded' : name), {
        recursive: true,
        preserveTimestamps: true,
        verbatimSymlinks: true,
      })
    if (had.length > 0)
      for (const [before, now] of theirs) {
        for (const name of had) linkedAgain(inside(name === 'repositories' ? 'seeded' : name), before, now)
        recordedAgain(profile, before, now)
      }
  }
  writeFileSync(
    join(inside('home'), '.gitconfig'),
    '[user]\n\tname = Test\n\temail = test@althar.test\n[init]\n\tdefaultBranch = main\n[maintenance]\n\tauto = false\n[gc]\n\tauto = 0\n',
  )
  const env = {
    // A scenario's own programs, in its home's `bin`, before this computer's.
    PATH: [join(inside('home'), 'bin'), process.env.PATH ?? ''].join(delimiter),
    HOME: inside('home'),
    // The person's agents' settings are read there too, as the app reads them.
    ALTHAR_AGENT_HOME: inside('home'),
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
    ALTHAR_FAKE_HOST_ACTS: inside('host-acts'),
    // Where a push to the fake code host goes: a scenario that pushes makes a repository of this name.
    ALTHAR_FAKE_REMOTE: join(inside('folders'), 'kestrel'),
  }
  const here = (text: string) => text.replaceAll('<run->', dashed(root)).replaceAll('<run>', root)
  let repositories = 0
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
    folder: (name, made) => {
      const path = join(inside(name.startsWith('~') ? 'home' : 'folders'), name.replace(/^~/, ''))
      mkdirSync(path, { recursive: true })
      const git = (...args: ReadonlyArray<string>) => execFileSync('git', args, { cwd: path, env })
      written(path, Object.fromEntries(Object.entries(made.files ?? {}).map(([file, text]) => [here(file), here(text)])))
      for (const [file, statements] of Object.entries(made.databases ?? {})) {
        mkdirSync(dirname(join(path, file)), { recursive: true })
        const db = new DatabaseSync(join(path, file))
        for (const statement of statements) db.exec(here(statement))
        db.close()
      }
      for (const [link, to] of Object.entries(made.links ?? {})) symlinkSync(to, join(path, link))
      if (made.git !== undefined) git('init', '-q')
      if (made.git === 'committed') {
        git('add', '.')
        git('commit', '-q', '--allow-empty', '-m', 'Start')
      }
      for (const [remote, url] of Object.entries(made.remotes ?? {})) git('remote', 'add', remote, url)
      for (const branch of made.branches ?? []) git('branch', branch)
      for (const [ref, at] of Object.entries(made.tracked ?? {})) git('update-ref', ref, at)
      written(path, made.after)
      if (made.git !== undefined) workedOn(join(path, '.git'), clock, (repositories += 1))
      return path
    },
    onHost: (acts) => appendFileSync(inside('host-acts'), acts.map((act) => `${JSON.stringify(act)}\n`).join('')),
    byHand: (done) => {
      if ('write' in done) written(dirname(here(done.write)), { [basename(done.write)]: here(done.text) })
      else if ('erase' in done) rmSync(done.erase, { recursive: true })
      else if ('move' in done) renameSync(done.move, done.to)
      else {
        const dates = done.dated === undefined ? {} : { GIT_AUTHOR_DATE: done.dated, GIT_COMMITTER_DATE: done.dated }
        execFileSync('git', done.git, { cwd: done.at, env: { ...env, ...dates }, stdio: 'ignore' })
      }
    },
    commitAt: (folder) => execFileSync('git', ['rev-parse', 'HEAD'], { cwd: folder, env, encoding: 'utf8' }).trim(),
    remove: () => {
      writable(root)
      rmSync(root, { recursive: true, force: true, maxRetries: 5 })
    },
  }
}
