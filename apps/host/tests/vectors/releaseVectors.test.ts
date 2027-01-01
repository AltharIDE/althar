import { createPrivateKey, createPublicKey, sign } from 'node:crypto'
import { mkdtempSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { gunzipSync, gzipSync } from 'node:zlib'

import { Header } from 'tar'
import { expect, it } from 'vitest'

import { extractRelease } from '../../src/updates/archive'
import { releaseInfo } from '../../src/updates/info'
import { authenticateRelease, releaseIdentity, verifyRelease } from '../../src/updates/release'
import { temporary } from '../support'

/*
 * Releases and their archives, taken or refused: what this host makes of each, which the Rust one
 * (apps/runtime/crates/host/tests/releases.rs) makes the same of. Written with ALTHAR_WRITE_VECTORS=1, signed by a key made
 * for the test alone.
 */
const VECTORS = join(import.meta.dirname, '../../../runtime/crates/host/tests/vectors/releases.json')

const keyOf = (fill: number) =>
  createPrivateKey({
    key: Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), Buffer.alloc(32, fill)]),
    format: 'der',
    type: 'pkcs8',
  })
const pemOf = (fill: number) => createPublicKey(keyOf(fill)).export({ format: 'pem', type: 'spki' }).toString()
const KEY = pemOf(1)
const OTHER = pemOf(2)
const NOW = Date.parse('2025-11-15T12:00:00Z')

const manifest = {
  format: 1,
  version: '0.1.1',
  sequence: 2,
  publishedAt: '2025-11-15T00:00:00Z',
  expiresAt: '2026-02-13T12:00:00.000Z',
  platform: 'linux',
  arch: 'x64',
  updaterProtocol: 1,
  apiVersion: 1,
  storage: 'a'.repeat(64),
  archive: { url: 'https://releases.example/host.tar.gz', sha256: 'b'.repeat(64), bytes: 100 },
  unpackedBytes: 200,
  files: 2,
}
const base = { url: 'https://releases.example/base.tar.gz', sha256: 'e'.repeat(64), bytes: 10, files: 1, unpackedBytes: 20 }
const envelopeOf = (payload: string, changed: Record<string, unknown> = {}) =>
  JSON.stringify({
    format: 1,
    keyId: releaseIdentity(KEY),
    payload: Buffer.from(payload).toString('base64url'),
    signature: sign(null, Buffer.from(payload), keyOf(1)).toString('base64url'),
    ...changed,
  })

const manifests: ReadonlyArray<Record<string, unknown>> = [
  {},
  { product: 'host' },
  { product: 'worker' },
  { product: 'workspace' },
  { product: null },
  { format: 2 },
  { version: '0.1.0' },
  { version: '0.1.10' },
  { version: '1.0.0' },
  { version: '01.1.1' },
  { version: '1.1' },
  { version: '1.1.1-beta' },
  { version: '1234567890.1.1' },
  { version: '123456789.0.0' },
  { sequence: 1 },
  { sequence: 0 },
  { sequence: 2.5 },
  { sequence: '2' },
  { sequence: Number.MAX_SAFE_INTEGER },
  { sequence: 2 ** 53 },
  { publishedAt: '2025-11-15T12:05:00Z' },
  { publishedAt: '2025-11-15T12:05:00.001Z' },
  { publishedAt: '2025-11-15' },
  { publishedAt: '2025-11-15T00:00:00+00:00' },
  { publishedAt: '2025-02-30T00:00:00Z' },
  { publishedAt: '2025-11-15T00:00:00.0Z' },
  { publishedAt: 'Sat, 15 Nov 2025 00:00:00 GMT' },
  { expiresAt: '2025-11-15T12:00:00Z' },
  { expiresAt: '2025-11-15T12:00:00.001Z' },
  { expiresAt: '2025-11-14T00:00:00Z' },
  { expiresAt: '2026-11-16T00:00:00Z' },
  { expiresAt: '2026-11-16T00:00:00.001Z' },
  { expiresAt: 'not a time' },
  { platform: 'darwin' },
  { arch: 'arm64' },
  { arch: 'ia32' },
  { updaterProtocol: 2 },
  { apiVersion: 0 },
  { storage: 'A'.repeat(64) },
  { storage: 'a'.repeat(63) },
  { files: 0 },
  { files: 50_000 },
  { files: 50_001 },
  { unpackedBytes: 4_294_967_296 },
  { unpackedBytes: 4_294_967_297 },
  { workerProtocol: 3 },
  { workerProtocol: 0 },
  { workerProtocol: 'three' },
  { added: 'later' },
  ...[
    { url: 'http://releases.example/host.tar.gz' },
    { url: 'https://someone@releases.example/host.tar.gz' },
    { url: 'https://releases.example/host.tar.gz#part' },
    { url: 'https://releases.example/host.tar.gz#' },
    { url: 'https://releases.example:8443/host.tar.gz?of=it' },
    { url: 'releases.example/host.tar.gz' },
    { bytes: 1_073_741_824 },
    { bytes: 1_073_741_825 },
    { bytes: 0 },
    { sha256: 'nope' },
  ].map((changed) => ({ archive: { ...manifest.archive, ...changed } })),
  { archive: null },
  { base },
  { base: null },
  ...[{ url: 'http://releases.example/base.tar.gz' }, { sha256: 'nope' }, { bytes: 0 }, { files: 0 }].map((changed) => ({
    base: { ...base, ...changed },
  })),
]

