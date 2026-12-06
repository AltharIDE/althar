import { defineRule } from 'vite-plus/lint/plugins'

/*
 * A call to the API is made in its area (AGENTS.md, "Where a change goes"): its schemas and RPC in the contract's
 * `packages/contracts/src/api/<area>.ts`, its handler in the runtime's `packages/runtime/src/api/<area>.ts`. The
 * contract's `protocol/api.ts` and the runtime's `api/api.ts` only put the areas together, the one merging their groups and
 * the other spreading their handlers, so a new call changes its area alone and two in flight don't meet in one file.
 * This rule, set on the two, refuses a call defined there, and a handler written there instead of spread from its area.
 */

/** The ways the contract makes an RPC or a group of them: Effect's, and its own `call` and `command`. */
const isDefinition = (callee) =>
  (callee.type === 'Identifier' && (callee.name === 'call' || callee.name === 'command')) ||
  (callee.type === 'MemberExpression' &&
    callee.object.type === 'Identifier' &&
    (callee.object.name === 'Rpc' || callee.object.name === 'RpcGroup') &&
    callee.property.type === 'Identifier' &&
    callee.property.name === 'make')

/** `ApiHandlers` or `Partial<ApiHandlers>`: what a set of handlers is checked as. */
const isHandlers = (type) =>
  type.type === 'TSTypeReference' &&
  type.typeName.type === 'Identifier' &&
  (type.typeName.name === 'ApiHandlers' ||
    (type.typeName.name === 'Partial' &&
      (type.typeArguments ?? type.typeParameters)?.params?.some(
        (param) => param.type === 'TSTypeReference' && param.typeName.type === 'Identifier' && param.typeName.name === 'ApiHandlers',
      )))

export const callsInAreas = defineRule({
  meta: {
    type: 'problem',
    messages: {
      defined:
        "A call is made in its area's module, packages/contracts/src/api/<area>.ts, with its schemas: protocol/api.ts only merges the areas' groups.",
      handled:
        "A call's handler goes in its area's module, packages/runtime/src/api/<area>.ts, on the kit's helpers: Api.ts only spreads the areas' handlers.",
    },
  },
  create(context) {
    return {
      CallExpression(node) {
        if (isDefinition(node.callee)) context.report({ node, messageId: 'defined' })
      },
      TSSatisfiesExpression(node) {
        if (!isHandlers(node.typeAnnotation) || node.expression.type !== 'ObjectExpression') return
        for (const member of node.expression.properties)
          if (member.type !== 'SpreadElement') context.report({ node: member, messageId: 'handled' })
      },
    }
  },
})

/** The annotations a call's rules are kept in (`packages/contracts/src/api/rpc.ts`). */
const RULES = new Set(['SocketAllowed', 'AdminOnly', 'Lane', 'IsCommand'])

/*
 * Each call's rules are said where it is made (docs/plans/refactor.md, 1.2): who besides the person's own window may make
 * it, and how it is answered. `call`, `command` and `stream` take them; an RPC they can't make, as a read with no
 * payload, is given to `ruled` as it is made. This rule, set on the contract's areas, refuses an RPC made with no rules
 * said and a rule written onto one by hand, which would say a socket may make a call without the call saying so.
 */
export const callRules = defineRule({
  meta: {
    type: 'problem',
    messages: {
      unruled: "Make a call with call, command or stream, which take its rules; or give Rpc.make's to ruled (api/rpc.ts).",
      annotated: 'A call’s rules are said as it is made, to call, command, stream or ruled (api/rpc.ts): never annotated onto it.',
    },
  },
  create(context) {
    const isRpcMake = (node) =>
      node?.type === 'CallExpression' &&
      node.callee.type === 'MemberExpression' &&
      node.callee.object.type === 'Identifier' &&
      node.callee.object.name === 'Rpc' &&
      node.callee.property.type === 'Identifier' &&
      node.callee.property.name === 'make'
    return {
      // An area has no use for a rule's annotation, nor for Effect's RPC by another name: either would get past the rest.
      ImportSpecifier(node) {
        const imported = node.imported.type === 'Identifier' ? node.imported.name : node.imported.value
        if (RULES.has(imported)) context.report({ node, messageId: 'annotated' })
        if (imported === 'Rpc' && node.local.name !== 'Rpc') context.report({ node, messageId: 'unruled' })
      },
      MemberExpression(node) {
        if (node.property.type === 'Identifier' && RULES.has(node.property.name)) context.report({ node, messageId: 'annotated' })
      },
      CallExpression(node) {
        const callee = node.callee
        // `ruled` takes an RPC as Effect makes it, so it can't say again what another's rules said.
        if (callee.type === 'Identifier' && callee.name === 'ruled' && !isRpcMake(node.arguments[0]))
          context.report({ node, messageId: 'unruled' })
        if (callee.type !== 'MemberExpression' || callee.property.type !== 'Identifier') return
        if (callee.object.type === 'Identifier' && callee.object.name === 'Rpc') {
          const parent = node.parent
          const given = parent?.type === 'CallExpression' && parent.callee.type === 'Identifier' && parent.callee.name === 'ruled'
          if (callee.property.name !== 'make' || !given || parent.arguments[0] !== node) context.report({ node, messageId: 'unruled' })
        }
        const name = callee.property.name
        if (name === 'annotateMerge' || name === 'annotateRpcs') context.report({ node, messageId: 'annotated' })
        if (name === 'annotate' && node.arguments[0]?.type === 'Identifier' && RULES.has(node.arguments[0].name))
          context.report({ node, messageId: 'annotated' })
      },
    }
  },
})
