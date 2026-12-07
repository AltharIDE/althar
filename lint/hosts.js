import { defineRule } from 'vite-plus/lint/plugins'

/*
 * What differs between code hosts is said by each host's adapter, behind its port (docs/plans/refactor.md, 3.2;
 * docs/decisions/foundations.md, A feature ships for every service that can have it): what one connection's host can do
 * (`capabilities`), what its product does its own way, the same on every connection (`hosting`: its words, the ref a
 * change's head is kept at, the calls past the model built as it takes them), and whether a tracker's issues are a
 * repository's (`TrackerCapabilities.repositories`). The runtime asks those. Compared by its name, a host's difference
 * is written again wherever it matters and missed where it isn't, and a new host means finding every place: the runtime
 * did so 63 times. This fails, in the runtime's `src`, on a code host's product or service name (github, gitlab,
 * bitbucket, bitbucket_cloud, bitbucket_dc, in any case, under any cast) compared with `===`, `!==`, `==`, `!=` or
 * `Object.is`, as a `case`, matched with `startsWith` (a start of one too, `bitbucket_`), `endsWith`, `includes`, `indexOf`
 * or a set's `has`, named in a regex as a product's id, looked for in a list written there or held in a constant, made into a set or a map,
 * or as a key of an object, whatever its case and computed or not: a table by host decides by the name as a comparison
 * does, so an object whose key only happens to be one (`{ github }`) names the property otherwise. Naming a host as a
 * value it is given passes. Where a name is no host's difference, the line says why with
 * `oxlint-disable-next-line althar/no-host-names`:
 *
 * - a skill's source in the skill store, `github` for one added from a GitHub repository (packages/skills), which names
 *   where the skill came from, not a connection's host (agentTools.ts).
 */

/** The code hosts' products, and their services, as the connectors name them. */
const HOSTS = new Set(['github', 'gitlab', 'bitbucket', 'bitbucket_cloud', 'bitbucket_dc'])
const COMPARED = new Set(['===', '!==', '==', '!='])
const MATCHED = new Set(['endsWith', 'includes', 'indexOf', 'lastIndexOf', 'has'])
const LOOKED_FOR = new Set(['includes', 'indexOf', 'lastIndexOf', 'some', 'find', 'has'])
/**
 * A host's name in a regex's pattern as a product's id, a word of its own: `/^bitbucket/`, `/gitlab$/`. Not as an address
 * (`github\.com`), a scheme or a prefix of a line (`github:`, `GitLab:`) or a token's start (`github_pat_`), which name
 * where something is or what a server wrote, whatever the host.
 */
const NAMED = /(?:^|[^a-z])(github|gitlab|bitbucket(?:_cloud|_dc)?)(?![a-z_:\\.])/i
/** The shortest start of a host's name `startsWith` is taken to look for one by: `gith`, `bitbucket_`, never `git`. */
const PREFIX = 4

/** What a value is under a cast, `satisfies`, `!` or brackets. */
const bare = (node) =>
  node !== null &&
  node !== undefined &&
  ['TSAsExpression', 'TSSatisfiesExpression', 'TSNonNullExpression', 'TSTypeAssertion', 'ParenthesizedExpression'].includes(node.type)
    ? bare(node.expression)
    : node

/** A string a node says: a string, or a template with nothing in it, under any cast; undefined for anything else. */
const said = (node) => {
  const value = bare(node)
  return value?.type === 'Literal' && typeof value.value === 'string'
    ? value.value
    : value?.type === 'TemplateLiteral' && value.expressions.length === 0
      ? value.quasis[0]?.value.cooked
      : undefined
}

/** The host a node names, in any case; undefined for anything else. */
const hostOf = (node) => {
  const value = said(node)
  return value !== undefined && HOSTS.has(value.toLowerCase()) ? value : undefined
}

/** The host a start of a name looks for: a host's name, or a start of one long enough to be no other word's. */
const startOf = (node) => {
  const value = said(node)
  const start = value?.toLowerCase()
  return start !== undefined && start.length >= PREFIX && [...HOSTS].some((host) => host.startsWith(start)) ? value : undefined
}

/** A list written out with a host's name in it: `['github', 'gitlab']`, under any cast. */
const listOf = (node) => {
  const list = bare(node)
  return list?.type === 'ArrayExpression' ? list.elements.map(hostOf).find((name) => name !== undefined) : undefined
}