const text = JSON.stringify(manifest)
const envelopes: ReadonlyArray<{ readonly envelope: string; readonly keys?: ReadonlyArray<string> }> = [
  ...manifests.map((changed) => ({ envelope: envelopeOf(JSON.stringify({ ...manifest, ...changed })) })),
  // One that goes without a field.
  ...Object.keys(manifest).map((name) => ({
    envelope: envelopeOf(JSON.stringify(Object.fromEntries(Object.entries(manifest).filter(([key]) => key !== name)))),
  })),
  // The same field twice: the last of them is what it says.
  { envelope: envelopeOf(text.replace('"version":"0.1.1"', '"version":"no","version":"0.1.1"')) },
  { envelope: envelopeOf(text.replace('"version":"0.1.1"', '"version":"0.1.1","version":"no"')) },
  { envelope: envelopeOf(`\u{feff}${text}`) },
  { envelope: `\u{feff}${envelopeOf(text)}` },
  { envelope: envelopeOf('not JSON') },
  { envelope: envelopeOf(text, { format: 2 }) },
  { envelope: envelopeOf(text, { format: '1' }) },
  { envelope: envelopeOf(text, { added: 'later' }) },
  { envelope: envelopeOf(text, { keyId: releaseIdentity(OTHER) }) },
  { envelope: envelopeOf(text, { keyId: releaseIdentity(KEY).toUpperCase() }) },
  { envelope: envelopeOf(text, { payload: Buffer.from(text.replace('0.1.1', '9.9.9')).toString('base64url') }) },
  { envelope: envelopeOf(text, { signature: sign(null, Buffer.from(text), keyOf(2)).toString('base64url') }) },
  { envelope: envelopeOf(text, { signature: `${sign(null, Buffer.from(text), keyOf(1)).toString('base64url')}==` }) },
  { envelope: envelopeOf(text, { signature: sign(null, Buffer.from(text), keyOf(1)).toString('base64') }) },
  { envelope: envelopeOf(text, { signature: sign(null, Buffer.from(text), keyOf(1)).subarray(1).toString('base64url') }) },
  { envelope: envelopeOf(text, { signature: '' }) },
  { envelope: 'not JSON' },
  { envelope: '{}' },
  { envelope: envelopeOf(text), keys: [] },
  { envelope: envelopeOf(text), keys: [OTHER] },
  { envelope: envelopeOf(text), keys: [OTHER, KEY] },
  { envelope: envelopeOf(text), keys: [KEY, 'not a key'] },
  { envelope: envelopeOf(text), keys: ['not a key', KEY] },
  { envelope: envelopeOf(text), keys: Array.from({ length: 8 }, () => KEY) },
  { envelope: envelopeOf(text), keys: Array.from({ length: 9 }, () => KEY) },
  { envelope: envelopeOf(text), keys: [`\n${KEY.replaceAll('\n', '\r\n')} \n`] },
  { envelope: envelopeOf(text), keys: [` ${KEY}`] },
]

