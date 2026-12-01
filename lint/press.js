import { defineRule } from 'vite-plus/lint/plugins'

/*
 * A press shows its result at once (docs/decisions/foundations.md, The UI is instant). What the person presses changes the
 * window in the same frame, from the window's own state, and the runtime catches up behind it; a failure takes it back
 * with a line saying why. A handler written in place that waits for a call before it changes anything, as
 * `onClear={() => void model.markDone().then(onBack)}` or `onSave={async () => { if (await save()) close() }}`, makes
 * the press wait on the runtime, git or the network: an aside's Clear went back only once its task had settled, and
 * its pill went a moment after.
 *
 * This fails on an `on…` handler that awaits, or chains `.then` or `.finally`, before anything else it does: its first
 * statement that does something, past guards that return, is the wait. Marking the press busy (`setBusy(true)`,
 * `setPending`, `setActing`…) or clearing the last error isn't its result, so a handler that does only that before it
 * waits, as `setSaving(true); await save(); close()`, waits too. A handler named in place (`onEdit={edit}`, or
 * `onEdit={(id) => void edit(id)}`) is read where it is declared in the same file, as one written in place is, kept
 * across renders by `useCallback` or not. Change what shows first (patch the cache, set the state, move, close), then
 * `void` the call and take the change back in its `.then` or `.catch` if it failed. `.catch` alone is how a change is
 * taken back, so it never counts, and nor does a `.then` that only gives the answer back as a value, as
 * `.then(() => null, messageOf)` does.
 *
 * A view model's intents are read the same way: each function a hook (`useTask`, `useCoAuthor`) returns in its model,
 * written there or named, in a `.ts` file as in a `.tsx`. The window's one way to show a press at once is
 * `usePress` (apps/desktop/src/renderer/data/press.ts), whose `show` runs before its call goes, so awaiting
 * `press({ show, send, back })` comes after a change; and so does awaiting or chaining a call of a function in the
 * same file that changes first, as `await act(() => client.answer(…))` does.
 *
 * Where waiting is the point, as for a system dialog the person answers, a form whose answer only the runtime can check
 * and whose error goes at its field, or something only the answer can show (a new id to open), the line says why with
 * `oxlint-disable-next-line althar/press-at-once`. A handler passed down from another file is outside what this reads:
 * review reads those.
 */

const CHAINS = new Set(['then', 'finally'])
const FUNCTIONS = new Set(['ArrowFunctionExpression', 'FunctionExpression', 'FunctionDeclaration'])
const SKIP = new Set(['parent', 'loc', 'range', 'start', 'end'])
/** `setBusy(true)`, `setPending(…)`, `setActing(…)`: the press marked under way, which isn't what it does. */
const BUSY = /^set(Busy|Pending|Acting|Doing|Saving|Working|Loading|Submitting|Sending|Running|Checking|Waiting)(?![a-z])/
/** `setError(null)`, `setFailed(undefined)`: what went wrong last time cleared, which isn't what it does either. */
const ERROR = /^set\w*(Error|Failed|Failure)$/
const DISMISS = new Set(['dismissError'])
/** A view model: `function useTask() {}`, `const useCoAuthor = () => …`. */
const HOOK = /^use[A-Z]/
/** What a press does first where it is a change made through a function of the file's own, not a wait. */
const CHANGES = Symbol('changes')

/** `(async () => { … })()`: a function called where it is made, whose body runs as the handler's own. */
const calledInPlace = (node) => node.type === 'CallExpression' && FUNCTIONS.has(node.callee.type)

/**
 * `() => undefined`, `() => {}`, `() => null`: a callback that does nothing, or only gives a value back, as
 * `.then(() => undefined, takeBack)` leaves the answer.
 */
const nothing = (fn) =>
  FUNCTIONS.has(fn.type) &&
  ((fn.body.type === 'BlockStatement' && fn.body.body.length === 0) ||
    fn.body.type === 'Literal' ||
    (fn.body.type === 'Identifier' && fn.body.name === 'undefined') ||
    (fn.body.type === 'UnaryExpression' && fn.body.operator === 'void' && fn.body.argument.type === 'Literal'))

