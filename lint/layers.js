import { statSync } from 'node:fs'

import { defineRule } from 'vite-plus/lint/plugins'

import { layers as runtime } from '../packages/runtime/layers.js'
import { layers as kit } from '../packages/ui/layers.js'

/*
 * Layers as a table (packages/runtime/ARCHITECTURE.md, "Where a file goes"; packages/ui/ARCHITECTURE.md, "Layers"). A
 * table places every module of a folder in a layer, top to bottom, and a module imports only from its own layer and the
 * ones below it: so it can be read, and changed, knowing only what is under it, and the import cycles the runtime once
 * had (a split file's parts importing it back through its re-exports) can't start again. The areas of one layer may
 * import each other, and import/no-cycle keeps them from going round, unless the layer keeps them apart, as the kit's
 * parts are: then an area imports only from itself and the layers below. This fails on an import of a module in a
 * higher layer or in an area kept apart, and on a module the table doesn't place: a new file picks its layer. An
 * `import type` may point anywhere: it loads nothing, and the modules that need one name the options, events or errors
 * of what is above them. An import the table lists as an exception passes.
 */

const TABLES = [runtime, kit]

/** `host.ts`, `workflow/**`, `elsewhere/*.ts`: an entry of the table, as a test of a path. `**` is any folders, `*` any name. */
const patternOf = (entry) =>
  entry.includes('*')
    ? new RegExp(
        `^${entry
          .split(/(\*\*\/?|\*)/)
          .map((part) =>
            part === '**' ? '.*' : part === '**/' ? '(?:.*/)?' : part === '*' ? '[^/]*' : part.replace(/[.+?^${}()|[\]\\]/g, '\\$&'),
          )
          .join('')}$`,
      )
    : undefined

/**
 * Each module's place in a table, `{ layer, at, area }`, by its path under the table's root: a name before a folder.
 * An entry is its path, or `{ path, cap, why }` where its folder holds more files than lint/structure.js allows.
 */
export const placesOf = (table) => {
  const exact = new Map()
  const globs = []
  table.layers.forEach((layer, at) => {
    for (const [area, entries] of Object.entries(layer.areas ?? { [layer.name]: layer.modules }))
      for (const entry of entries) {
        const path = typeof entry === 'string' ? entry : entry.path
        const place = { layer: layer.name, at, area }
        const pattern = patternOf(path)
        if (pattern) globs.push({ pattern, place })
        else exact.set(path, place)
      }
  })
  return (path) => exact.get(path) ?? globs.find(({ pattern }) => pattern.test(path))?.place
}

/**
 * `./x`, imported from `a/b.ts`: the path under the root of the module it names, where the table places it. `isFile`
 * says which of the paths it could be is there (`x.tsx`, `x.module.css`); where none is, as for a file a test names,
 * it is taken to be `.ts`.
 */
export const targetOf = (placeOf, from, source, isFile = () => false) => {
  const parts = from.split('/').slice(0, -1)
  for (const part of source.split('/')) {
    if (part === '..') parts.pop()
    else if (part !== '.' && part !== '') parts.push(part)
  }
  const base = parts.join('/')
  const placed = [`${base}.ts`, `${base}.tsx`, `${base}/index.ts`, `${base}/index.tsx`, base].filter((path) => placeOf(path) !== undefined)
  return placed.find(isFile) ?? placed[0]
}

/** Whether `path` is a file on the disk. */
const isFileAt = (path) => {
  try {
    return statSync(path).isFile()
  } catch {
    return false
  }
}

const tables = TABLES.map((table) => ({
  ...table,
  placeOf: placesOf(table),
  excepted: new Set(table.exceptions.map((exception) => `${exception.from} ${exception.to}`)),
}))

/** The table whose folder holds `filename`, the folder, and the file's path under it. */
const tableOf = (filename) => {
  const path = filename.replaceAll('\\', '/')
  for (const table of tables) {
    const at = path.lastIndexOf(`/${table.root}/`)
    if (at >= 0) return { table, folder: path.slice(0, at + table.root.length + 2), path: path.slice(at + table.root.length + 2) }
  }
  return undefined
}

export const layers = defineRule({
  meta: {
    type: 'problem',
    messages: {
      unplaced: '{{path}} has no layer: place it in {{table}}, in the lowest layer whose modules it needs, beside the modules it is like.',
      upward:
        '{{path}}, in {{from}}, imports {{target}}, in {{to}} above it: move what it needs to a module of {{from}} or below, where that belongs, or {{path}} up, if it belongs there. A type alone is imported with import type.',
      beside:
        "{{path}}, in {{from}}, imports {{target}}, in {{to}}, and the areas of {{layer}} don't import each other: take the part as a slot the consumer fills, or move what both need to a layer below. A type alone is imported with import type.",
    },
  },
  create(context) {
    const found = tableOf(context.filename)
    if (found === undefined) return {}
    const { table, folder, path } = found
    const here = table.placeOf(path)
    const check = (node) => {
      const source = node.source?.value
      if (here === undefined || typeof source !== 'string' || !source.startsWith('.')) return
      if (node.importKind === 'type' || node.exportKind === 'type') return
      const target = targetOf(table.placeOf, path, source, (under) => isFileAt(`${folder}${under}`))
      if (target === undefined) return
      const there = table.placeOf(target)
      const beside = there.at === here.at && there.area !== here.area && table.layers[here.at].apart === true
      if (there.at > here.at || (there.at === here.at && !beside) || table.excepted.has(`${path} ${target}`)) return
      if (beside)
        context.report({
          node: node.source,
          messageId: 'beside',
          data: { path, from: here.area, target, to: there.area, layer: here.layer },
        })
      else context.report({ node: node.source, messageId: 'upward', data: { path, from: here.layer, target, to: there.layer } })
    }
    return {
      Program(node) {
        if (here === undefined) context.report({ node, messageId: 'unplaced', data: { path, table: table.file } })
      },
      ImportDeclaration: check,
      ExportNamedDeclaration: check,
      ExportAllDeclaration: check,
      ImportExpression: (node) => node.source.type === 'Literal' && check(node),
    }
  },
})
