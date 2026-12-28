import { chmodSync, lstatSync, mkdirSync, readdirSync, readFileSync, readlinkSync, symlinkSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

/*
 * A folder as data, laid out for the TypeScript and for the Rust from the same words
 * (apps/runtime/crates/agents/tests/agents/tree.rs), and read back so what each left is compared byte for byte, modes
 * and links included. `<root>` in a link, or in what is asked of the folder, is where it is laid out.
 */

/** A file: its text, or its bytes in base64 where they are no text; its mode, in octal. */
export type Entry =
  | string
  | { readonly text: string; readonly mode?: string }
  | { readonly bytes: string; readonly mode?: string }
  | { readonly link: string }
  | { readonly folder: true; readonly mode?: string }
export type Tree = Readonly<Record<string, Entry>>

export const ROOT = '<root>'

/** Lays a tree out in a folder. */
export const laidOut = (root: string, tree: Tree) => {
  for (const [path, entry] of Object.entries(tree)) {
    const at = join(root, path)
    mkdirSync(dirname(at), { recursive: true })
    const made = typeof entry === 'string' ? { text: entry } : entry
    if ('link' in made) {
      symlinkSync(made.link.replaceAll(ROOT, root), at)
      continue
    }
    if ('folder' in made) mkdirSync(at, { recursive: true })
    else writeFileSync(at, 'text' in made ? made.text : Buffer.from(made.bytes, 'base64'))
    chmodSync(at, Number.parseInt(made.mode ?? ('folder' in made ? '755' : '644'), 8))
  }
}

/** What a folder holds now, every file with its mode. */
export const treeOf = (root: string): Tree => {
  const found: Record<string, Entry> = {}
  const walk = (folder: string, under: string) => {
    for (const name of readdirSync(folder).toSorted()) {
      const [at, path] = [join(folder, name), `${under}${name}`]
      const stat = lstatSync(at)
      const mode = (stat.mode & 0o7777).toString(8)
      if (stat.isSymbolicLink()) found[path] = { link: readlinkSync(at).replaceAll(root, ROOT) }
      else if (stat.isDirectory()) {
        found[path] = { folder: true, mode }
        walk(at, `${path}/`)
      } else {
        const read = readFileSync(at)
        const text = read.toString('utf8')
        found[path] = Buffer.from(text).equals(read) ? { text, mode } : { bytes: read.toString('base64'), mode }
      }
    }
  }
  walk(root, '')
  return found
}