const taken = <A>(read: () => A): A | null => {
  try {
    return read()
  } catch {
    return null
  }
}

interface Entry {
  readonly path: string
  readonly type?:
    | 'File'
    | 'Directory'
    | 'SymbolicLink'
    | 'Link'
    | 'OldFile'
    | 'ContiguousFile'
    | 'FIFO'
    | 'ExtendedHeader'
    | 'NextFileHasLongPath'
  readonly text?: string
  readonly linkpath?: string
  readonly mode?: number
}
const tarOf = (entries: ReadonlyArray<Entry>) =>
  Buffer.concat([
    ...entries.flatMap((entry) => {
      const bytes = Buffer.from(entry.text ?? '')
      const header = new Header({
        path: entry.path,
        type: entry.type ?? 'File',
        size: bytes.length,
        mode: entry.mode ?? 0o600,
        ...(entry.linkpath === undefined ? {} : { linkpath: entry.linkpath }),
      })
      header.encode()
      if (header.block === undefined) throw new Error('No tar header')
      return [header.block, bytes, Buffer.alloc((512 - (bytes.length % 512)) % 512)]
    }),
    Buffer.alloc(1024),
  ])
const said = (name: string, value: string) => {
  const rest = ` ${name}=${value}\n`
  let length = rest.length + 1
  while (`${length}${rest}`.length !== length) length = `${length}${rest}`.length
  return `${length}${rest}`
}
const LONG = `${'deep/'.repeat(30)}program`
const x = { files: 1, unpackedBytes: 1 }
const a = { path: 'a', text: 'x' }
const archives: ReadonlyArray<{ readonly entries: ReadonlyArray<Entry>; readonly files: number; readonly unpackedBytes: number }> = [
  { entries: [a], ...x },
  {
    entries: [
      { path: 'bin/', type: 'Directory', mode: 0o755 },
      { path: 'bin/run', text: 'x', mode: 0o755 },
    ],
    ...x,
  },
  {
    entries: [
      { path: 'bin/run', text: 'x', mode: 0o644 },
      { path: 'bin/', type: 'Directory' },
    ],
    ...x,
  },
  { entries: [{ path: 'others', text: 'x', mode: 0o611 }], ...x },
  // One its owner may read. One nobody may, mode 0, this host refuses but as root, as it opens each file again by the mode it came
  // with to set its own. The Rust takes it under any account: it makes each file with the mode it ends with, 0600 or 0700, so
  // what is installed is the same and as private.
  { entries: [{ ...a, mode: 0o400 }], ...x },
  { entries: [{ path: 'empty' }, a], files: 2, unpackedBytes: 1 },
  { entries: [a], files: 2, unpackedBytes: 1 },
  { entries: [a], files: 1, unpackedBytes: 2 },
  { entries: [{ path: 'a', text: 'large' }], ...x },
  { entries: [a, { path: 'b' }], ...x },
  { entries: [{ path: '../escape', text: 'x' }], ...x },
  { entries: [{ path: 'in/../../escape', text: 'x' }], ...x },
  { entries: [{ path: './a', text: 'x' }], ...x },
  { entries: [{ path: 'a//b', text: 'x' }], ...x },
  { entries: [{ path: '/absolute', text: 'x' }], ...x },
  { entries: [{ path: 'a\\b', text: 'x' }], ...x },
  { entries: [{ path: 'bad\nname', text: 'x' }], ...x },
  { entries: [{ path: 'bad\u{7f}name', text: 'x' }], ...x },
  { entries: [{ path: 'né', text: 'x' }], ...x },
  { entries: [a, { path: 'link', type: 'SymbolicLink', linkpath: '../escape' }], ...x },
  { entries: [a, { path: 'link', type: 'Link', linkpath: 'a' }], ...x },
  { entries: [a, { path: 'pipe', type: 'FIFO' }], ...x },
  { entries: [{ ...a, type: 'OldFile' }], ...x },
  { entries: [{ ...a, type: 'ContiguousFile' }], ...x },
  { entries: [a, a], files: 2, unpackedBytes: 2 },
  { entries: [a, { path: 'a/', type: 'Directory' }], ...x },
  { entries: [a, { path: 'a/b', text: 'x' }], files: 2, unpackedBytes: 2 },
  { entries: [{ path: 'a/b', text: 'x' }, a], files: 2, unpackedBytes: 2 },
  { entries: [{ ...a, mode: 0o4600 }], ...x },
  { entries: [{ ...a, mode: 0o1600 }], ...x },
  { entries: [{ path: 'long', type: 'ExtendedHeader', text: said('path', LONG) }, a], ...x },
  { entries: [{ path: 'long', type: 'ExtendedHeader', text: said('path', '../escape') }, a], ...x },
  { entries: [{ path: 'long', type: 'ExtendedHeader', text: said('path', `a/${'b'.repeat(1022)}`) }, a], ...x },
  { entries: [{ path: 'long', type: 'ExtendedHeader', text: said('path', `a/${'b'.repeat(1023)}`) }, a], ...x },
  { entries: [{ path: 'long', type: 'NextFileHasLongPath', text: `${LONG}\0` }, a], ...x },
  { entries: [], ...x },
]