/** A set or a map made of a host's names: `new Set(['github'])`, `new Map([['github', 5_000]])`. */
const madeOf = (node) => {
  if (node.callee.type !== 'Identifier' || !['Set', 'Map', 'WeakMap'].includes(node.callee.name)) return undefined
  const list = bare(node.arguments[0])
  if (list?.type !== 'ArrayExpression') return undefined
  return node.callee.name === 'Set'
    ? listOf(list)
    : list.elements.map((entry) => (bare(entry)?.type === 'ArrayExpression' ? hostOf(bare(entry).elements[0]) : undefined)).find(Boolean)
}

/** `x.startsWith`, `x['includes']`: the name a member is read by. */
const propertyOf = (node) =>
  node.computed ? (node.property.type === 'Literal' ? String(node.property.value) : undefined) : node.property.name

/** A property's key as written: its name, or a string, computed or not. */
const keyOf = (node) => (node.computed ? said(node.key) : node.key.type === 'Identifier' ? node.key.name : said(node.key))

export const noHostNames = defineRule({
  meta: {
    type: 'problem',
    messages: {
      named:
        '{{name}} is a code host’s name, decided by here. What differs between code hosts is said by the host’s adapter: ask its `hosting` or `capabilities` (packages/connectors/src/model/model.ts), or a tracker’s `repositories`, never its name (docs/plans/refactor.md, 3.2).',
      keyed:
        '{{name}} keys this object by a code host’s name: a table by host decides by the name as a comparison does. What a host has its own goes in its adapter (`hosting`, packages/connectors/src/model/model.ts) and is read from the host; where nothing is decided by it, name the property otherwise (docs/plans/refactor.md, 3.2).',
    },
  },
  create(context) {
    const report = (node, name, messageId = 'named') => context.report({ node, messageId, data: { name } })
    /** Lists of a host's names held in a constant, by its name, and the calls that look in one, reported once the file is read. */
    const held = new Map()
    const looked = []
    return {
      BinaryExpression(node) {
        if (!COMPARED.has(node.operator)) return
        const name = hostOf(node.left) ?? hostOf(node.right)
        if (name !== undefined) report(node, name)
      },
      SwitchCase(node) {
        const name = hostOf(node.test)
        if (name !== undefined) report(node, name)
      },
      Literal(node) {
        // `/^bitbucket/.test(product)`, `product.match(/gitlab/)`
        const name = node.regex === undefined ? undefined : NAMED.exec(node.regex.pattern)?.[1]
        if (name !== undefined) report(node, name)
      },
      NewExpression(node) {
        const name = madeOf(node)
        if (name !== undefined) report(node, name)
      },
      VariableDeclarator(node) {
        // `const HOSTS = ['github', 'gitlab']`, looked in later.
        const name = node.id.type === 'Identifier' ? listOf(node.init) : undefined
        if (name !== undefined) held.set(node.id.name, name)
      },
      CallExpression(node) {
        const callee = node.callee
        // `Object.is(product, 'github')`
        if (callee.type === 'MemberExpression' && bare(callee.object)?.type === 'Identifier' && bare(callee.object).name === 'Object') {
          const name = propertyOf(callee) === 'is' ? node.arguments.map(hostOf).find((one) => one !== undefined) : undefined
          if (name !== undefined) report(node, name)
          return
        }
        if (callee.type !== 'MemberExpression') return
        const property = propertyOf(callee)
        // `product.startsWith('bitbucket_')`, `product.includes('gitlab')`
        const matched =
          property === 'startsWith' ? startOf(node.arguments[0]) : MATCHED.has(property) ? hostOf(node.arguments[0]) : undefined
        // `['github', 'gitlab'].includes(product)`, `(['github'] as const).includes(product)`
        const listed = LOOKED_FOR.has(property) ? listOf(callee.object) : undefined
        const name = matched ?? listed
        if (name !== undefined) report(node, name)
        else if (LOOKED_FOR.has(property) && bare(callee.object)?.type === 'Identifier')
          looked.push({ node, list: bare(callee.object).name })
      },
      Property(node) {
        // A table by host: `{ github: 5_000, ['gitlab']: 3_600, GitHub: … }`.
        if (node.parent?.type !== 'ObjectExpression') return
        const key = keyOf(node)
        if (typeof key === 'string' && HOSTS.has(key.toLowerCase())) report(node, key, 'keyed')
      },
      'Program:exit'() {
        for (const { node, list } of looked) if (held.has(list)) report(node, held.get(list))
      },
    }
  },
})
