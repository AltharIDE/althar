/*
 * What differs between two results of the scripted tests: what broke, what got better. It exits 1 where anything broke.
 *
 *   bun run scripted:compare before.json after.json
 */
import { readFileSync } from 'node:fs'

import { compared, type Results } from './results'

const [before, after] = process.argv.slice(2)
if (before === undefined || after === undefined) {
  process.stderr.write('Usage: bun run scripted:compare <before.json> <after.json>\n')
  process.exit(2)
}
const read = (path: string) => JSON.parse(readFileSync(path, 'utf8')) as Results
const said = compared(read(before), read(after))
process.stdout.write(`${said}\n`)
process.exit(/^broke /m.test(said) ? 1 : 0)
