import { readdirSync } from 'node:fs'

import { defineRule } from 'vite-plus/lint/plugins'

import { REPOSITORY, TABLES, pathFrom, tableAt } from './tables.js'

/*
 * How files and folders are named (docs/decisions/foundations.md, "How the code is laid out"). A source file is
 * camelCase (`sessionTurns.ts`), but a .tsx file whose main export is a React component, which is PascalCase, after
 * it (`TaskCard.tsx`). A file's main export is its default, or else the export named as the file is, or else its first
 * component, or else its first export. A component is a function named in PascalCase, or one with no name that returns
 * JSX, `memo` or `forwardRef` of one, or a class of React's: a camelCase function that returns JSX renders a part, and
 * a `use` one is a hook. Every folder in a package is camelCase too.
 *
 * Named otherwise and allowed: a test, spec, story, benchmark, fixture, worker or config, which is named after what it
 * covers or the tool's own way (`TaskCard.stories.tsx`, `stories.thread.test.tsx`, `vite.node.config.ts`); a
 * declaration (`.d.ts`); a migration (`0111_goal_setters.ts`, or a folder of its name, `0001_initial/`, in a
 * `migrations` folder); generated code, which is the Protobuf code buf writes, in a `src/gen` folder
 * (packages/worker-protocol/buf.gen.yaml); a component's folder in PascalCase, which keeps its name rather than change
 * it in case alone, as a checkout on a Mac or on Windows doesn't follow: one named after the component it holds
 * (`TaskCard/`, holding `TaskCard.tsx`), or after the family of components or stories it holds (`ClearChat/`, holding
 * `ClearChatDialog.tsx` and `ClearedLine.tsx`), and in tests/ one that mirrors such a folder of src/; and a folder of a
 * tool's own, whose name starts with `.` or `__` (`.storybook`, `__snapshots__`). A package whose table is `exempt`
 * (lint/tables.js) isn't read, until it is moved.
 */

const CAMEL = /^[a-z][a-zA-Z0-9]*$/
const PASCAL = /^[A-Z][a-zA-Z0-9]*$/
const SOURCE = /\.(?:[cm]?ts|tsx)$/
/** A file with a role, named after what it covers: its name, more words after dots, the role, and the extension. */
const ROLE = /^([^.]+)((?:\.[^.]+)*)\.(?:test|spec|stories|bench|fixture|worker|config)\.(?:[cm]?ts|tsx)$/
const MIGRATION = /(?:^|\/)migrations\/\d{4}_[a-z0-9_]+\.ts$/
/** A migration's own folder, named as its file would be. */
const MIGRATION_FOLDER = /^\d{4}_[a-z0-9_]+$/
const GENERATED = /(?:^|\/)src\/gen\//

/** A component's file, or its stories, named in PascalCase. */
const COMPONENT_FILE = /^[A-Z][a-zA-Z0-9]*(?:\.stories)?\.tsx$/

/** Whether a folder on the disk holds a component's file of its own. */
const holdsComponentAt = (folder) => {
  try {
    return readdirSync(folder).some((name) => COMPONENT_FILE.test(name))
  } catch {
    return false
  }
}

/** `measure-startup`, `Sessions` and `task_card` as camelCase. */
export const camelOf = (name) =>
  name
    .split(/[-_\s.]+/)
    .filter((part) => part !== '')
    .map((part, at) => (at === 0 ? part[0].toLowerCase() + part.slice(1) : part[0].toUpperCase() + part.slice(1)))
    .join('')

export const pascalOf = (name) => {
  const camel = camelOf(name)
  return camel[0].toUpperCase() + camel.slice(1)
}

const SKIPPED = new Set(['parent', 'loc', 'range'])

/** Whether a node holds JSX anywhere inside it; `functions` false stops at a function inside it. */
const holdsJsx = (node, functions = true) => {
  if (node === null || typeof node !== 'object') return false
  if (Array.isArray(node)) return node.some((one) => holdsJsx(one, functions))
  if (node.type === 'JSXElement' || node.type === 'JSXFragment') return true
  if (!functions && /Function/.test(node.type ?? '')) return false
  return Object.keys(node).some((key) => !SKIPPED.has(key) && typeof node[key] === 'object' && holdsJsx(node[key], functions))
}

