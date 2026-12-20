/*
 * Writes the native app's words, crates/words, from @althar/words: every key English has, as Rust, with each sentence's
 * body translated from its TypeScript (wordsTranslate.ts), and a golden test that holds the two to the same output.
 *
 *   bun apps/native/scripts/words.ts           writes crates/words/src/generated/ and crates/words/tests/golden*
 *   bun apps/native/scripts/words.ts --check   writes nothing, and fails, naming them, where those files are stale
 *
 * How the words become Rust (crates/words/src/lib.rs says how they are read):
 *
 * - A table of words is a struct, and a locale a static of those structs filled in (`EN`). A word is a
 *   `&'static str` field, by its key in snake case; a sentence is a field holding a function, and a method of the same
 *   name calls it, so `words.kit.thread.you.view(name)` is `words().kit.thread.you.view(name)` in Rust. Two tables of
 *   one TypeScript type share a struct (DeviceWords); another table's struct is named by its path (KitThreadStuck).
 * - A sentence's parameters are typed from its TypeScript signature: a string is `&str`, a number `f64` (JavaScript's
 *   numbers, said as JavaScript says them), a union of string literals `&str` (its doc names them), an object a struct
 *   in `args`, an optional one or one that may be null an `Option`. A sentence that places an element (`<T>(key: T)`)
 *   gives back `Vec<Part<T>>`; a sentence that gives back a table, a struct of owned words whose sentences are
 *   closures over what it was given.
 * - What the translator can't say exactly it refuses, naming the key, and the generator stops unless manual.rs has the
 *   function written by hand under the name it gives. No key is left out: the golden test compares every key and
 *   every sentence's output, on inputs made from its parameters' types, with what Bun gives for the same.
 */
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { goldenFiles } from './wordsGolden.ts'
import { type Word, byHand, crate, dotted, englishTree, unsaid } from './wordsModel.ts'
import { fnPath, manualName, rustFiles } from './wordsRust.ts'
import { Translator } from './wordsTranslate.ts'

const check = process.argv.includes('--check')

const tree = await englishTree()
const translator = new Translator()
const each = (word: Word, visit: (word: Word) => void) => {
  visit(word)
  if (word.kind === 'group') for (const entry of word.entries.values()) each(entry, visit)
}
const sayByHand: string[] = []
let sentences = 0
each(tree, (word) => {
  if (word.kind !== 'fn') return
  sentences++
  if (word.sig === null) sayByHand.push(dotted(word.path))
  else translator.word(word.node, word.sig, dotted(word.path))
})
translator.translateAll()

const refused = [...translator.units.values()].filter((unit) => unit.refusal !== undefined)
const manual = readFileSync(join(crate, 'src/manual.rs'), 'utf8')
const missing = refused.filter((unit) => !new RegExp(`fn ${manualName(unit)}\\b`).test(manual))
const unsigned = sayByHand.filter((path) => {
  const { type, fn } = byHand(path.split('.'))
  return !new RegExp(`type ${type}\\b`).test(manual) || !new RegExp(`fn ${fn}\\b`).test(manual)
})
if (unsigned.length > 0 || missing.length > 0) {
  for (const path of unsigned) {
    const { type, fn } = byHand(path.split('.'))
    console.error(
      `${path}: its signature (${unsaid.find((line) => line.startsWith(path)) ?? ''}) needs \`type ${type}\`, \`fn ${fn}\` and its method, in manual.rs`,
    )
  }
  for (const unit of missing) console.error(`${fnPath(unit)}  (${unit.paths.join(', ') || 'a helper'}): ${unit.refusal}`)
  console.error(`\n${missing.length} sentences need writing by hand in crates/words/src/manual.rs, under the names above.`)
  process.exit(1)
}

const files: Record<string, string> = { ...rustFiles(tree, translator), ...(await goldenFiles(tree)) }

const stale: string[] = []
for (const [path, content] of Object.entries(files)) {
  const file = join(crate, path)
  const now = existsSync(file) ? readFileSync(file, 'utf8') : undefined
  if (now === content) continue
  stale.push(path)
  if (!check) {
    mkdirSync(dirname(file), { recursive: true })
    writeFileSync(file, content)
  }
}
// A generated file the words no longer make.
const generated = join(crate, 'src/generated')
const walk = (dir: string): string[] =>
  existsSync(dir)
    ? readdirSync(dir, { withFileTypes: true }).flatMap((entry) =>
        entry.isDirectory() ? walk(join(dir, entry.name)) : [join(dir, entry.name)],
      )
    : []
for (const file of walk(generated)) {
  const path = file.slice(crate.length + 1)
  if (path in files) continue
  stale.push(path)
  if (!check) rmSync(file)
}

if (check) {
  if (stale.length > 0) {
    console.error(`Stale, run bun apps/native/scripts/words.ts:\n${stale.map((path) => `  crates/words/${path}`).join('\n')}`)
    process.exit(1)
  }
} else {
  const helpers = [...translator.units.values()].filter((unit) => unit.paths.length === 0).length
  const byHandOnes = refused.reduce((n, unit) => n + Math.max(unit.paths.length, 1), 0) + sayByHand.length
  process.stdout.write(
    `${stale.length === 0 ? 'Up to date' : `Wrote ${stale.length} files`}: ${sentences} sentences and ${helpers} helpers, ${byHandOnes} of them written by hand.\n`,
  )
}
