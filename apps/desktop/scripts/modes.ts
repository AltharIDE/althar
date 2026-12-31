import { chmodSync, lstatSync, readdirSync } from 'node:fs'
import { join, relative } from 'node:path'

/** Write by the group or by anyone: what a package may not give a file or a folder. */
const WRITABLE_BY_OTHERS = 0o022

/**
 * Every file and folder under `root` (itself too) that the group or others may write, by path: symlinks are left alone,
 * since their own mode means nothing and chmod would follow them.
 */
export const writableByOthers = (root: string): Array<string> => {
  const found: Array<string> = []
  const visit = (path: string) => {
    const stat = lstatSync(path)
    if (stat.isSymbolicLink()) return
    if ((stat.mode & WRITABLE_BY_OTHERS) !== 0) found.push(path)
    if (stat.isDirectory()) for (const name of readdirSync(path)) visit(join(path, name))
  }
  visit(root)
  return found
}

/**
 * Takes away the group's and others' write from everything under `root`, and nothing else: an executable stays one, and a
 * file's setuid bit and the like stay as they were. Electron's own zip stores its files as 0666 and 0777, which its
 * extraction gives them whatever the umask is, so they come into the package world-writable.
 */
export const closeWrites = (root: string) => {
  for (const path of writableByOthers(root)) chmodSync(path, lstatSync(path).mode & ~WRITABLE_BY_OTHERS & 0o7777)
}

/** Fails where a package holds a file or a folder the group or anyone may write: any local user could replace what the person runs. */
export const assertNoWorldWritable = (app: string) => {
  const left = writableByOthers(app)
  if (left.length > 0)
    throw new Error(
      `The package holds files the group or others may write:\n${left.map((path) => `  ${relative(app, path) || '.'}`).join('\n')}`,
    )
}