/** A callback that only lets go of the press's busy, or says what went wrong: `.finally(() => setSaving(false))`. */
const onlyBusy = (fn) => {
  if (!FUNCTIONS.has(fn.type)) return false
  const body = fn.body.type === 'BlockStatement' ? fn.body.body : [{ type: 'ExpressionStatement', expression: fn.body }]
  return body.length > 0 && body.every(preliminary)
}

/**
 * Whether a `.then` or `.finally` waits for what the press shows: not one that only lets go of its busy once the call
 * answers, nor a `.then` that does nothing with the answer and takes the press back where it failed, as `.catch` does.
 */
const waitsWith = (call) => {
  const [first, second] = call.arguments
  if (first === undefined) return false
  if (call.callee.property.name === 'then' && second !== undefined && nothing(first)) return false
  return !onlyBusy(first)
}

/**
 * The first await or `.then` or `.finally` in a piece of a handler, not in a function it makes (but one it calls in
 * place); or CHANGES, where what it waits on is a call of the file's own that `changes` what shows first.
 */
const waitIn = (node, changes) => {
  if (node === null || typeof node !== 'object') return undefined
  if (Array.isArray(node)) {
    for (const one of node) {
      const found = waitIn(one, changes)
      if (found !== undefined) return found
    }
    return undefined
  }
  if (FUNCTIONS.has(node.type)) return undefined
  if (calledInPlace(node)) return waitIn(node.arguments, changes) ?? firstIn(node.callee.body, changes)
  // A call that changes first does so once its arguments are in: `await go(await pick())` waits for the pick first.
  if (node.type === 'AwaitExpression') return changes(node.argument) ? (waitIn(node.argument.arguments, changes) ?? CHANGES) : 'await'
  if (
    node.type === 'CallExpression' &&
    node.callee.type === 'MemberExpression' &&
    !node.callee.computed &&
    CHAINS.has(node.callee.property.name)
  ) {
    if (changes(node.callee.object)) return waitIn(node.callee.object.arguments, changes) ?? CHANGES
    if (waitsWith(node)) return `.${node.callee.property.name}`
  }
  for (const key of Object.keys(node)) {
    if (SKIP.has(key)) continue
    const found = waitIn(node[key], changes)
    if (found !== undefined) return found
  }
  return undefined
}

/** `if (x === undefined) return`: a guard, which changes nothing. */
const guard = (statement) =>
  statement.type === 'IfStatement' &&
  statement.alternate === null &&
  (statement.consequent.type === 'ReturnStatement' ||
    (statement.consequent.type === 'BlockStatement' &&
      statement.consequent.body.length === 1 &&
      statement.consequent.body[0].type === 'ReturnStatement'))

/** A value that clears: `null`, `undefined`, `''`, or none. */
const clears = (args) =>
  args.length === 0 ||
  (args.length === 1 &&
    ((args[0].type === 'Literal' && (args[0].value === null || args[0].value === '')) ||
      (args[0].type === 'Identifier' && args[0].name === 'undefined')))

/** The name a call is made by: `setBusy(…)`'s, `model.dismissError()`'s. */
const calleeName = (call) =>
  call.callee.type === 'Identifier'
    ? call.callee.name
    : call.callee.type === 'MemberExpression' && !call.callee.computed
      ? call.callee.property.name
      : undefined

/** `true`, `ask`, `'push'`: what a busy flag is set to, not a change to a map of what shows (`setPending((now) => …)`). */
const flag = (args) =>
  args.length === 1 && !FUNCTIONS.has(args[0].type) && args[0].type !== 'ObjectExpression' && args[0].type !== 'ArrayExpression'

/** `setBusy(true);`, `setError(null);`: what a press does before its result that isn't its result. */
const preliminary = (statement) => {
  if (statement.type !== 'ExpressionStatement' || statement.expression.type !== 'CallExpression') return false
  const call = statement.expression
  const name = calleeName(call)
  if (name === undefined) return false
  return (
    (call.callee.type === 'Identifier' && BUSY.test(name) && flag(call.arguments)) ||
    (ERROR.test(name) && clears(call.arguments)) ||
    DISMISS.has(name)
  )
}