/** Whether a function returns JSX: its expression, or what one of its own returns gives back. */
const returnsJsx = (fn) => {
  if (fn.body?.type !== 'BlockStatement') return holdsJsx(fn.body)
  const returns = []
  const look = (node) => {
    if (node === null || typeof node !== 'object') return
    if (Array.isArray(node)) return node.forEach(look)
    if (node.type === 'ReturnStatement') returns.push(node.argument)
    if (/Function/.test(node.type ?? '')) return
    for (const key of Object.keys(node)) if (!SKIPPED.has(key) && typeof node[key] === 'object') look(node[key])
  }
  look(fn.body.body)
  return returns.some((value) => holdsJsx(value))
}

const WRAPPERS = new Set(['memo', 'forwardRef', 'React.memo', 'React.forwardRef'])
const CLASSES = new Set(['Component', 'PureComponent', 'React.Component', 'React.PureComponent'])

const nameOf = (node) =>
  node?.type === 'Identifier'
    ? node.name
    : node?.type === 'MemberExpression'
      ? `${nameOf(node.object)}.${nameOf(node.property)}`
      : undefined

/**
 * Whether a value, by the name it goes by, is a React component, following a name to what the file declares by it. A
 * function is one where its name is in PascalCase, as React and its rules of hooks tell one (a camelCase function that
 * returns JSX renders a part, and a `use` one is a hook), or where it has no name of its own and returns JSX; so is
 * `memo` or `forwardRef` of one, and a class of React's.
 */
const isComponent = (value, name, declared, depth = 0) => {
  if (value === null || value === undefined || depth > 8) return false
  const named = name === undefined ? undefined : PASCAL.test(name)
  switch (value.type) {
    case 'FunctionDeclaration':
    case 'FunctionExpression':
    case 'ArrowFunctionExpression':
      return named ?? returnsJsx(value)
    case 'ClassDeclaration':
    case 'ClassExpression':
      return CLASSES.has(nameOf(value.superClass) ?? '')
    case 'CallExpression':
      return WRAPPERS.has(nameOf(value.callee) ?? '') && named !== false && isComponent(value.arguments[0], undefined, declared, depth + 1)
    case 'Identifier':
      return isComponent(declared.get(value.name), value.name, declared, depth + 1)
    case 'TSAsExpression':
    case 'TSSatisfiesExpression':
    case 'TSNonNullExpression':
    case 'ParenthesizedExpression':
      return isComponent(value.expression, name, declared, depth + 1)
    default:
      return false
  }
}

/**
 * The file's main export, by name, and whether it is a component: its default, or else the export named as the file is,
 * or else its first component (a .tsx file is one for its components), or else its first export.
 */
const mainExport = (program, stem) => {
  const declared = new Map()
  const exported = []
  const declare = (declaration, into) => {
    if (declaration === null || declaration === undefined) return
    if ((declaration.type === 'FunctionDeclaration' || declaration.type === 'ClassDeclaration') && declaration.id)
      into.push([declaration.id.name, declaration])
    if (declaration.type === 'VariableDeclaration')
      for (const one of declaration.declarations) if (one.id.type === 'Identifier') into.push([one.id.name, one.init])
  }
  for (const statement of program.body) {
    const local = []
    declare(statement.type === 'ExportNamedDeclaration' ? statement.declaration : statement, local)
    for (const [name, value] of local) declared.set(name, value)
    if (statement.type === 'ExportNamedDeclaration' && statement.exportKind !== 'type') {
      exported.push(...local)
      if (statement.source === null || statement.source === undefined)
        for (const specifier of statement.specifiers ?? [])
          if (specifier.exportKind !== 'type')
            exported.push([nameOf(specifier.exported) ?? specifier.exported?.value, { type: 'Identifier', name: nameOf(specifier.local) }])
    }
  }
  const fallback = program.body.find((statement) => statement.type === 'ExportDefaultDeclaration')
  if (fallback !== undefined) {
    const value = fallback.declaration
    const own = value.id?.name ?? (value.type === 'Identifier' ? value.name : undefined)
    return { name: own ?? 'its default export', component: isComponent(value, own, declared) }
  }
  const component = ([name, value]) => isComponent(value, name, declared)
  // Named as the file is: exactly, where a file exports a component and a value its name differs from in case alone.
  const found =
    exported.find(([name]) => name === 'default' || name === stem) ??
    exported.find(([name]) => name?.toLowerCase() === stem.toLowerCase()) ??
    exported.find(component) ??
    exported[0]
  return found === undefined ? undefined : { name: found[0] === 'default' ? 'its default export' : found[0], component: component(found) }
}

