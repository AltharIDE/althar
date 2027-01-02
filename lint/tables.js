import { fileURLToPath } from 'node:url'

import { layers as runtime } from '../packages/runtime/layers.js'
import { layers as kit } from '../packages/ui/layers.js'
import { structure as cli } from '../apps/cli/structure.js'
import { structure as desktop } from '../apps/desktop/structure.js'
import { structure as host } from '../apps/host/structure.js'
import { structure as report } from '../apps/report/structure.js'
import { structure as site } from '../apps/site/structure.js'
import { structure as brand } from '../brand/structure.js'
import { structure as access } from '../packages/access/structure.js'
import { structure as clientStore } from '../packages/client-store/structure.js'
import { structure as connectors } from '../packages/connectors/structure.js'
import { structure as contracts } from '../packages/contracts/structure.js'
import { structure as documents } from '../packages/documents/structure.js'
import { structure as domain } from '../packages/domain/structure.js'
import { structure as persistence } from '../packages/persistence-sqlite/structure.js'
import { structure as adapters } from '../packages/provider-adapters/structure.js'
import { structure as runtimeConformance } from '../packages/runtime-conformance/structure.js'
import { structure as skills } from '../packages/skills/structure.js'
import { structure as testing } from '../packages/testing/structure.js'
import { structure as transport } from '../packages/transport-node/structure.js'
import { structure as words } from '../packages/words/structure.js'
import { structure as workerProtocol } from '../packages/worker-protocol/structure.js'

/*
 * Each package's structure table (docs/decisions/foundations.md, "How the code is laid out"; lint/structure.js and
 * lint/names.js read them). A package with src/ has one at its root, structure.js, or, where its layers are a table
 * already, its layers.js (the runtime's and the kit's, which lint/layers.js reads too). A new package adds its table
 * here.
 *
 * structure.js says, under `root` (the package's src/):
 *   entries  the files allowed at the root, each `{ path, purpose }`: the package's entry points and its composition root;
 *   folders  the folders its code lives in, each `{ path, purpose }`, and `cap` with `why` where one holds more than
 *            twenty source files of its own;
 *   exempt   true while the package hasn't been moved into folders: neither rule reads it. The reorganization's pull
 *            request for the package takes it away (.github/measures.json counts the packages still exempt).
 * A layers table says the same by its modules: a file at the root it names is an entry, and a folder it names
 * (`workflow/**`, or a file in it) is a folder, whose layer says what it holds; an entry may be `{ path, cap, why }`.
 */

/** A table's entry, a path or one with more to say. */
const pathOf = (entry) => (typeof entry === 'string' ? entry : entry.path)

/** The folder a glob starts from: its path up to the name that holds its first wildcard. */
const globFolder = (glob) => glob.slice(0, Math.max(0, glob.lastIndexOf('/', glob.search(/[*?[{]/))))

/** A layers table as a structure table: its entries at the root, and the folders its entries name. */
export const fromLayers = (table) => {
  const entries = []
  const folders = []
  for (const layer of table.layers)
    for (const entry of [...(layer.modules ?? []), ...Object.values(layer.areas ?? {}).flat()]) {
      const path = pathOf(entry)
      if (!path.includes('/') && !/[*?[{]/.test(path)) entries.push({ path, purpose: layer.name })
      else {
        const folder = path.endsWith('/**')
          ? path.slice(0, -3)
          : /[*?[{]/.test(path)
            ? globFolder(path)
            : path.slice(0, path.lastIndexOf('/'))
        if (folder !== '' && !folders.some((one) => one.path === folder))
          folders.push({ path: folder, purpose: layer.name, ...(typeof entry === 'string' ? {} : { cap: entry.cap, why: entry.why }) })
      }
    }
  return { root: table.root, file: table.file, exempt: table.exempt === true, entries, folders }
}

/** A table as both rules read it: its package's folder, and its entries and folders by path. */
export const tableOf = (table) => {
  const read = 'layers' in table ? fromLayers(table) : table
  return {
    package: read.root.replace(/\/src$/, ''),
    root: read.root,
    file: read.file,
    exempt: read.exempt === true,
    entries: new Map((read.entries ?? []).map((entry) => [entry.path, entry.purpose])),
    folders: read.folders ?? [],
  }
}

export const TABLES = [
  runtime,
  kit,
  cli,
  desktop,
  host,
  report,
  site,
  brand,
  access,
  clientStore,
  connectors,
  contracts,
  documents,
  domain,
  persistence,
  adapters,
  runtimeConformance,
  skills,
  testing,
  transport,
  words,
  workerProtocol,
].map(tableOf)

/** The repository's root, from here: a file's path from it says which package it is in. */
export const REPOSITORY = fileURLToPath(new URL('..', import.meta.url))
  .replaceAll('\\', '/')
  .replace(/\/$/, '')

/** A file's path from `root`, with forward slashes; undefined outside it. */
export const pathFrom = (root, filename) => {
  const path = filename.replaceAll('\\', '/')
  const base = root.replaceAll('\\', '/')
  return path.startsWith(`${base}/`) ? path.slice(base.length + 1) : undefined
}

/** The table of the package a path from the root is in. */
export const tableAt = (tables, path) => tables.find((table) => path.startsWith(`${table.package}/`))