/** How a handler waits before it changes anything, or CHANGES where it changes first through a call of the file's own. */
const firstIn = (body, changes) => {
  if (body.type !== 'BlockStatement') return waitIn(body, changes)
  for (const statement of body.body) {
    if (guard(statement) || statement.type === 'VariableDeclaration' || preliminary(statement)) {
      const found = waitIn(statement, changes)
      if (found !== undefined) return found
      continue
    }
    return waitIn(statement, changes)
  }
  return undefined
}

/** How a handler waits before it changes anything, if it does. */
const waitsFirst = (body, changes) => {
  const first = firstIn(body, changes)
  return first === CHANGES ? undefined : first
}

/** The function a value is: one written there, or one kept across renders, `useCallback(async () => …, [deps])`. */
const functionOf = (value) => {
  if (FUNCTIONS.has(value.type)) return value
  const kept = value.type === 'CallExpression' && value.callee.type === 'Identifier' && value.callee.name === 'useCallback'
  return kept && value.arguments[0] !== undefined && FUNCTIONS.has(value.arguments[0].type) ? value.arguments[0] : undefined
}

/**
 * The function a name is declared as, in the scopes around `node` in this file: `const edit = async () => …`,
 * `function edit() {}`. Not a parameter, passed down from elsewhere, though its definition is the function it is one of.
 */
const declared = (context, node, name) => {
  for (let scope = context.sourceCode.getScope(node); scope !== null; scope = scope.upper) {
    const variable = scope.set.get(name)
    if (variable === undefined) continue
    const definition = variable.defs.at(-1)
    if (definition?.type === 'FunctionName') return definition.node
    if (definition?.type === 'Variable' && definition.node.init !== null) return functionOf(definition.node.init)
    return undefined
  }
  return undefined
}

/** Whether a name is the window's one way to show a press at once, `const press = usePress()`, whose `show` comes first. */
const isPress = (context, node, name) => {
  for (let scope = context.sourceCode.getScope(node); scope !== null; scope = scope.upper) {
    const variable = scope.set.get(name)
    if (variable === undefined) continue
    const init = variable.defs.at(-1)?.type === 'Variable' ? variable.defs.at(-1).node.init : null
    return init?.type === 'CallExpression' && init.callee.type === 'Identifier' && init.callee.name === 'usePress'
  }
  return false
}

/** What a hook returns, past the functions it makes: each `return`'s value. */
const returnsOf = (node, found = []) => {
  if (node === null || typeof node !== 'object') return found
  if (Array.isArray(node)) {
    for (const one of node) returnsOf(one, found)
    return found
  }
  if (FUNCTIONS.has(node.type)) return found
  if (node.type === 'ReturnStatement') {
    if (node.argument !== null) found.push(node.argument)
    return found
  }
  for (const key of Object.keys(node)) if (!SKIP.has(key)) returnsOf(node[key], found)
  return found
}

/** The intents a view model returns, by name: each of its fields, through `read === undefined ? null : { … }` and spreads. */
const intentsOf = (value, found = []) => {
  if (value.type === 'TSAsExpression' || value.type === 'TSSatisfiesExpression' || value.type === 'ParenthesizedExpression')
    return intentsOf(value.expression, found)
  if (value.type === 'ConditionalExpression') return intentsOf(value.alternate, intentsOf(value.consequent, found))
  if (value.type === 'LogicalExpression') return intentsOf(value.right, intentsOf(value.left, found))
  if (value.type !== 'ObjectExpression') return found
  for (const property of value.properties) {
    if (property.type === 'SpreadElement') intentsOf(property.argument, found)
    else if (property.type === 'Property' && !property.computed && property.key.type === 'Identifier')
      found.push({ property, name: property.key.name, value: property.value })
  }
  return found
}

/** The call a handler's whole first doing is, where it is one: `edit(id)` in `(id) => void edit(id)` or `() => { edit(id) }`. */
const onlyCall = (body) => {
  let first = body
  if (body.type === 'BlockStatement') {
    const doing = body.body.filter((statement) => !preliminary(statement))
    if (doing.length !== 1 || doing[0].type !== 'ExpressionStatement') return undefined
    first = doing[0].expression
  }
  if (first.type === 'UnaryExpression' && first.operator === 'void') first = first.argument
  return first.type === 'CallExpression' && first.callee.type === 'Identifier' ? first.callee.name : undefined
}