/**
 * The rule, for files whose paths are read from `root`, over `tables`, finding a component's folder's file with
 * `holdsComponent`: the repository's, its tables and its disk, but where a test gives its own.
 */
export const namesRule = ({ root = REPOSITORY, tables = TABLES, holdsComponent = holdsComponentAt } = {}) =>
  defineRule({
    meta: {
      type: 'problem',
      messages: {
        camel: '{{name}} is named as no source file is: name it {{suggested}}, in camelCase.',
        component: "{{name}}'s main export, {{main}}, is a React component: name the file after it, in PascalCase, as {{suggested}}.",
        notComponent: "{{name}}'s main export, {{main}}, isn't a React component: name the file {{suggested}}, in camelCase.",
        role: '{{name}} is named after what it covers and what it is, as {{suggested}}: its name in camelCase or PascalCase, and more words after dots in camelCase.',
        folder: '{{folder}}/, which holds {{path}}, is named as no folder is: name it {{suggested}}, in camelCase.',
      },
    },
    create(context) {
      const filename = context.filename.replaceAll('\\', '/')
      const path = pathFrom(root, filename) ?? filename
      const table = tableAt(tables, path)
      if (table?.exempt === true) return {}
      const name = path.slice(path.lastIndexOf('/') + 1)
      const folders =
        table === undefined
          ? []
          : path
              .slice(table.package.length + 1)
              .split('/')
              .slice(0, -1)
      return {
        Program(node) {
          folders.forEach((folder, at) => {
            if (CAMEL.test(folder) || folder.startsWith('.') || folder.startsWith('__')) return
            if (MIGRATION_FOLDER.test(folder) && folders[at - 1] === 'migrations') return
            // A component's own folder keeps its name: renaming a folder in case alone misleads a Mac's and Windows' checkouts.
            // A test's folder is the one of src/ it mirrors.
            const under = folders.slice(0, at + 1)
            const place = `${root}/${table.package}/${under.join('/')}`
            const mirrored = under[0] === 'tests' ? `${root}/${table.root}/${under.slice(1).join('/')}` : undefined
            if (PASCAL.test(folder) && (holdsComponent(place) || (mirrored !== undefined && holdsComponent(mirrored)))) return
            context.report({ node, messageId: 'folder', data: { folder, path, suggested: camelOf(folder) } })
          })
          if (!SOURCE.test(name) || /\.d\.[cm]?ts$/.test(name) || MIGRATION.test(path) || GENERATED.test(path)) return
          const role = ROLE.exec(name)
          if (role !== null) {
            const [, first = '', more = ''] = role
            const words = more.split('.').slice(1)
            if (!(CAMEL.test(first) || PASCAL.test(first)) || !words.every((word) => CAMEL.test(word))) {
              const suggested = name.replace(
                `${first}${more}`,
                [CAMEL.test(first) || PASCAL.test(first) ? first : camelOf(first), ...words.map(camelOf)].join('.'),
              )
              context.report({ node, messageId: 'role', data: { name, suggested } })
            }
            return
          }
          const extension = /\.(?:[cm]?ts|tsx)$/.exec(name)[0]
          const stem = name.slice(0, -extension.length)
          const main = extension === '.tsx' ? mainExport(node, stem) : undefined
          const component = main?.component === true
          if (component && !PASCAL.test(stem)) {
            const suggested = `${PASCAL.test(main.name) ? main.name : pascalOf(stem)}${extension}`
            context.report({ node, messageId: 'component', data: { name, main: main.name, suggested } })
          } else if (!component && !CAMEL.test(stem)) {
            const suggested = `${camelOf(stem)}${extension}`
            if (main !== undefined && PASCAL.test(stem))
              context.report({ node, messageId: 'notComponent', data: { name, main: main.name, suggested } })
            else context.report({ node, messageId: 'camel', data: { name, suggested } })
          }
        },
      }
    },
  })

export const fileNames = namesRule()
