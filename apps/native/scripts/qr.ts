/*
 * The QR codes the native kit draws, held to the web kit's: the vendored encoder (packages/ui/src/lib/qrcodegen), as
 * the phone's pairing calls it (setup/Phones/qr.ts: error correction L), over the texts the kit encodes, a pairing
 * link and code among them, and one past what a QR holds. It writes
 *
 * - apps/native/crates/kit/tests/qr/golden.json: each text, its size, and its modules row by row (`#` dark, `.` light),
 *   or no size where it is too long; and the web's SVG path for the first, with a quiet zone of 2.
 *
 *   bun apps/native/scripts/qr.ts [--check]
 *
 * With `--check` it writes nothing and fails where the golden isn't what it would write. The crate's tests
 * (tests/qr.rs) hold `althar_kit::qrcodegen` to it, module by module.
 */

import { readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

import { qrOf, qrPath } from '../../../packages/ui/src/setup/Phones/qr'

/** A line of what it did, on standard output. */
const say = (line: string) => process.stdout.write(`${line}\n`)

const root = resolve(import.meta.dir, '../../..')
const golden = join(root, 'apps/native/crates/kit/tests/qr/golden.json')
const check = process.argv.includes('--check')

/** A code as a workspace makes one, as PairPhone's story has it. */
const body = {
  protocol: 1,
  homeId: 'home_5c1e0a7d93b24f6e8a01c2d3e4f5a6b7',
  apiVersion: 1,
  origin: 'https://studio-mac.local:6769',
  tlsKeyPin: '3f2a9c4d1e8b7a6f5c4d3e2f1a0b9c8d7e6f5a4b3c2d1e0f9a8b7c6d5e4f3a2b',
  tlsCertificate: 'MIIB'.padEnd(560, 'q'),
  token: 'A'.repeat(43),
  expiresAt: 1_800_000_000_000,
}
const code = `althar-pairing1.${btoa(JSON.stringify(body)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')}`
const link = `https://althar.ai/pair#${code.slice('althar-pairing'.length)}`

const texts = [
  'Hello, world!',
  '',
  '0123456789012345678901234567890',
  'HTTPS://ALTHAR.AI/PAIR',
  'https://studio-mac.local:6769',
  'Café, naïve, 日本語, 🙂',
  link,
  code,
  'x'.repeat(3000),
]

const entries = texts.map((text) => {
  try {
    const matrix = qrOf(text)
    const rows = Array.from({ length: matrix.size }, (_, y) =>
      Array.from({ length: matrix.size }, (_, x) => (matrix.dark(x, y) ? '#' : '.')).join(''),
    )
    return { text, size: matrix.size, rows }
  } catch {
    return { text, size: null, rows: [] }
  }
})
const first = qrOf(texts[0]!)
const out = `${JSON.stringify({ path: { text: texts[0], quiet: 2, d: qrPath(first, 2) }, codes: entries }, null, 1)}\n`

if (check) {
  let was = ''
  try {
    was = readFileSync(golden, 'utf8')
  } catch {}
  if (was !== out) {
    console.error('qr: tests/qr/golden.json isn’t what the web encodes: run bun apps/native/scripts/qr.ts')
    process.exit(1)
  }
  say('qr: the golden is as written')
} else {
  writeFileSync(golden, out)
  say(`qr: ${entries.length} texts, sizes ${entries.map((one) => one.size ?? 'too long').join(', ')}`)
}