const ADVICE =
  'so the press shows nothing until the call answers: change what shows first, optimistically, then let the call catch up and take it back with a line if it fails; or say why with oxlint-disable-next-line.'

export const pressAtOnce = defineRule({
  meta: {
    type: 'problem',
    messages: {
      waits: `{{name}} waits ({{how}}) before it changes anything, ${ADVICE}`,
      named: `{{name}} calls {{handler}}, which waits ({{how}}) before it changes anything, ${ADVICE}`,
      intent: `{{hook}}’s {{name}} waits ({{how}}) before it changes anything, ${ADVICE}`,
      intentNamed: `{{hook}}’s {{name}} calls {{handler}}, which waits ({{how}}) before it changes anything, ${ADVICE}`,
    },
  },
  create(context) {
    /** How a handler declared under this name waits first, read once however many presses name it. */
    const read = new Map()
    const waitsOf = (node, name) => {
      const fn = declared(context, node, name)
      if (fn === undefined) return undefined
      if (!read.has(fn)) {
        // Declared calling itself, or another that calls it back: what it is read as so far.
        read.set(fn, undefined)
        read.set(fn, waitsFirst(fn.body, changes) ?? throughNamed(fn, fn.body))
      }
      return read.get(fn)
    }
    /** How a handler that only calls one named in its file waits, through that one. */
    const throughNamed = (node, body) => {
      const name = onlyCall(body)
      return name === undefined ? undefined : waitsOf(node, name)
    }
    /** `press({ … })`, `act(…)`: a press, or a call of a function declared in this file that changes what shows before it waits. */
    const changes = (node) =>
      node.type === 'CallExpression' &&
      node.callee.type === 'Identifier' &&
      (isPress(context, node, node.callee.name) ||
        (declared(context, node, node.callee.name) !== undefined && waitsOf(node, node.callee.name) === undefined))
    /** How a handler, written in place or named, waits first, and the one in this file it waits through, if not itself. */
    const waitsBy = (handler) => {
      if (handler.type === 'Identifier') {
        const how = waitsOf(handler, handler.name)
        return how === undefined ? undefined : { how, through: handler.name }
      }
      if (!FUNCTIONS.has(handler.type)) return undefined
      const how = waitsFirst(handler.body, changes)
      if (how !== undefined) return { how }
      const called = onlyCall(handler.body)
      const through = called === undefined ? undefined : waitsOf(handler, called)
      return through === undefined ? undefined : { how: through, through: called }
    }
    /** Each intent a view model returns, read as a handler is. */
    const hook = (name, fn) => {
      const returned = fn.body.type === 'BlockStatement' ? returnsOf(fn.body.body) : [fn.body]
      for (const intent of returned.flatMap((value) => intentsOf(value))) {
        const waits = waitsBy(intent.value)
        if (waits === undefined) continue
        const data = { hook: name, name: intent.name, how: waits.how }
        if (waits.through === undefined || waits.through === intent.name)
          context.report({ node: intent.property, messageId: 'intent', data })
        else context.report({ node: intent.property, messageId: 'intentNamed', data: { ...data, handler: waits.through } })
      }
    }
    return {
      JSXAttribute(node) {
        if (node.name.type !== 'JSXIdentifier' || !/^on[A-Z]/.test(node.name.name)) return
        const handler = node.value?.type === 'JSXExpressionContainer' ? node.value.expression : undefined
        const waits = handler === undefined ? undefined : waitsBy(handler)
        if (waits === undefined) return
        const data = { name: node.name.name, how: waits.how }
        if (waits.through === undefined) context.report({ node, messageId: 'waits', data })
        else context.report({ node, messageId: 'named', data: { ...data, handler: waits.through } })
      },
      FunctionDeclaration(node) {
        if (node.id !== null && HOOK.test(node.id.name)) hook(node.id.name, node)
      },
      VariableDeclarator(node) {
        if (node.id.type === 'Identifier' && HOOK.test(node.id.name) && node.init !== null && FUNCTIONS.has(node.init.type))
          hook(node.id.name, node.init)
      },
    }
  },
})
