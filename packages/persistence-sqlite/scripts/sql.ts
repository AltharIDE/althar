/*
 * Writes each migration as plain SQL, sql/NNNN_name.sql, from src/migrations: what the Rust store (althar-record,
 * apps/runtime/crates/record) embeds and runs, so both runtimes migrate a profile with the same statements, recorded
 * alike in schema_migrations (docs/plans/native/runtime.md, 1.5).
 *
 *   bun scripts/sql.ts           writes sql/
 *   bun scripts/sql.ts --check   writes nothing, and fails, naming them, where sql/ is not what the migrations make
 *
 * Each statement follows a line of its own, `-- statement <n>`, and is its text, exactly as the migration has it, then a
 * `;`: the Rust store runs the text before that `;`, one statement at a time, as the TypeScript store runs each string,
 * so SQLite keeps the same text of every table, index and trigger whichever made it. A migration main has never
 * changes, and so neither does its file: .github/scripts/numbers.py holds both to main's.
 */
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { Migration } from '../src/migrations'

const folder = join(import.meta.dirname, '..', 'sql')
const from = join(import.meta.dirname, '..', 'src', 'migrations')
const check = process.argv.includes('--check')

/** The line before each statement. One that a statement holds would split it, so none may. */
const MARKER = /^-- statement \d+$/m

/** A migration's file: its key, then its statements, each after its marker line and ending in `;`. */
export const sqlOf = (migration: Migration): string => {
  const head = [
    `-- ${migration.key}: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.`,
    '-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.',
  ]
  const statements = migration.statements.map((statement, n) => {
    if (MARKER.test(statement)) throw new Error(`${migration.key}, statement ${n + 1}, holds a line like \`-- statement <n>\`.`)
    // A `;` after a line comment would be the comment's, and the statement would run on into the next.
    const last = statement.slice(statement.lastIndexOf('\n') + 1)
    if (last.includes('--')) throw new Error(`${migration.key}, statement ${n + 1}, ends in a line comment, which its \`;\` would join.`)
    return `-- statement ${n + 1}\n${statement};\n`
  })
  return [...head, '', statements.join('\n')].join('\n')
}

// Read file by file, not through src/migrations' index, which brings the store and Node's SQLite, and Bun has none.
const migrations = await Promise.all(
  readdirSync(from)
    .filter((name) => /^\d{4}_[a-z0-9_]+\.ts$/.test(name))
    .toSorted()
    .map(async (name): Promise<Migration> => {
      const file = (await import(join(from, name))) as Pick<Migration, 'statements'>
      return { key: name.slice(0, -'.ts'.length), statements: file.statements }
    }),
)
const wanted = new Map(migrations.map((migration) => [`${migration.key}.sql`, sqlOf(migration)]))
const present = existsSync(folder) ? readdirSync(folder).filter((name) => name.endsWith('.sql')) : []
const stale = [
  ...[...wanted]
    .filter(([name, text]) => !present.includes(name) || readFileSync(join(folder, name), 'utf8') !== text)
    .map(([name]) => name),
  ...present.filter((name) => !wanted.has(name)),
].toSorted()

if (check) {
  if (stale.length > 0) {
    console.error(`sql/ is not what the migrations make: ${stale.join(', ')}. Run \`bun scripts/sql.ts\` in packages/persistence-sqlite.`)
    process.exit(1)
  }
} else {
  mkdirSync(folder, { recursive: true })
  for (const name of present.filter((name) => !wanted.has(name))) rmSync(join(folder, name))
  for (const [name, text] of wanted) if (stale.includes(name)) writeFileSync(join(folder, name), text)
  process.stdout.write(stale.length === 0 ? 'sql/ is current.\n' : `Wrote ${stale.length} file(s) in sql/.\n`)
}