/** What an archive came to: each file by its path, what it holds and its mode; none where nothing came out of it. */
const extracted = async (archive: string, holds: { readonly files: number; readonly unpackedBytes: number }) => {
  const root = mkdtempSync(join(temporary(), 'archive-'))
  const file = join(root, 'release.tar')
  writeFileSync(file, Buffer.from(archive, 'base64'), { mode: 0o600 })
  const folder = join(root, 'stage')
  try {
    await extractRelease(file, folder, holds)
  } catch {
    return null
  }
  return Object.fromEntries(
    readdirSync(folder, { recursive: true, withFileTypes: true })
      .filter((entry) => entry.isFile())
      .map((entry) => join(entry.parentPath, entry.name))
      .toSorted()
      .map((path) => [path.slice(folder.length + 1), [readFileSync(path, 'utf8'), statSync(path).mode & 0o777]]),
  )
}

it.skipIf(process.platform !== 'linux')('takes and refuses the releases and archives kept in releases.json', async () => {
  const made = {
    storage: releaseInfo().storage,
    now: NOW,
    key: KEY,
    envelopes: envelopes.map(({ envelope, keys = [KEY] }) => ({
      envelope,
      ...(keys.length === 1 && keys[0] === KEY ? {} : { keys }),
      authentic: taken(() => authenticateRelease(Buffer.from(envelope), keys, 'x64'))?.id ?? null,
      verified:
        taken(() =>
          verifyRelease(Buffer.from(envelope), { keys, now: NOW, arch: 'x64', minimumSequence: 1, installedVersion: '0.1.0' }),
        ) !== null,
    })),
    archives: await Promise.all(
      archives.flatMap(({ entries, files, unpackedBytes }, index) =>
        // Each as a tar, and every third compressed too.
        [tarOf(entries), ...(index % 3 === 0 ? [gzipSync(tarOf(entries))] : [])].map(async (bytes) => {
          const archive = gzipSync(bytes, { level: 9 }).toString('base64')
          return { archive, files, unpackedBytes, holds: await extracted(bytes.toString('base64'), { files, unpackedBytes }) }
        }),
      ),
    ),
  }
  if (process.env.ALTHAR_WRITE_VECTORS === '1') writeFileSync(VECTORS, `${JSON.stringify(made, null, 1)}\n`)
  // By what each archive unpacks to: one Node's zlib packs the same bytes otherwise than another's.
  const unpacked = (bytes: Buffer): string =>
    bytes[0] === 0x1f && bytes[1] === 0x8b ? unpacked(gunzipSync(bytes)) : bytes.toString('base64')
  const opened = (kept: typeof made) => ({
    ...kept,
    archives: kept.archives.map((one) => ({ ...one, archive: unpacked(Buffer.from(one.archive, 'base64')) })),
  })
  expect(opened(made)).toEqual(opened(JSON.parse(readFileSync(VECTORS, 'utf8'))))
})
