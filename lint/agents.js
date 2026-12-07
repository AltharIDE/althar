import { defineRule } from 'vite-plus/lint/plugins'

/*
 * What differs between agents is said by each agent's entry in the registry (docs/plans/refactor.md, 3.3;
 * docs/decisions/foundations.md, A feature ships for every service that can have it): its `strategy`, what the runtime
 * asks where agents differ (how its usage is read, whether it compacts, its accounts' switchers, the host its sign-in
 * takes, its own log), and for the person's own agents, how each keeps its MCP servers and skills (its keeper,
 * `serverKeepers.ts`). The runtime asks those. Compared by its id, an agent's difference is written again wherever it
 * matters and missed where it isn't, and a new agent means finding every place: the runtime did so 64 times. This fails,
 * in the runtime's `src`, on an agent's id as it is written (the registry's, and `claude`, the person's Claude Code), under
 * any cast, compared with `===`, `!==`, `==`, `!=`, `in` or `Object.is`, as a `case`, looked for with `includes`, `indexOf`
 * or a set's `has`, held in a constant and compared there, in a list written there or held in a constant and looked in,
 * made into a set or a map (from a list written there or held in a constant), or into an object (`Object.fromEntries`),
 * or as a key of an object, computed or not, from a string or a constant holding one: a table by agent decides by its id
 * as a comparison does, so an object whose key only happens to be one (`{ codex }`) names the property otherwise, and one
 * that holds the same for every one of the person's agents is made for each (`eachSynced`).
 *
 * It passes, on purpose: an agent named as a value it is given, as a default lead's id is; a list of rows, each naming
 * its agent or tool as a value among the facts it holds, and found by a field (`BROUGHT_TOOLS.find((one) => one.tool ===
 * tool)`), as the registry's entries are found by their `id`, since what decides is the row's facts, not its id; and a
 * regex and a start or end of a string, as a model's name starts with its agent's as often as not (`claude-…`,
 * `codex-mini`) and a program's path names its package. It doesn't see, a gap: an id held in a constant of another module
 * and imported, nor one given to a helper that compares it (`is(agentId, 'codex')`), nor one made as the code runs.
 *
 * Where an id is no agent's difference, the line says why with `oxlint-disable-next-line althar/no-agent-ids`:
 *
 * - the names agents credit themselves by in commits (credit.ts), any agent's, whether Althar runs it or not;
 * - Claude Code and Codex as other tools, whose stores Althar reads and whose worktrees it brings in, by the contract's
 *   `OtherTool` (`elsewhere/places.ts`, `elsewhere/look.ts`): where each keeps its store, and Codex naming its worktrees.
 */

/** The agents' ids, as the registry names them (packages/provider-adapters/src/registry/registry.ts), and `claude`, the person's Claude Code. */
export const AGENT_IDS = new Set([
  'claude-code',
  'codex',
  'opencode',
  'copilot',
  'copilot-direct',
  'junie',
  'grok',
  'kimi',
  'mistral-vibe',
  'qwen-code',
  'antigravity',
  'claude',
])
const COMPARED = new Set(['===', '!==', '==', '!=', 'in'])
const MATCHED = new Set(['includes', 'indexOf', 'lastIndexOf', 'has'])
const LOOKED_FOR = new Set(['includes', 'indexOf', 'lastIndexOf', 'some', 'find', 'has'])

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

/**
 * The agent a node names, as its id is written; undefined for anything else. Not in another case: a call's name is
 * `OpenCode` (open code), and an agent's name as the person reads it is no id.
 */
const agentOf = (node) => {
  const value = said(node)
  return value !== undefined && AGENT_IDS.has(value) ? value : undefined
}

/** A list written out with an agent's id in it: `['codex', 'opencode']`, under any cast. */
const listOf = (node) => {
  const list = bare(node)
  return list?.type === 'ArrayExpression' ? list.elements.map(agentOf).find((name) => name !== undefined) : undefined
}

/** Pairs written out with an agent's id first: `[['codex', 'OpenAI']]`, as a map or `Object.fromEntries` is made of. */
const pairsOf = (node) => {
  const list = bare(node)
  return list?.type === 'ArrayExpression'
    ? list.elements.map((entry) => (bare(entry)?.type === 'ArrayExpression' ? agentOf(bare(entry).elements[0]) : undefined)).find(Boolean)
    : undefined
}

/** A set or a map made of agents' ids written there: `new Set(['codex'])`, `new Map([['codex', 'OpenAI']])`. */
const madeOf = (node) => {
  if (node.callee.type !== 'Identifier' || !['Set', 'Map', 'WeakMap'].includes(node.callee.name)) return undefined
  return node.callee.name === 'Set' ? listOf(node.arguments[0]) : pairsOf(node.arguments[0])
}

/** `x.includes`, `x['has']`: the name a member is read by. */
const propertyOf = (node) =>
  node.computed ? (node.property.type === 'Literal' ? String(node.property.value) : undefined) : node.property.name

/** A property's key as written: its name, or a string, computed or not. */
const keyOf = (node) => (node.computed ? said(node.key) : node.key.type === 'Identifier' ? node.key.name : said(node.key))

