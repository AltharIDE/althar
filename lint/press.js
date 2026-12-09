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
 * statement that does something, past guards that return, what it declares and assigns, is the wait. Marking the press
 * busy (`setBusy(true)`, `setPending`, `setActing`…, `mark(which, 1)`, or a function of the file's own that does only
 * that) or clearing the last error isn't its result, so a handler that does only that before it waits, as
 * `setSaving(true); await save(); close()`, waits too. A handler named in place (`onEdit={edit}`, or
 * `onEdit={(id) => void edit(id)}`) is read where it is declared in the same file, as one written in place is, kept
 * across renders by `useCallback` or not. Change what shows first (patch the cache, set the state, move, close), then
 * `void` the call and take the change back in its `.then` or `.catch` if it failed. `.catch` alone is how a change is
 * taken back, so it never counts, and nor does a `.then` that only gives the answer back as a value, as
 * `.then(() => null, messageOf)` does.
 *
 * A view model's intents are read the same way: each function a hook (`useTask`, `useCoAuthor`) returns in its model,
 * written there, kept by `useCallback` or named, and in a model kept by `useMemo`, in a `.ts` file as in a `.tsx`.
 *
 * A call of the file's own is followed into what it does first, a few calls deep, with what it is given: a wait there
 * is the press's wait, and awaiting or chaining the call comes after a change only where it is seen to make one first:
 * a state's setter (not busy), the cache's `setQueryData`, a move (`navigate`), or a call that makes one. A helper that
 * only calls on, as `const load = () => model.save()`, changes nothing the rule can see, so awaiting it waits. The
 * window's one way to show a press at once is `usePress` (apps/desktop/src/renderer/data/press.ts), whose `show` runs
 * before its call goes: a press is read by its `show`, and one that shows nothing, or only marks itself busy, waits for
 * its answer. A press on what the window's store holds, `synced.press({ commandId, edits }, send)` (data/synced.ts),
 * shows its `edits` before its send goes, and is read by them: one with none shows nothing. A function that shows only
 * what it is given, as `act(action, which, shows)` does where `shows` is there, is read as it is called:
 * `act(() => client.compactContext({ threadId }))` shows nothing.
 *
 * Where waiting is the point, as for a system dialog the person answers, a form whose answer only the runtime can check
 * and whose error goes at its field, long work shown under way from the press, or something only the answer can show (a
 * new id to open), the line says why with `oxlint-disable-next-line althar/press-at-once`. A handler passed down from
 * another file is outside what this reads: review reads those.
 */

const CHAINS = new Set(['then', 'finally'])
const FUNCTIONS = new Set(['ArrowFunctionExpression', 'FunctionExpression', 'FunctionDeclaration'])
const SKIP = new Set(['parent', 'loc', 'range', 'start', 'end'])
/** `setBusy(true)`, `setPending(…)`, `setActing(…)`: the press marked under way, which isn't what it does. */
const BUSY = /^set(Busy|Pending|Acting|Doing|Saving|Working|Loading|Submitting|Sending|Running|Checking|Waiting)(?![a-z])/
/** `mark(which, 1)`: a press marked under way by its key, however it is kept (useTask, useProject, useWorkActions). */
const MARK = 'mark'
/**
 * `setError(null)`, `setFailed(undefined)`, `setFailed(({ [id]: _, ...rest }) => rest)`: what went wrong last time,
 * cleared or kept by key, which isn't what it does either.
 */
const ERROR = /^set\w*(Error|Failed|Failure)$/
const DISMISS = new Set(['dismissError'])
/** `setShown(…)`: a state's setter, which changes what shows. */
const SETTER = /^set[A-Z]/
/** `cache.setQueryData(…)`, `navigate({ to })`: the window's cache of what it read, changed, or a move. */
const SHOWS = new Set(['setQueryData', 'setQueriesData', 'navigate'])
/** A view model: `function useTask() {}`, `const useCoAuthor = () => …`. */
const HOOK = /^use[A-Z]/
/** How many calls deep the rule follows what a press does. */
const DEEP = 6
/** What a press does first where it is a change the rule sees, not a wait. */
const CHANGES = Symbol('changes')
/** A press on the window's store, `synced.press(press, send)`, which shows its edits before it sends. */
const STORED = 'press'
/** A press made with `usePress` whose `show` changes nothing: it waits for its answer. */
const SHOWS_NOTHING = 'a press showing nothing'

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

