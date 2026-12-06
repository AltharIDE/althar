import { readdirSync } from 'node:fs'

import { defineRule } from 'vite-plus/lint/plugins'

import { REPOSITORY, TABLES, pathFrom, tableAt } from './tables.js'

/*
 * No package is flat (docs/decisions/foundations.md, "How the code is laid out"). A package's src/ holds only its
 * entries at its root, and its code in folders, each named in the package's structure table (lint/tables.js) with
 * what it holds. This fails on a source file at the root that the table doesn't list as an entry; on a file in a
 * folder the table doesn't name (a folder inside one it names is that folder's own business); and on a folder that
 * holds more than twenty source files of its own, tests, stories and declarations apart, unless the table gives that
 * folder a cap of its own and says why. Past twenty, a folder is a list to scroll rather than a part to read, and it
 * splits along what its files do. A package without a table fails on every file of its src/, and a table that gives a
 * folder a cap without why fails on the table. A table marked `exempt` is read by neither rule, until its package is
 * moved.
 */

/** How many source files a folder may hold of its own, where its table gives it no cap. */
export const CAP = 20

const SOURCE = /\.[cm]?[jt]sx?$/
/** A test, a story or a declaration: what a folder holds beside its code, which it doesn't count. */
const ASIDE = /\.(?:test|spec|stories)\.[cm]?[jt]sx?$|\.d\.[cm]?ts$/

const counted = new Map()

/** How many source files a folder on the disk holds of its own. */
const sourcesIn = (folder) => {
  if (!counted.has(folder))
    try {
      counted.set(
        folder,
        readdirSync(folder, { withFileTypes: true }).filter((entry) => entry.isFile() && SOURCE.test(entry.name) && !ASIDE.test(entry.name))
          .length,
      )
    } catch {
      counted.set(folder, 0)
    }
  return counted.get(folder)
}

/** Whether a folder's cap says why, in a sentence: a cap that doesn't is no cap. */
const saysWhy = (folder) => typeof folder.why === 'string' && folder.why.trim().length >= 12

/**
 * The rule, over `tables`, for files whose paths are read from `root`, counting a folder's files with `count`: the
 * repository's, its tables and its disk, but where a test gives its own.
 */
export const structureRule = ({ root = REPOSITORY, tables = TABLES, count = sourcesIn } = {}) =>
  defineRule({
    meta: {
      type: 'problem',
      messages: {
        untabled:
          '{{package}} has no structure table: add {{package}}/structure.js, with its entries and the folders its code lives in, and list it in lint/tables.js.',
        entry:
          "{{path}} is at the root of {{root}}, which holds only the package's entries: move it into the folder of what it does, or, if it is an entry point, list it in {{table}} with what it is for.",
        unnamed:
          "{{path}} is in {{folder}}/, which {{table}} doesn't name: put it in a folder the table names, or add {{folder}} there with what it holds.",
        crowded:
          '{{folder}}/ holds {{count}} source files of its own, more than {{cap}}: split it into folders by what its files do, or give it a cap in {{table}} and say why.',
        unexplained:
          "{{table}} gives {{folder}}/ a cap of {{cap}} and doesn't say why: say why it holds more than {{default}} files, or take the cap away.",
        unsaid: '{{table}} lists {{path}} without what it is for: give it a purpose, a line.',
      },
    },
    create(context) {
      const path = pathFrom(root, context.filename)
      if (path === undefined) return {}
      const table = tableAt(tables, path)
      if (table === undefined) {
        const unlisted = /^((?:packages|apps)\/[^/]+|brand)\/src\//.exec(path)?.[1]
        return unlisted === undefined
          ? {}
          : { Program: (node) => context.report({ node, messageId: 'untabled', data: { package: unlisted } }) }
      }
      if (path === table.file)
        return {
          Program(node) {
            for (const folder of table.folders.filter((one) => one.cap !== undefined && !saysWhy(one)))
              context.report({
                node,
                messageId: 'unexplained',
                data: { table: table.file, folder: folder.path, cap: folder.cap, default: CAP },
              })
            for (const one of [...table.folders, ...[...table.entries].map(([entry, purpose]) => ({ path: entry, purpose }))])
              if (typeof one.purpose !== 'string' || one.purpose.trim() === '')
                context.report({ node, messageId: 'unsaid', data: { table: table.file, path: one.path } })
          },
        }
      if (table.exempt || !path.startsWith(`${table.root}/`)) return {}
      const inside = path.slice(table.root.length + 1)
      const cut = inside.lastIndexOf('/')
      const folder = cut < 0 ? '' : inside.slice(0, cut)
      const name = inside.slice(cut + 1)
      const aside = ASIDE.test(name)
      return {
        Program(node) {
          const data = { path: inside, root: table.root, table: table.file, folder }
          if (folder === '' && !aside && !table.entries.has(name)) context.report({ node, messageId: 'entry', data })
          if (folder !== '' && !table.folders.some((one) => folder === one.path || folder.startsWith(`${one.path}/`)))
            context.report({ node, messageId: 'unnamed', data })
          if (aside) return
          const own = table.folders.find((one) => one.path === folder)
          const cap = own?.cap !== undefined && saysWhy(own) ? own.cap : CAP
          const files = count(folder === '' ? `${root}/${table.root}` : `${root}/${table.root}/${folder}`)
          if (files > cap)
            context.report({
              node,
              messageId: 'crowded',
              data: { ...data, folder: folder === '' ? table.root : `${table.root}/${folder}`, count: files, cap },
            })
        },
      }
    },
  })

export const structure = structureRule()
