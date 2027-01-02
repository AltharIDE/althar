import { chmodSync, copyFileSync, mkdirSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

import { written } from '../../desktop/scripts/notices.ts'
import { assertGlibc } from '../../native/scripts/package/needs.ts'
import { runtimeNotices, tripleOf } from '../../native/scripts/package/notices.ts'

/*
 * What a release runs on, put in one folder for `package-release` to take it from (`ALTHAR_HOST_RUNTIME`, src/updates/bundle.ts):
 * the Rust runtime as it was built, what each release's commands are where it carries them out, and the licences of what it is
 * made with.
 *
 *   bun scripts/runtimeRelease.ts <the program built> <folder>
 *
 * It fails where the program needs a newer C library than the README says a workspace's computer has to have.
 */
const [program, folder] = process.argv.slice(2)
if (program === undefined || folder === undefined) throw new Error('Name the program built, and a folder to put it in.')
const root = resolve(import.meta.dirname, '../../..')
assertGlibc(program)
mkdirSync(folder, { recursive: true })
copyFileSync(program, join(folder, 'althar-runtime'))
chmodSync(join(folder, 'althar-runtime'), 0o755)
for (const entry of ['althar-host.js', 'althar-worker.js'])
  copyFileSync(join(root, 'apps/runtime/crates/host/release', entry), join(folder, entry))
copyFileSync(join(root, 'LICENSE'), join(folder, 'LICENSE'))
writeFileSync(join(folder, 'THIRD_PARTY_NOTICES.txt'), written(runtimeNotices(tripleOf('linux', process.arch))))
