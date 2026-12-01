import { defineRule } from 'vite-plus/lint/plugins'

/*
 * What differs between code hosts is said by each host's adapter, behind its port (docs/plans/refactor.md, 3.2;
 * docs/decisions/foundations.md, A feature ships for every service that can have it): what one connection's host can do
 * (`capabilities`), what its product does its own way, the same on every connection (`hosting`: its words, the ref a
 * change's head is kept at, the calls past the model built as it takes them), and whether a tracker's issues are a
 * repository's (`TrackerCapabilities.repositories`). The runtime asks those. Compared by its name, a host's difference
 * is written again wherever it matters and missed where it isn't, and a new host means finding every place: the runtime
 * did so 63 times. This fails, in the runtime's `src`, on a code host's product or service name (github, gitlab,
 * bitbucket, bitbucket_cloud, bitbucket_dc, in any case) compared with `===`, `!==`, `==` or `!=`, as a `case`, matched
 * with `startsWith`, `endsWith`, `includes`, `indexOf` or a set's `has`, looked for in a list written there, or as a key of
 * a table by host. Naming a host where nothing is decided by it, as a value it is given, passes. Where a name is no host's
 * difference, the line says why with `oxlint-disable-next-line althar/no-host-names`:
 *
 * - a skill's source in the skill store, `github` for one added from a GitHub repository (packages/skills), which names
 *   where the skill came from, not a connection's host (agentTools.ts).
 */

/** The code hosts' products, and their services, as the connectors name them. */
const HOSTS = new Set(['github', 'gitlab', 'bitbucket', 'bitbucket_cloud', 'bitbucket_dc'])
const COMPARED = new Set(['===', '!==', '==', '!='])
const MATCHED = new Set(['startsWith', 'endsWith', 'includes', 'indexOf', 'lastIndexOf', 'has'])
const LOOKED_FOR = new Set(['includes', 'indexOf', 'lastIndexOf', 'some', 'find', 'has'])

/** The host a node names: a string, or a template with nothing in it, that is a host's name; undefined for anything else. */
const hostOf = (node) => {
  const value =
    node?.type === 'Literal' && typeof node.value === 'string'
      ? node.value
      : node?.type === 'TemplateLiteral' && node.expressions.length === 0
        ? node.quasis[0]?.value.cooked
        : undefined
  return value !== undefined && HOSTS.has(value.toLowerCase()) ? value : undefined
}

/** A list written out with a host's name in it: `['github', 'gitlab']`, or `new Set([…])` of one. */
const listOf = (node) => {
  const list = node?.type === 'NewExpression' && node.callee.type === 'Identifier' && node.callee.name === 'Set' ? node.arguments[0] : node
  return list?.type === 'ArrayExpression' ? list.elements.map(hostOf).find((name) => name !== undefined) : undefined
}

/** `x.startsWith`, `x['includes']`: the name a member is read by. */
const propertyOf = (node) =>
  node.computed ? (node.property.type === 'Literal' ? String(node.property.value) : undefined) : node.property.name

export const noHostNames = defineRule({
  meta: {
    type: 'problem',
    messages: {
      named:
        '{{name}} is a code host’s name, decided by here. What differs between code hosts is said by the host’s adapter: ask its `hosting` or `capabilities` (packages/connectors/src/model.ts), or a tracker’s `repositories`, never its name (docs/plans/refactor.md, 3.2).',
    },
  },
  create(context) {
    const report = (node, name) => context.report({ node, messageId: 'named', data: { name } })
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
      CallExpression(node) {
        const callee = node.callee
        if (callee.type !== 'MemberExpression') return
        const property = propertyOf(callee)
        // `product.startsWith('bitbucket')`
        const matched = MATCHED.has(property) ? hostOf(node.arguments[0]) : undefined
        // `['github', 'gitlab'].includes(product)`
        const listed = LOOKED_FOR.has(property) ? listOf(callee.object) : undefined
        const name = matched ?? listed
        if (name !== undefined) report(node, name)
      },
      Property(node) {
        // A table by host: `{ github: 5_000, gitlab: 3_600 }`.
        if (node.parent?.type !== 'ObjectExpression' || node.computed) return
        const key = node.key.type === 'Identifier' ? node.key.name : node.key.type === 'Literal' ? node.key.value : undefined
        if (typeof key === 'string' && HOSTS.has(key)) report(node, key)
      },
    }
  },
})