export const noAgentIds = defineRule({
  meta: {
    type: 'problem',
    messages: {
      named:
        '{{name}} is an agent’s id, decided by here. What differs between agents is said by the agent’s entry: ask its `strategy` (packages/provider-adapters/src/registry/registry.ts), or for the person’s own agents their keeper (`keeperOf`, serverKeepers.ts), never its id (docs/plans/refactor.md, 3.3).',
      keyed:
        '{{name}} keys this object by an agent’s id: a table by agent decides by its id as a comparison does. What an agent has its own goes in its `strategy` (packages/provider-adapters/src/registry/registry.ts), or its keeper, and is read from the agent; where nothing is decided by it, name the property otherwise, or make it for each agent (`eachSynced`) (docs/plans/refactor.md, 3.3).',
    },
  },
  create(context) {
    const report = (node, name, messageId = 'named') => context.report({ node, messageId, data: { name } })
    /** Lists of agents' ids held in a constant, by its name, and the calls that look in one, reported once the file is read. */
    const held = new Map()
    const looked = []
    /** An agent's id held in a constant, by its name, and the comparisons with one, reported once the file is read. */
    const ids = new Map()
    const compared = []
    /** Keys computed from a constant, reported once the file is read where it holds an agent's id. */
    const keyedBy = []
    /** A constant a comparison names, to report once the file is read where it holds an agent's id. */
    const later = (node, side) => {
      const value = bare(side)
      if (value?.type === 'Identifier') compared.push({ node, id: value.name })
    }
    return {
      BinaryExpression(node) {
        if (!COMPARED.has(node.operator)) return
        // `'codex' in week` asks whether an object has an agent's own key.
        const name = node.operator === 'in' ? agentOf(node.left) : (agentOf(node.left) ?? agentOf(node.right))
        if (name !== undefined) report(node, name)
        else if (node.operator !== 'in') for (const side of [node.left, node.right]) later(node, side)
      },
      SwitchCase(node) {
        const name = agentOf(node.test)
        if (name !== undefined) report(node, name)
        else later(node, node.test)
      },
      NewExpression(node) {
        const name = madeOf(node)
        if (name !== undefined) report(node, name)
        // `new Set(LISTING)`, of a list held in a constant: reported once the file is read.
        else if (node.callee.type === 'Identifier' && node.callee.name === 'Set' && bare(node.arguments[0])?.type === 'Identifier')
          looked.push({ node, list: bare(node.arguments[0]).name })
      },
      VariableDeclarator(node) {
        if (node.id.type !== 'Identifier') return
        // `const LISTING = ['opencode']`, looked in later; `const LEAD = 'codex'`, compared later.
        const name = listOf(node.init)
        if (name !== undefined) held.set(node.id.name, name)
        const id = agentOf(node.init)
        if (id !== undefined) ids.set(node.id.name, id)
      },
      CallExpression(node) {
        const callee = node.callee
        // `Object.is(agentId, 'codex')`, `Object.fromEntries([['codex', 'OpenAI']])`
        if (callee.type === 'MemberExpression' && bare(callee.object)?.type === 'Identifier' && bare(callee.object).name === 'Object') {
          const property = propertyOf(callee)
          const name =
            property === 'is'
              ? node.arguments.map(agentOf).find((one) => one !== undefined)
              : property === 'fromEntries'
                ? pairsOf(node.arguments[0])
                : undefined
          if (name !== undefined) report(node, name)
          return
        }
        if (callee.type !== 'MemberExpression') return
        const property = propertyOf(callee)
        // `agents.has('codex')`, `ids.includes('opencode')`
        const matched = MATCHED.has(property) ? agentOf(node.arguments[0]) : undefined
        // `['codex', 'opencode'].includes(agentId)`, `(['codex'] as const).includes(agentId)`
        const listed = LOOKED_FOR.has(property) ? listOf(callee.object) : undefined
        const name = matched ?? listed
        if (name !== undefined) report(node, name)
        else if (LOOKED_FOR.has(property) && bare(callee.object)?.type === 'Identifier')
          looked.push({ node, list: bare(callee.object).name })
      },
      Property(node) {
        // A table by agent: `{ 'claude-code': 'Anthropic', codex: 'OpenAI', ['opencode']: … }`.
        if (node.parent?.type !== 'ObjectExpression') return
        const key = keyOf(node)
        if (typeof key === 'string' && AGENT_IDS.has(key)) report(node, key, 'keyed')
        // `{ [CODEX]: … }`, of a constant holding one: reported once the file is read.
        else if (node.computed && bare(node.key)?.type === 'Identifier') keyedBy.push({ node, id: bare(node.key).name })
      },
      'Program:exit'() {
        for (const { node, list } of looked) if (held.has(list)) report(node, held.get(list))
        for (const { node, id } of compared) if (ids.has(id)) report(node, ids.get(id))
        for (const { node, id } of keyedBy) if (ids.has(id)) report(node, ids.get(id), 'keyed')
      },
    }
  },
})