/** `if (x === undefined) return`: a guard, which changes nothing. */
const guard = (statement) =>
  statement.type === 'IfStatement' &&
  statement.alternate === null &&
  (statement.consequent.type === 'ReturnStatement' ||
    (statement.consequent.type === 'BlockStatement' &&
      statement.consequent.body.length === 1 &&
      statement.consequent.body[0].type === 'ReturnStatement'))

/** `press = at`, `going.current.count += 1`: a value kept, which shows nothing. */
const assigned = (statement) =>
  statement.type === 'ExpressionStatement' &&
  (statement.expression.type === 'AssignmentExpression' || statement.expression.type === 'UpdateExpression')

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

/** A parameter's name, with or without a default: `which` in `(which = 'act')`. */
const paramName = (param) =>
  param.type === 'Identifier'
    ? param.name
    : param.type === 'AssignmentPattern' && param.left.type === 'Identifier'
      ? param.left.name
      : undefined

/** The names a value is read from, not the keys or members it names: `shows` in `typeof shows === 'f' ? { show: shows } : shows`. */
const namesIn = (node, found = []) => {
  if (node === null || typeof node !== 'object') return found
  if (Array.isArray(node)) {
    for (const one of node) namesIn(one, found)
    return found
  }
  if (node.type === 'Identifier') {
    found.push(node.name)
    return found
  }
  for (const key of Object.keys(node)) {
    if (SKIP.has(key)) continue
    if (key === 'property' && node.type === 'MemberExpression' && !node.computed) continue
    if (key === 'key' && node.type === 'Property' && !node.computed) continue
    namesIn(node[key], found)
  }
  return found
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

/** The function a value is: one written there, or one kept across renders, `useCallback(async () => …, [deps])`. */
const functionOf = (value) => {
  if (FUNCTIONS.has(value.type)) return value
  return kept(value, 'useCallback')
}

/** The function `useCallback(fn, deps)` or `useMemo(fn, deps)` is given. */
const kept = (value, hook) =>
  value.type === 'CallExpression' &&
  value.callee.type === 'Identifier' &&
  value.callee.name === hook &&
  value.arguments[0] !== undefined &&
  FUNCTIONS.has(value.arguments[0].type)
    ? value.arguments[0]
    : undefined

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
    /** The definition a name has where `node` is, in this file. */
    const definitionOf = (node, name) => {
      for (let scope = context.sourceCode.getScope(node); scope !== null; scope = scope.upper) {
        const variable = scope.set.get(name)
        if (variable !== undefined) return variable.defs.at(-1)
      }
      return undefined
    }

    /**
     * The function a name is declared as, in the scopes around `node` in this file: `const edit = async () => …`,
     * `function edit() {}`. Not a parameter, passed down from elsewhere, though its definition is the function it is one of.
     */
    const declared = (node, name) => {
      const definition = definitionOf(node, name)
      if (definition?.type === 'FunctionName') return definition.node
      if (definition?.type === 'Variable' && definition.node.init !== null) return functionOf(definition.node.init)
      return undefined
    }

    /** Whether a name is the window's one way to show a press at once, `const press = usePress()`. */
    const isPress = (node, name) => {
      const definition = definitionOf(node, name)
      const init = definition?.type === 'Variable' ? definition.node.init : null
      return init?.type === 'CallExpression' && init.callee.type === 'Identifier' && init.callee.name === 'usePress'
    }

    /**
     * What a function's parameters are, as `call` gives them, or their defaults: `false` for one not given, or given as
     * `undefined` or as one the caller wasn't given; `'false'` for one given as `false`. Without a call, as for a
     * handler, each is given.
     */
    const bind = (fn, call, callerScope, scope) => {
      const bound = new Map(scope)
      const spread = call?.arguments.findIndex((arg) => arg.type === 'SpreadElement') ?? -1
      fn.params.forEach((param, at) => {
        const name = paramName(param)
        if (name === undefined) return
        const counted = call !== undefined && (spread === -1 || at < spread)
        const value = call?.arguments[at] ?? (param.type === 'AssignmentPattern' ? param.right : undefined)
        bound.set(name, counted ? givenAs(value, callerScope) : true)
      })
      return bound
    }

    /** What a value given is, as far as a test of it goes: `false` where it isn't there, `'false'` where it is `false`. */
    const givenAs = (value, scope) => {
      if (value === undefined) return false
      if (value.type === 'Identifier') return value.name === 'undefined' ? false : (scope.get(value.name) ?? true)
      return value.type === 'Literal' && value.value === false ? 'false' : true
    }

    /** Whether a test is false for what wasn't given, or was given as `false`: `showing !== undefined`, `clears`, `a && shows`. */
    const falseFor = (test, scope) => {
      const absent = (node) => node.type === 'Identifier' && scope.get(node.name) === false
      const falsy = (node) => absent(node) || (node.type === 'Identifier' && scope.get(node.name) === 'false')
      const empty = (node) => (node.type === 'Identifier' && node.name === 'undefined') || (node.type === 'Literal' && node.value === null)
      if (falsy(test)) return true
      if (test.type === 'BinaryExpression' && (test.operator === '!==' || test.operator === '!='))
        return (absent(test.left) && empty(test.right)) || (absent(test.right) && empty(test.left))
      if (test.type === 'LogicalExpression' && test.operator === '&&') return falseFor(test.left, scope) || falseFor(test.right, scope)
      return false
    }

    /** Whether a function of the file's own only marks a press busy or clears its error: `mark(which, 1)`. */
    const busyOnly = new Map()
    const onlyMarks = (fn, deep) => {
      if (deep > DEEP) return false
      if (!busyOnly.has(fn)) {
        busyOnly.set(fn, false)
        const body = fn.body.type === 'BlockStatement' ? fn.body.body : [{ type: 'ExpressionStatement', expression: fn.body }]
        busyOnly.set(fn, body.length > 0 && body.every((statement) => preliminary(statement, deep + 1)))
      }
      return busyOnly.get(fn)
    }

    /** `setBusy(true)`, `setError(null)`, `mark(which, 1)`: a call that marks the press, which isn't its result. */
    const marks = (call, deep) => {
      const name = calleeName(call)
      if (name === undefined) return false
      if (call.callee.type === 'Identifier') {
        if ((BUSY.test(name) && flag(call.arguments)) || name === MARK) return true
        const fn = declared(call, name)
        if (fn !== undefined && onlyMarks(fn, deep)) return true
      }
      return (ERROR.test(name) && (clears(call.arguments) || FUNCTIONS.has(call.arguments[0]?.type))) || DISMISS.has(name)
    }

    /** `setBusy(true);`, `setError(null);`: what a press does before its result that isn't its result. */
    const preliminary = (statement, deep = 0) =>
      statement.type === 'ExpressionStatement' && statement.expression.type === 'CallExpression' && marks(statement.expression, deep)

    /** A callback that only lets go of the press's busy, or says what went wrong: `.finally(() => setSaving(false))`. */
    const onlyBusy = (fn) => {
      if (!FUNCTIONS.has(fn.type)) return false
      const body = fn.body.type === 'BlockStatement' ? fn.body.body : [{ type: 'ExpressionStatement', expression: fn.body }]
      return body.length > 0 && body.every((statement) => preliminary(statement))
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
     * What a piece of a handler does first, in the order it runs, not in a function it makes (but one it calls, in place
     * or of the file's own): how it waits, CHANGES where it changes what shows, or nothing.
     */
    const firstIn = (node, scope, deep) => {
      if (node === null || typeof node !== 'object') return undefined
      if (Array.isArray(node)) {
        for (const one of node) {
          const found = firstIn(one, scope, deep)
          if (found !== undefined) return found
        }
        return undefined
      }
      if (FUNCTIONS.has(node.type)) return undefined
      if (node.type === 'AwaitExpression') return firstIn(node.argument, scope, deep) ?? 'await'
      if (node.type === 'CallExpression') return calls(node, scope, deep)
      for (const key of Object.keys(node)) {
        if (SKIP.has(key)) continue
        const found = firstIn(node[key], scope, deep)
        if (found !== undefined) return found
      }
      return undefined
    }

    /** What a call does first: what it is given, then the call, a press by its `show`, one of the file's own by its body. */
    const calls = (call, scope, deep) => {
      const { callee } = call
      if (calledInPlace(call))
        return firstIn(call.arguments, scope, deep) ?? doesFirst(callee.body, bind(callee, undefined, scope, scope), deep + 1)
      if (callee.type === 'MemberExpression' && !callee.computed && CHAINS.has(callee.property.name)) {
        const before = firstIn(callee.object, scope, deep)
        if (before !== undefined) return before
        if (waitsWith(call)) return `.${callee.property.name}`
        return firstIn(call.arguments, scope, deep)
      }
      const before = firstIn(callee, scope, deep) ?? firstIn(call.arguments, scope, deep)
      if (before !== undefined) return before
      if (marks(call, deep)) return undefined
      const name = calleeName(call)
      if (callee.type === 'MemberExpression' && name === STORED) {
        const shows = stored(call)
        if (shows !== undefined) return shows
      }
      if (callee.type === 'MemberExpression') return SHOWS.has(name) ? CHANGES : undefined
      if (callee.type !== 'Identifier') return undefined
      if (SHOWS.has(name)) return CHANGES
      if (isPress(call, name)) return pressed(call, scope, deep)
      const fn = declared(call, name)
      if (fn !== undefined) return firstOf(fn, call, scope, deep)
      return SETTER.test(name) ? CHANGES : undefined
    }

    /**
     * What a press on the store does first, `synced.press({ commandId, edits }, send)`: it shows its edits, or nothing where
     * it is given none; undefined for a `press` of something else, with no edits to read.
     */
    const stored = (call) => {
      const [options] = call.arguments
      if (options?.type !== 'ObjectExpression') return undefined
      const edits = options.properties.find(
        (one) => one.type === 'Property' && !one.computed && one.key.type === 'Identifier' && one.key.name === 'edits',
      )
      if (edits === undefined) return undefined
      return edits.value.type === 'ArrayExpression' && edits.value.elements.length === 0 ? SHOWS_NOTHING : CHANGES
    }

    /** What a press made with `usePress` does first: what its `show` does, and if that is nothing, it waits. */
    const pressed = (call, scope, deep) => {
      const [options] = call.arguments
      const show =
        options?.type === 'ObjectExpression'
          ? options.properties.find(
              (one) => one.type === 'Property' && !one.computed && one.key.type === 'Identifier' && one.key.name === 'show',
            )
          : undefined
      const written = show !== undefined && FUNCTIONS.has(show.value.type)
      const fn = written ? show.value : show?.value.type === 'Identifier' ? declared(show.value, show.value.name) : undefined
      if (fn === undefined || deep > DEEP) return SHOWS_NOTHING
      const first = doesFirst(fn.body, bind(fn, undefined, scope, written ? scope : new Map()), deep + 1)
      return first ?? SHOWS_NOTHING
    }

    /** What a function of the file's own does first, called as `call` calls it, read once for what it is given. */
    const read = new Map()
    const firstOf = (fn, call, scope, deep) => {
      if (deep > DEEP) return undefined
      const bound = bind(fn, call, scope, new Map())
      const key = [...bound].flatMap(([name, given]) => (given === true ? [] : [`${name}=${given}`])).join(',')
      const known = read.get(fn) ?? new Map()
      read.set(fn, known)
      if (!known.has(key)) {
        // Called again as it is read, by itself or by one it calls: what it is read as so far.
        known.set(key, undefined)
        known.set(key, doesFirst(fn.body, bound, deep + 1))
      }
      return known.get(key)
    }

    /**
     * What a handler's body does first: its first statement that does something, past guards that return, what it
     * declares and assigns, and what it does only with what it wasn't given; how it waits, CHANGES, or nothing.
     */
    const doesFirst = (body, scope, deep) => {
      if (body.type !== 'BlockStatement') return firstIn(body, scope, deep)
      let known = scope
      for (const statement of body.body) {
        if (guard(statement)) {
          const found = firstIn(statement.test, known, deep)
          if (found !== undefined) return found
          continue
        }
        if (statement.type === 'VariableDeclaration') {
          for (const one of statement.declarations) {
            const found = firstIn(one.init, known, deep)
            if (found !== undefined) return found
            // Made only of what wasn't given, it isn't there either.
            const from = one.init === null ? [] : namesIn(one.init)
            if (one.id.type === 'Identifier' && from.length > 0 && from.every((name) => known.get(name) === false)) {
              known = new Map(known)
              known.set(one.id.name, false)
            }
          }
          continue
        }
        if (preliminary(statement, deep) || assigned(statement) || (statement.type === 'IfStatement' && falseFor(statement.test, known))) {
          const found = firstIn(statement.type === 'IfStatement' ? statement.test : statement, known, deep)
          if (found !== undefined) return found
          continue
        }
        return firstIn(statement, known, deep)
      }
      return undefined
    }

    /** How a handler waits before it changes anything, if it does. */
    const waitsFirst = (body, scope) => {
      const first = doesFirst(body, scope, 0)
      return first === CHANGES ? undefined : first
    }

    /** How a handler declared under this name waits first, given whatever it is called with. */
    const waitsOf = (node, name) => {
      const fn = declared(node, name)
      const first = fn === undefined ? undefined : firstOf(fn, undefined, new Map(), 0)
      return typeof first === 'string' ? first : undefined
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
      return first.type === 'CallExpression' && first.callee.type === 'Identifier' ? first : undefined
    }

    /** How a handler, written in place, kept or named, waits first, and the one in this file it waits through, if not itself. */
    const waitsBy = (handler) => {
      if (handler.type === 'Identifier') {
        const how = waitsOf(handler, handler.name)
        return how === undefined ? undefined : { how, through: handler.name }
      }
      const fn = functionOf(handler)
      if (fn === undefined) return undefined
      const scope = bind(fn, undefined, new Map(), new Map())
      const call = onlyCall(fn.body)
      const target = call === undefined ? undefined : declared(call, call.callee.name)
      const through = target === undefined ? undefined : firstOf(target, call, scope, 0)
      if (typeof through === 'string') return { how: through, through: call.callee.name }
      const how = waitsFirst(fn.body, scope)
      return how === undefined ? undefined : { how }
    }

    /** The intents a view model returns, by name: each of its fields, through `read === undefined ? null : { … }`, spreads and `useMemo`. */
    const intentsOf = (value, found = [], deep = 0) => {
      if (deep > DEEP) return found
      if (value.type === 'TSAsExpression' || value.type === 'TSSatisfiesExpression' || value.type === 'ParenthesizedExpression')
        return intentsOf(value.expression, found, deep + 1)
      if (value.type === 'ConditionalExpression') return intentsOf(value.alternate, intentsOf(value.consequent, found, deep + 1), deep + 1)
      if (value.type === 'LogicalExpression') return intentsOf(value.right, intentsOf(value.left, found, deep + 1), deep + 1)
      const memo = kept(value, 'useMemo')
      if (memo !== undefined) {
        for (const one of memo.body.type === 'BlockStatement' ? returnsOf(memo.body.body) : [memo.body]) intentsOf(one, found, deep + 1)
        return found
      }
      if (value.type === 'Identifier') {
        const definition = definitionOf(value, value.name)
        if (definition?.type === 'Variable' && definition.node.init !== null) intentsOf(definition.node.init, found, deep + 1)
        return found
      }
      if (value.type !== 'ObjectExpression') return found
      for (const property of value.properties) {
        if (property.type === 'SpreadElement') intentsOf(property.argument, found, deep + 1)
        else if (property.type === 'Property' && !property.computed && property.key.type === 'Identifier')
          found.push({ property, name: property.key.name, value: property.value })
      }
      return found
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
