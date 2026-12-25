import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

import { RuleTester } from 'vite-plus/lint/plugins-dev'
import { describe, expect, it } from 'vite-plus/test'

import { isoAfter } from '../src/budget/time'

/*
 * Althar's own lint rules (lint/, run on every package by the root vite.config.ts), as they read the code they check:
 * what each fails on, and what it leaves, as the docs it keeps say (docs/decisions/foundations.md, The UI is instant;
 * DEVELOPMENT.md, Tests that hold).
 * They are plain JavaScript, outside any package, so they are read here by their address.
 */

// RuleTester runs what it is given at once: each case below is a test of its own, which gives it its cases one at a time.
RuleTester.describe = (_name, run) => run()
RuleTester.it = (_name, run) => run()

/** A rule of lint/, by its file and its name there. */
const rule = async (file: string, name: string) =>
  ((await import(new URL(`../../../lint/${file}`, import.meta.url).href)) as Record<string, Parameters<RuleTester['run']>[1]>)[name]!

const pressAtOnce = await rule('press.js', 'pressAtOnce')
const offTheThread = await rule('thread.js', 'offTheThread')
const oneClock = await rule('clock.js', 'oneClock')
const oneRemoval = await rule('removal.js', 'oneRemoval')
const exportedWhereMade = await rule('exports.js', 'exportedWhereMade')
const testTime = await rule('budget.js', 'testTime')
const specTime = await rule('budget.js', 'specTime')
const systemKeys = await rule('keys.js', 'systemKeys')
const macOnly = await rule('mac.js', 'macOnly')
const noFutureDates = await rule('dates.js', 'noFutureDates')
const callsInAreas = await rule('areas.js', 'callsInAreas')
const callRules = await rule('areas.js', 'callRules')
const statusWords = await rule('words.js', 'statusWords')
const noHostNames = await rule('hosts.js', 'noHostNames')
const noAgentIds = await rule('agents.js', 'noAgentIds')
const layers = await rule('layers.js', 'layers')

describe('the plugin', () => {
  it('has every rule lint/ makes, by each name vite.config.ts turns one on by', async () => {
    const { default: plugin } = (await import(new URL('../../../lint/althar.js', import.meta.url).href)) as {
      default: { rules: Record<string, unknown> }
    }
    const files = readdirSync(new URL('../../../lint/', import.meta.url)).filter((file) => file !== 'althar.js')
    const made = (
      await Promise.all(files.map(async (file) => Object.values(await import(new URL(`../../../lint/${file}`, import.meta.url).href))))
    )
      .flat()
      .filter((value) => typeof value === 'object' && value !== null && 'create' in value)
    expect(made.filter((one) => !Object.values(plugin.rules).includes(one))).toEqual([])
    const config = readFileSync(new URL('../../../vite.config.ts', import.meta.url), 'utf8')
    const named = [...new Set([...config.matchAll(/'althar\/([a-z-]+)'/g)].map(([, name]) => name!))]
    expect(named.filter((name) => !(name in plugin.rules))).toEqual([])
    expect(Object.keys(plugin.rules).filter((name) => !named.includes(name))).toEqual([])
  })
})

const tsx = new RuleTester({ languageOptions: { sourceType: 'module', parserOptions: { lang: 'tsx' } } })
const ts = new RuleTester({ languageOptions: { sourceType: 'module', parserOptions: { lang: 'ts' } } })

type Cases = Parameters<RuleTester['run']>[2]
type Case = Cases['valid'][number] | Cases['invalid'][number]

/** A file a case names, from the repository's root. */
const fromRoot = (filename: string) => filename.replaceAll('\\', '/').replace(/^.*?\/(?=packages\/)/, '')

/** A case's code, and the file it is in where it names one, as its test is named. */
const codeOf = (test: Case) =>
  typeof test === 'string' ? test : test.filename === undefined ? test.code : `${fromRoot(test.filename)}: ${test.code}`

/**
 * Each case a test of its own, read by a run of RuleTester's own: within a run it refuses a case it has read, so a test
 * the stress run repeats would read as one written twice. A case that is written twice is still refused, here.
 */
const check = (tester: RuleTester, name: string, rule: Parameters<RuleTester['run']>[1], { valid, invalid }: Cases) =>
  describe(name, () => {
    const codes = [...valid, ...invalid].map(codeOf)
    it('has no case written twice', () => {
      expect(codes.filter((code, at) => codes.indexOf(code) !== at)).toEqual([])
    })
    for (const test of valid) it(`leaves ${codeOf(test)}`, () => tester.run(name, rule, { valid: [test], invalid: [] }))
    for (const test of invalid) it(`fails ${codeOf(test)}`, () => tester.run(name, rule, { valid: [], invalid: [test] }))
  })

/** A component, with what it declares before it returns `jsx`. */
const component = (jsx: string, before = '') => `export function View({ model, close }) {\n${before}\n  return ${jsx}\n}`

check(tsx, 'press-at-once', pressAtOnce, {
  valid: [
    // What shows changes first; the call catches up, and its failure takes it back.
    component(`<Button onClick={() => { close(); void model.save().catch(() => model.reopen()) }} />`),
    // A view model's intent, which changes what shows inside.
    component(`<Button onClick={() => void model.markDone()} />`),
    // A guard first, then the change.
    component(`<Button onClick={() => { if (model.task === null) return; close(); void model.save() }} />`),
    // Busy from the press, and let go of as the call answers: the call's own view model shows what it does.
    component(`<Button onClick={() => { setSaving(true); void model.save().finally(() => setSaving(false)) }} />`),
    component(`<Button onClick={() => { setBusy(true); void model.save().then(() => setBusy(false), fail) }} />`),
    // A `.then` that leaves the answer and takes the press back where it failed is a `.catch`.
    component(`<Button onClick={() => { setBusy(ask); void client.answer(id).then(() => undefined, (failure) => setError(failure)) }} />`),
    // A map of what shows, changed at once, is the press's result, not its busy.
    component(`<Button onClick={() => { setPending((now) => ({ ...now, [id]: value })); void save(id).then(read) }} />`),
    // A handler declared in the file that changes first.
    component(`<Button onClick={go} />`, `  const go = () => { close(); void model.save() }`),
    component(`<Button onClick={(id) => void go(id)} />`, `  function go(id) { model.hide(id); void model.save(id) }`),
    // One passed down, from another file, is review's to read.
    component(`<Button onClick={onSave} />`),
    // A wait on a press of the file's own, seen to change what shows first, comes after that change.
    component(`<Button onClick={async () => { await go(); close() }} />`, `  const go = () => { setHidden(true); return model.save() }`),
    component(
      `<Button onClick={() => void go().then(close)} />`,
      `  const go = useCallback(() => { cache.setQueryData(key, null); return model.save() }, [model])`,
    ),
    component(
      `<Button onClick={async () => { await go(); close() }} />`,
      `  const go = () => { setError(null); show(); return model.save() }\n  const show = () => setHidden(true)`,
    ),
    // A `.then` that only gives the answer back as a value leaves it, as `() => undefined` does.
    component(`<Button onClick={() => { setBusy(true); void model.save().then(() => null, (failure) => setError(failure)) }} />`),
    // What it declares first, given nothing yet, does nothing.
    component(`<Button onClick={() => { let saved; close(); void model.save().then((answer) => { saved = answer }) }} />`),
    // A call by what it computes is what it does first, which it can't see to be a wait.
    component(`<Button onClick={async () => { handlers[kind](); await model.save() }} />`),
    component(`<Button onClick={async () => { pick(kind)(); await model.save() }} />`),
    // Only an `on…` handler is a press.
    component(`<Input value={text} title={model.save().then(String)} onChange={(event) => setText(event.target.value)} />`),
  ],
  invalid: [
    { code: component(`<Button onClick={() => void model.markDone().then(close)} />`), errors: [{ messageId: 'waits' }] },
    { code: component(`<Button onSave={async () => { if (await model.save()) close() }} />`), errors: [{ messageId: 'waits' }] },
    // Busy alone isn't the press's result: what it does waits.
    {
      code: component(`<Button onClick={async () => { setBusy(true); await model.save(); close() }} />`),
      errors: [{ messageId: 'waits', data: { name: 'onClick', how: 'await' } }],
    },
    {
      code: component(`<Button onClick={() => { setError(null); setPending(true); void model.save().then(close) }} />`),
      errors: [{ messageId: 'waits', data: { name: 'onClick', how: '.then' } }],
    },
    // `.finally` waits like `.then`, where what it does is the press's result.
    {
      code: component(`<Button onClick={() => void model.save().finally(close)} />`),
      errors: [{ messageId: 'waits', data: { name: 'onClick', how: '.finally' } }],
    },
    // A function called where it is made runs as the handler does.
    {
      code: component(`<Button onClick={() => void (async () => { for (const id of ids) await model.file(id) })()} />`),
      errors: [{ messageId: 'waits', data: { name: 'onClick', how: 'await' } }],
    },
    // A handler named in place, or called by one, read where it is declared.
    {
      code: component(`<Button onClick={edit} />`, `  const edit = async () => { if (await model.takeBack(id)) restore() }`),
      errors: [{ messageId: 'named', data: { name: 'onClick', handler: 'edit', how: 'await' } }],
    },
    {
      code: component(
        `<Button onClick={(id) => void edit(id)} />`,
        `  async function edit(id) { setBusy(true); await model.takeBack(id); restore() }`,
      ),
      errors: [{ messageId: 'named', data: { name: 'onClick', handler: 'edit', how: 'await' } }],
    },
    {
      code: component(
        `<Button onClick={go} />`,
        `  const make = () => void model.make().then(open)\n  const go = () => { setBusy(true); make() }`,
      ),
      errors: [{ messageId: 'named', data: { name: 'onClick', handler: 'go', how: '.then' } }],
    },
    // Kept across renders, it is read all the same.
    {
      code: component(`<Button onClick={save} />`, `  const save = useCallback(async () => { await model.save(); close() }, [model])`),
      errors: [{ messageId: 'named', data: { name: 'onClick', handler: 'save', how: 'await' } }],
    },
    // A wait on one passed down isn't on a press of the file's own: what it shows is nothing the file can see.
    {
      code: component(`<Button onClick={async () => { await close(); model.hide() }} />`),
      errors: [{ messageId: 'waits', data: { name: 'onClick', how: 'await' } }],
    },
    // Nor on one of the file's own that waits first itself.
    {
      code: component(
        `<Button onClick={async () => { await go(); close() }} />`,
        `  const go = async () => { await model.save(); model.hide() }`,
      ),
      errors: [{ messageId: 'waits', data: { name: 'onClick', how: 'await' } }],
    },
    // One that changes first, given what a call answers, changes only once that answer is in.
    {
      code: component(
        `<Button onClick={async () => { await go(await model.pick()) }} />`,
        `  const go = (picked) => { setHidden(picked); return model.save(picked) }`,
      ),
      errors: [{ messageId: 'waits', data: { name: 'onClick', how: 'await' } }],
    },
    // A helper of the file's own that only calls on changes nothing the rule can see: awaiting or chaining it waits.
    {
      code: component(`<Button onClick={async () => { await load(); close() }} />`, `  const load = () => model.save()`),
      errors: [{ messageId: 'waits', data: { name: 'onClick', how: 'await' } }],
    },
    {
      code: component(`<Button onClick={() => void load().then(close)} />`, `  const load = () => model.save()`),
      errors: [{ messageId: 'waits', data: { name: 'onClick', how: '.then' } }],
    },
    {
      code: component(
        `<Button onClick={async () => { await load(); close() }} />`,
        `  const load = useCallback(() => model.save(), [model])`,
      ),
      errors: [{ messageId: 'waits', data: { name: 'onClick', how: 'await' } }],
    },
    // Nor does one whose first doing is a call it can't see into.
    {
      code: component(
        `<Button onClick={async () => { await go(); close() }} />`,
        `  const go = () => { model.hide(); return model.save() }`,
      ),
      errors: [{ messageId: 'waits', data: { name: 'onClick', how: 'await' } }],
    },
    // A guard that waits to know whether to go on, and a value kept from a wait, wait all the same.
    {
      code: component(`<Button onClick={async () => { if (!(await model.allowed())) return; close() }} />`),
      errors: [{ messageId: 'waits', data: { name: 'onClick', how: 'await' } }],
    },
    {
      code: component(`<Button onClick={async () => { saved = await model.save(); close() }} />`),
      errors: [{ messageId: 'waits', data: { name: 'onClick', how: 'await' } }],
    },
    // What it is given, taken apart, is given all the same.
    {
      code: component(`<Input onCommit={({ target }) => void model.save(target.value).then(close)} />`),
      errors: [{ messageId: 'waits', data: { name: 'onCommit', how: '.then' } }],
    },
  ],
})

/** A task's presses' one helper, as useTask has it: busy by its key, and what it is given to show, if anything. */
const ACT = `  const mark = useCallback((which, by) => setUnder((now) => new Map([...now, [which, by]])), [])
  const act = useCallback(async (action, which = 'act', shows) => {
    const showing = typeof shows === 'function' ? { show: shows } : shows
    let at = 0
    const kept = await press({ show: (made) => { setError(null); mark(which, 1); at = made; if (showing !== undefined) setShows((now) => [...now, [made, showing]]) }, send: action, back: fail })
    mark(which, -1)
  }, [press])`

/** The board's one helper, as useWorkActions has it: its card busy by a setter it is given, and moved where it is told. */
const BUSY = `  const busy = useCallback(async (mark, taskId, act, to) => {
    const set = (on) => mark((now) => (on ? new Set([...now, taskId]) : new Set([...now].filter((one) => one !== taskId))))
    set(true)
    setError(null)
    setFailed(({ [taskId]: _, ...rest }) => rest)
    const commandId = newCommandId()
    let moving
    if (to !== undefined) moving = synced.press({ commandId, edits: [{ kind: 'card', id: taskId, to: (card) => ({ ...card, to }) }] }, () => act(commandId))
    try { await (moving ?? act(commandId)); return true } catch (failure) { fail(failure); return false } finally { set(false) }
  }, [])`

/** A view model, which reads what it needs and returns `model`. */
const viewModel = (model: string, before = '') =>
  `export const useThing = (id) => {\n  const { client, cache } = useServices()\n${before}\n  return ${model}\n}`

check(ts, 'press-at-once in a view model', pressAtOnce, {
  valid: [
    // Its intents change what shows first, then send the call.
    viewModel(`{ set: (on) => { cache.setQueryData(key, on); void client.set(on) } }`),
    viewModel(
      `read === undefined ? null : { on: read.on, set }`,
      `  const set = useCallback((on) => { setShown(on); void client.set(on).catch(() => setShown(null)) }, [client])`,
    ),
    // Through a press of the file's own, which shows first, awaited to say whether it went through.
    viewModel(
      `{ answer: async (callId) => { let through = true; await act(() => client.answer(callId).catch(() => { through = false })); return through } }`,
      `  const act = useCallback(async (action) => { setShows((now) => [...now, action]); await action() }, [])`,
    ),
    viewModel(`{ set: (on) => change(on, () => client.set(on)) }`, `  const { change } = useSetting()`),
    // The window's one way to show a press at once: its `show` runs before its call goes.
    viewModel(
      `{ remove: async () => { const kept = await press({ show: () => setGone((now) => [...now, id]), send: () => client.remove(id), back: () => restore(id) }); return kept } }`,
      `  const press = usePress()`,
    ),
    viewModel(
      `{ set: (on) => void press({ show, send: () => client.set(on), back: read }) }`,
      `  const press = usePress()\n  const show = () => cache.setQueryData(key, on)`,
    ),
    // A press on the window's store shows its edits before its send goes, awaited or not.
    viewModel(
      `{ clear: async (taskId) => { const commandId = newCommandId(); await synced.press({ commandId, edits: [{ kind: 'card', id: taskId, to: () => null }] }, () => client.clear({ commandId, taskId })); close() } }`,
      `  const { synced } = useServices()`,
    ),
    // A function that shows only what it is given, given something to show, past marking its press under way.
    viewModel(
      `{ stop: () => act(() => client.stop(id), 'stop', (task) => ({ ...task, stopped: true })) }`,
      `  const press = usePress()\n${ACT}`,
    ),
    // A move is a change: closing a tab goes to the next at once, and lets go of its draft once there.
    viewModel(
      `{ closeNew: () => { if (draft === null) return; leaving(draft.id, go(next)) } }`,
      `  const go = (to) => navigate({ to })\n  const leaving = (id, going) => void going.finally(() => drafts.end(id))`,
    ),
    // A card marked busy by a setter passed in, then moved, as it is given somewhere to move to.
    viewModel(
      `{ markDone: useCallback(async (taskId) => track(await busy(setSettling, taskId, () => client.markDone(taskId), { to: 'settled' })), [busy]) }`,
      BUSY,
    ),
    // Intents kept by useCallback where they are written, and a model kept by useMemo, read as any.
    viewModel(`{ set: useCallback((on) => { setShown(on); void client.set(on) }, [client]) }`),
    viewModel(`useMemo(() => ({ set: (on) => { setShown(on); void client.set(on) } }), [client])`),
    // A form's answer given back as words, for its field: nothing waits but the form.
    viewModel(`{ answerQuestion: (callId) => client.answerQuestion(callId).then(() => null, (failure) => messageOf(failure)) }`),
    // What a function that isn't a hook returns is no view model's.
    `export const actions = (client) => ({ remove: async (id) => { await client.remove(id); refresh() } })`,
  ],
  invalid: [
    {
      code: viewModel(`{ remove: async () => { await client.remove(id); cache.invalidateQueries({ queryKey: key }) } }`),
      errors: [{ messageId: 'intent', data: { hook: 'useThing', name: 'remove', how: 'await' } }],
    },
    // Busy alone isn't its result.
    {
      code: viewModel(`{ remove }`, `  const remove = useCallback(() => { setBusy(true); client.remove(id).then(read) }, [client])`),
      errors: [{ messageId: 'intent', data: { hook: 'useThing', name: 'remove', how: '.then' } }],
    },
    // Through one it only calls, read where it is declared.
    {
      code: viewModel(
        `{ cleanUp: () => removing(() => client.cleanUp()) }`,
        `  const removing = useCallback((run) => { setBusy(true); setError(null); run().then(read, fail) }, [])`,
      ),
      errors: [{ messageId: 'intentNamed', data: { hook: 'useThing', name: 'cleanUp', handler: 'removing', how: '.then' } }],
    },
    // Behind null until it is read, and in a part spread in where the workspace allows it.
    {
      code: viewModel(`read === undefined ? null : { ...(allowed ? { pause: () => client.pause(id).finally(read) } : {}) }`),
      errors: [{ messageId: 'intent', data: { hook: 'useThing', name: 'pause', how: '.finally' } }],
    },
    {
      code: `export function useThing(client) {\n  return { start: async () => { const made = await client.start(); open(made) } }\n}`,
      errors: [{ messageId: 'intent', data: { hook: 'useThing', name: 'start', how: 'await' } }],
    },
    // A press that only marks itself busy shows nothing: it waits for its answer, awaited or not.
    {
      code: viewModel(
        `{ remove: async () => { await press({ show: () => setBusy(true), send: () => client.remove(id), back: fail }); close() } }`,
        `  const press = usePress()`,
      ),
      errors: [{ messageId: 'intent', data: { hook: 'useThing', name: 'remove', how: 'a press showing nothing' } }],
    },
    {
      code: viewModel(
        `{ remove: () => void press({ show: () => { setError(null); mark('remove', 1) }, send: () => client.remove(id), back: fail }) }`,
        `  const press = usePress()\n  const mark = (which, by) => setUnder((now) => new Map([...now, [which, by]]))`,
      ),
      errors: [{ messageId: 'intent', data: { hook: 'useThing', name: 'remove', how: 'a press showing nothing' } }],
    },
    // Nor does one given nothing to show.
    {
      code: viewModel(`{ remove: () => void press({ send: () => client.remove(id), back: fail }) }`, `  const press = usePress()`),
      errors: [{ messageId: 'intent', data: { hook: 'useThing', name: 'remove', how: 'a press showing nothing' } }],
    },
    {
      code: viewModel(
        `{ remove: async () => { await synced.press({ commandId, edits: [] }, () => client.remove({ commandId, id })); close() } }`,
        `  const { synced } = useServices()`,
      ),
      errors: [{ messageId: 'intent', data: { hook: 'useThing', name: 'remove', how: 'a press showing nothing' } }],
    },
    // A model behind a check, or said to be of a type, and one returned as the hook is written.
    {
      code: viewModel(`read !== undefined && { pause: () => client.pause(id).finally(read) }`),
      errors: [{ messageId: 'intent', data: { hook: 'useThing', name: 'pause', how: '.finally' } }],
    },
    {
      code: viewModel(`{ remove: async () => { await client.remove(id); close() } } satisfies ThingModel`),
      errors: [{ messageId: 'intent', data: { hook: 'useThing', name: 'remove', how: 'await' } }],
    },
    {
      code: `export const useThing = (client) => ({ start: async () => { await client.start(); open() } })`,
      errors: [{ messageId: 'intent', data: { hook: 'useThing', name: 'start', how: 'await' } }],
    },
    // A function that shows only what it is given, given nothing to show.
    {
      code: viewModel(`{ compact: () => act(() => client.compact(id)) }`, `  const press = usePress()\n${ACT}`),
      errors: [{ messageId: 'intentNamed', data: { hook: 'useThing', name: 'compact', handler: 'act', how: 'a press showing nothing' } }],
    },
    {
      code: viewModel(
        `{ resume: () => onTask((taskId) => client.resume(taskId)) }`,
        `  const press = usePress()\n${ACT}\n  const onTask = (action, which = 'act', shows) => act(() => action(id), which, shows)`,
      ),
      errors: [{ messageId: 'intentNamed', data: { hook: 'useThing', name: 'resume', handler: 'onTask', how: 'a press showing nothing' } }],
    },
    // Given nothing to move, the same card is only busy.
    {
      code: viewModel(
        `{ push: useCallback(async (taskId) => track(await busy(setPushing, taskId, () => client.push(taskId))), [busy]) }`,
        BUSY,
      ),
      errors: [{ messageId: 'intent', data: { hook: 'useThing', name: 'push', how: 'await' } }],
    },
    // A default of `false` takes nothing out, as one not given doesn't.
    {
      code: viewModel(
        `{ showEarlier: () => rewrite((threadId) => client.showEarlier(threadId)) }`,
        `  const rewrite = (action, clears = false) => { if (clears && read !== null) setGone(read.items); void action(id).then(readAgain) }`,
      ),
      errors: [{ messageId: 'intentNamed', data: { hook: 'useThing', name: 'showEarlier', handler: 'rewrite', how: '.then' } }],
    },
    // Kept by useCallback where it is written, and in a model kept by useMemo.
    {
      code: viewModel(`{ answer: useCallback((callId) => client.answer(callId).then(() => setDone(callId)), [client]) }`),
      errors: [{ messageId: 'intent', data: { hook: 'useThing', name: 'answer', how: '.then' } }],
    },
    {
      code: viewModel(
        `model`,
        `  const model = useMemo(() => { const read = cache.get(key); return { start: async () => { await client.start(read); open() } } }, [cache])`,
      ),
      errors: [{ messageId: 'intent', data: { hook: 'useThing', name: 'start', how: 'await' } }],
    },
  ],
})

check(ts, 'off-the-thread', offTheThread, {
  valid: [
    `import { execFile, spawn } from 'node:child_process'\nexecFile('git', ['status'])\nspawn('git')`,
    `import { cp } from 'node:fs/promises'\nawait cp('a', 'b', { recursive: true })`,
    // Another function of the same name, not the one imported.
    `import { execSync as run } from 'node:child_process'\nconst later = (run) => run()`,
    // What it can't name: a member or a key it computes, and a call of what a call gives.
    `import cp from 'node:child_process'\ncp[method]('git')\nconst { [method]: run } = cp\nrun('git')\nconst found = pick(runners)('git')`,
  ],
  invalid: [
    {
      code: `import { execSync } from 'node:child_process'\nexecSync('git status')`,
      errors: [{ messageId: 'holds', data: { name: 'execSync', what: 'a child process' } }],
    },
    {
      code: `import cp from 'node:child_process'\ncp.spawnSync('git')`,
      errors: [{ messageId: 'holds', data: { name: 'spawnSync', what: 'a child process' } }],
    },
    {
      code: `import * as fs from 'node:fs'\nfs['cpSync']('a', 'b')`,
      errors: [{ messageId: 'holds', data: { name: 'cpSync', what: 'a recursive copy' } }],
    },
    // By another name, imported or taken out under it.
    {
      code: `import { execFileSync as run, spawnSync as probe } from 'node:child_process'\nrun('git')\nconst found = probe('bwrap')`,
      errors: [
        { messageId: 'holds', data: { name: 'execFileSync', what: 'a child process' } },
        { messageId: 'holds', data: { name: 'spawnSync', what: 'a child process' } },
      ],
    },
    {
      code: `import cp from 'node:child_process'\nimport fs from 'node:fs'\nconst { spawnSync: probe } = cp\nconst { cpSync: copy = fs.cpSync } = fs\nconst run = () => probe('bwrap')\ncopy('a', 'b')`,
      errors: [
        { messageId: 'holds', data: { name: 'spawnSync', what: 'a child process' } },
        { messageId: 'holds', data: { name: 'cpSync', what: 'a recursive copy' } },
      ],
    },
    // Named as a string, imported or taken out, beside others taken out with it.
    {
      code: `import { 'execSync' as run } from 'node:child_process'\nrun('git status')`,
      errors: [{ messageId: 'holds', data: { name: 'execSync', what: 'a child process' } }],
    },
    {
      code: `import cp from 'node:child_process'\nconst { 'spawnSync': probe, execFile, ...rest } = cp\nprobe('bwrap')`,
      errors: [{ messageId: 'holds', data: { name: 'spawnSync', what: 'a child process' } }],
    },
    {
      code: `import fs from 'node:fs'\nconst { ['cpSync']: copy } = fs\ncopy('a', 'b')`,
      errors: [{ messageId: 'holds', data: { name: 'cpSync', what: 'a recursive copy' } }],
    },
  ],
})

check(ts, 'one-clock', oneClock, {
  valid: [
    // The time and the waits through Effect's Clock, which a test moves.
    `const read = Effect.gen(function* () { const at = yield* Clock.currentTimeMillis; const now = yield* DateTime.now })`,
    `const later = Effect.sleep('1 second').pipe(Effect.andThen(read))`,
    // A date of a time given, read or parsed, is no clock.
    `const day = new Date(at)`,
    `const at = Date.parse(text)`,
    // Another object's timers and members, and a member named by what it reads.
    `globalThis.queueMicrotask(next)`,
    `const read = clocks[which]()`,
    `scheduler.setTimeout(next)`,
  ],
  invalid: [
    { code: `const at = Date.now()`, errors: [{ messageId: 'read', data: { read: 'Date.now', instead: 'Clock.currentTimeMillis' } }] },
    { code: `const at = Date['now']()`, errors: [{ messageId: 'read', data: { read: 'Date.now', instead: 'Clock.currentTimeMillis' } }] },
    {
      code: `const started = performance.now()`,
      errors: [{ messageId: 'read', data: { read: 'performance.now', instead: 'Clock.currentTimeMillis' } }],
    },
    {
      code: `const now = DateTime.nowUnsafe()`,
      errors: [{ messageId: 'read', data: { read: 'DateTime.nowUnsafe', instead: 'DateTime.now' } }],
    },
    { code: `const now = new Date()`, errors: [{ messageId: 'now', data: { read: 'new Date()' } }] },
    { code: `const now = Date()`, errors: [{ messageId: 'now', data: { read: 'Date()' } }] },
    { code: `setTimeout(done, 100)`, errors: [{ messageId: 'timer', data: { read: 'setTimeout', instead: 'Effect.sleep' } }] },
    {
      code: `const ticking = setInterval(tick, 1000)`,
      errors: [{ messageId: 'timer', data: { read: 'setInterval', instead: 'Schedule' } }],
    },
    // Read off the global object, by either of its names.
    { code: `globalThis.setTimeout(done, 100)`, errors: [{ messageId: 'timer', data: { read: 'setTimeout', instead: 'Effect.sleep' } }] },
    { code: `window.setInterval(tick, 1000)`, errors: [{ messageId: 'timer', data: { read: 'setInterval', instead: 'Schedule' } }] },
  ],
})

check(ts, 'one-removal', oneRemoval, {
  valid: [
    // The two helpers, retried and saying what stayed.
    `import { cleanUp, removeFully } from '@althar/provider-adapters'\nconst cleared = cleanUp(folder, 'where an agent was asked its models')\nconst removed = removeFully(worktree)`,
    // What else node:fs/promises has, and an `rm` of another module's or object's.
    `import { readFile, unlink } from 'node:fs/promises'\nawait readFile(path)\nawait unlink(path)`,
    `import { rm } from './rows'\nrm(row)`,
    `import { rm as remove } from './rows'\nremove(row)`,
    `rows.rm(row)`,
    `import * as fs from 'node:fs'\nfs.unlinkSync(path)`,
    `fs[method](path)`,
    `const removed = pick(removers)(folder)`,
  ],
  invalid: [
    {
      code: `import { rmSync } from 'node:fs'\nrmSync(folder, { recursive: true })`,
      errors: [{ messageId: 'remove', data: { name: 'rmSync' } }],
    },
    { code: `import fs from 'node:fs'\nfs.rmdirSync(folder)`, errors: [{ messageId: 'remove', data: { name: 'rmdirSync' } }] },
    { code: `fs['rmSync'](folder)`, errors: [{ messageId: 'remove', data: { name: 'rmSync' } }] },
    // From node:fs/promises, by the name it is imported as.
    {
      code: `import { rm } from 'node:fs/promises'\nawait rm(folder, { recursive: true })`,
      errors: [{ messageId: 'remove', data: { name: 'rm' } }],
    },
    { code: `import { rmdir as drop } from 'fs/promises'\nawait drop(folder)`, errors: [{ messageId: 'remove', data: { name: 'drop' } }] },
    {
      code: `import { 'rm' as remove } from 'node:fs/promises'\nawait remove(folder)`,
      errors: [{ messageId: 'remove', data: { name: 'remove' } }],
    },
    // Or through the module, as node:fs's `promises` or node:fs/promises itself, by whatever name.
    { code: `import fs from 'node:fs'\nawait fs.promises.rm(folder)`, errors: [{ messageId: 'remove', data: { name: 'rm' } }] },
    {
      code: `import { promises } from 'node:fs'\nawait promises.rmdir(folder)`,
      errors: [{ messageId: 'remove', data: { name: 'rmdir' } }],
    },
    {
      code: `import { promises as files } from 'node:fs'\nawait files.rm(folder)`,
      errors: [{ messageId: 'remove', data: { name: 'rm' } }],
    },
    {
      code: `import * as fs from 'node:fs/promises'\nawait fs.rm(folder, { recursive: true, force: true })`,
      errors: [{ messageId: 'remove', data: { name: 'rm' } }],
    },
    { code: `import files from 'fs/promises'\nawait files['rmdir'](folder)`, errors: [{ messageId: 'remove', data: { name: 'rmdir' } }] },
  ],
})

check(ts, 'test-time', testTime, {
  valid: [
    `it('reads the store', () => {})`,
    `it.live('reads the store', () => Effect.void, budget.large)`,
    `describe('the store', () => {})`,
    `beforeEach(() => reset())`,
    `await until(read, (value) => value > 0)`,
    `await until(read, (value) => value > 0, 'the store to have a row')`,
    `await screen.findByText('Ready')`,
    `await waitFor(() => expect(row).toBeVisible())`,
    `for (let index = 0; index < 3; index++) rows.push(index)`,
    // A function called where it is made is no test.
    `await (async () => { await until(read, (value) => value > 0) })()`,
  ],
  invalid: [
    { code: `it('reads the store', () => {}, 30_000)`, errors: [{ messageId: 'own', data: { what: 'A test', time: '30_000' } }] },
    { code: `it.live.skipIf(windows)('reads', () => Effect.void, 5000)`, errors: [{ messageId: 'own' }] },
    { code: `test('reads', { timeout: 5000 }, () => {})`, errors: [{ messageId: 'own' }] },
    { code: `beforeAll(() => start(), 60_000)`, errors: [{ messageId: 'own', data: { what: 'A hook', time: '60_000' } }] },
    {
      code: `await until(read, (value) => value > 0, 'a row', 5000)`,
      errors: [{ messageId: 'own', data: { what: 'A wait', time: '5000' } }],
    },
    { code: `await until(read, (value) => value > 0, 5000)`, errors: [{ messageId: 'own' }] },
    {
      code: `await screen.findByText('Ready', {}, { timeout: 5000 })`,
      errors: [{ messageId: 'own', data: { what: 'A find', time: '{ timeout: 5000 }' } }],
    },
    { code: `await waitFor(() => expect(row).toBeVisible(), { timeout: 5000 })`, errors: [{ messageId: 'own' }] },
    {
      code: `for (let tries = 0; tries < 50; tries++) { if (ready()) break; await new Promise((done) => setTimeout(done, 100)) }`,
      errors: [{ messageId: 'loop' }],
    },
  ],
})

check(ts, 'spec-time', specTime, {
  valid: [
    `await expect(page.getByText('Ready')).toBeVisible()`,
    `await expect(page.getByText('Ready')).toBeVisible({ timeout: budget.medium })`,
    `export default defineConfig({ timeout: budget.large, expect: { timeout: budget.medium } })`,
    `page.setDefaultTimeout(budget.medium)`,
    `await page.waitForFunction(() => document.title === 'Althar')`,
  ],
  invalid: [
    { code: `await expect(page.getByText('Ready')).toBeVisible({ timeout: 10_000 })`, errors: [{ messageId: 'own' }] },
    { code: `test.use({ actionTimeout: 5000 })`, errors: [{ messageId: 'own' }] },
    { code: `test.use({ 'navigationTimeout': 5000, [option]: 1 })`, errors: [{ messageId: 'own' }] },
    { code: `await page.waitForTimeout(500)`, errors: [{ messageId: 'sleep' }] },
    { code: `test.setTimeout(120_000)`, errors: [{ messageId: 'test' }] },
    { code: `test.info().setTimeout(120_000)`, errors: [{ messageId: 'test' }] },
    { code: `test.slow()`, errors: [{ messageId: 'test' }] },
    { code: `await page.evaluate(() => new Promise((done) => window.setTimeout(done, 100)))`, errors: [{ messageId: 'sleep' }] },
    { code: `await new Promise((done) => setTimeout(done, 100))`, errors: [{ messageId: 'sleep' }] },
    { code: `page.setDefaultTimeout(5000)`, errors: [{ messageId: 'every' }] },
    {
      code: `for (let tries = 0; tries < 20; tries++) { if (await ready()) break; await page.waitForTimeout(100) }`,
      errors: [{ messageId: 'loop' }, { messageId: 'sleep' }],
    },
  ],
})

check(ts, 'system-keys', systemKeys, {
  valid: [`await page.keyboard.press('ControlOrMeta+n')`, `await page.keyboard.press('Enter')`, `await input.press('Shift+Tab')`],
  invalid: [
    { code: `await page.keyboard.press('Meta+n')`, errors: [{ messageId: 'mac', data: { key: 'Meta+n', rest: 'n' } }] },
    {
      code: `await page.keyboard['press']('Meta+Shift+p')`,
      errors: [{ messageId: 'mac', data: { key: 'Meta+Shift+p', rest: 'Shift+p' } }],
    },
  ],
})

// Relative to now, as a test's future dates must be.
const tomorrow = isoAfter(86_400_000)
const yesterday = isoAfter(-86_400_000)

check(ts, 'no-future-dates', noFutureDates, {
  valid: [
    `const at = '${yesterday}'`,
    `const at = isoAfter(86_400_000)`,
    `// ends ${tomorrow}`,
    `/* ends ${tomorrow} */ const day = 1`,
    // A calendar date in words is copy.
    `const said = 'Renews on ${tomorrow.slice(0, 10)}, as the plan says'`,
    `const pattern = /${tomorrow.slice(0, 4)}-\\d{2}/`,
  ],
  invalid: [
    { code: `const at = '${tomorrow}'`, errors: [{ messageId: 'future', data: { date: tomorrow } }] },
    { code: `const day = '${tomorrow.slice(0, 10)}'`, errors: [{ messageId: 'future' }] },
    { code: `const json = '{"at":"${tomorrow}"}'`, errors: [{ messageId: 'future' }] },
    { code: `sql\`SELECT '${tomorrow}'\``, errors: [{ messageId: 'future' }] },
  ],
})

check(ts, 'calls-in-areas', callsInAreas, {
  valid: [
    // The contract's protocol/api.ts merges the areas' groups, and the runtime's spreads their handlers.
    `export const Api = WorkspaceApi.merge(DevicesApi, ThreadsApi)`,
    `const handlers = { ...areas.workspace, ...areas.threads } satisfies ApiHandlers`,
    `function* compose(kit) { return { workspace: yield* workspaceHandlers(kit), threads: yield* threadsHandlers(kit) } }`,
    `const all = merged satisfies ApiHandlers`,
    // A call elsewhere is no RPC.
    `function* read(api, threadId) { return yield* api.call(threadId) }`,
  ],
  invalid: [
    { code: `export const Planted = call('Planted', {}, Schema.String)`, errors: [{ messageId: 'defined' }] },
    { code: `export const Planted = command('Planted', {})`, errors: [{ messageId: 'defined' }] },
    { code: `const Planted = Rpc.make('Planted', { success: Schema.String })`, errors: [{ messageId: 'defined' }] },
    { code: `export const PlantedApi = RpcGroup.make(Planted)`, errors: [{ messageId: 'defined' }] },
    {
      code: `const handlers = { ...areas.workspace, Planted: () => Effect.void } satisfies ApiHandlers`,
      errors: [{ messageId: 'handled' }],
    },
    {
      code: `const more = { Planted: () => Effect.void, Again() { return Effect.void } } satisfies Partial<ApiHandlers>`,
      errors: [{ messageId: 'handled' }, { messageId: 'handled' }],
    },
  ],
})

check(ts, 'call-rules', callRules, {
  valid: [
    // A call says its rules as it is made, and says none where a socket may not make it.
    `export const ThingsApi = RpcGroup.make(call('GetThing', {}, Thing, { socket: true }), command('SetThing', { on: Schema.Boolean }, Thing))`,
    `const streamed = stream('WatchThings', {}, Thing, { socket: true })`,
    // What call, command and stream can't make is given to ruled as it is made.
    `const listed = ruled(Rpc.make('ListThings', { success: Things, error: ApiError }), { socket: true, lane: 'background' })`,
    // An annotation that is no rule is the RPC's own.
    `const traced = call('GetThing', {}, Thing).annotate(Traced, true)`,
  ],
  invalid: [
    { code: `const bare = Rpc.make('ListThings', { success: Things, error: ApiError })`, errors: [{ messageId: 'unruled' }] },
    {
      code: `const late = ruled(Schema.Void, Rpc.make('ListThings', { success: Things, error: ApiError }))`,
      errors: [{ messageId: 'unruled' }, { messageId: 'unruled' }],
    },
    { code: `const opened = call('GetThing', {}, Thing).annotate(SocketAllowed, true)`, errors: [{ messageId: 'annotated' }] },
    // Nor merged on, nor on every call of a group at once.
    {
      code: `const merged = call('GetThing', {}, Thing).annotateMerge(Context.make(Open, true))`,
      errors: [{ messageId: 'annotated' }],
    },
    { code: `const all = RpcGroup.make(call('GetThing', {}, Thing)).annotateRpcs(Traced, true)`, errors: [{ messageId: 'annotated' }] },
    // A rule's annotation by another name, or read from where it is kept.
    { code: `import { SocketAllowed as Open } from './rpc'`, errors: [{ messageId: 'annotated' }] },
    { code: `const opened = call('GetThing', {}, Thing).annotate(rpc.SocketAllowed, true)`, errors: [{ messageId: 'annotated' }] },
    // Effect's RPC by another name, an RPC made another way, and one already ruled given to ruled again.
    { code: `import { Rpc as R } from 'effect/rpc'`, errors: [{ messageId: 'unruled' }] },
    {
      code: `const custom = ruled(Rpc.custom('GetThing'), { socket: true })`,
      errors: [{ messageId: 'unruled' }, { messageId: 'unruled' }],
    },
    { code: `const again = ruled(call('GetThing', {}, Thing, { admin: true }), { socket: true })`, errors: [{ messageId: 'unruled' }] },
    {
      code: `const both = Rpc.make('WatchThings', { success: Thing, error: ApiError, stream: true }).annotate(Lane, 'background')`,
      errors: [{ messageId: 'annotated' }, { messageId: 'unruled' }],
    },
  ],
})

check(ts, 'status-words', statusWords, {
  valid: [
    // The kit's words, and a word one place says differently, by its name.
    `const text = { status: taskStatusText, lane: boardLaneText }`,
    `const status = { ...taskStatusText, [TaskStatus.Done]: READY }`,
    `const shown = { ...text.status, [status]: said }`,
    // Words derived from the kit's, and what isn't a word.
    `const status = { ...taskStatusText, [TaskStatus.Stopped]: \`\${taskStatusText[TaskStatus.Stopped]} by you\` }`,
    `const RANK: Record<TaskStatus, number> = { [TaskStatus.Running]: 0, [TaskStatus.Yours]: 1 }`,
    `const empty = { [BoardLane.Next]: { title: 'Nothing queued' } }`,
    // Only a key written as a status's or a lane's member is the rule's.
    `const kinds = { you: 'Needs you', 'running': 'Running' }`,
    `const other = { [FoundState.Yours]: 'Needs you' }`,
  ],
  invalid: [
    {
      code: `const status = { [TaskStatus.Yours]: 'Waiting on you' }`,
      errors: [{ messageId: 'word', data: { member: 'TaskStatus.Yours' } }],
    },
    { code: `const lane = { [BoardLane.Yours]: 'Needs you' }`, errors: [{ messageId: 'word', data: { member: 'BoardLane.Yours' } }] },
    // A table written out, every word of it.
    {
      code: `const status = { [TaskStatus.Running]: 'Running', [TaskStatus.Done]: 'Done' } satisfies Record<TaskStatus, string>`,
      errors: [{ messageId: 'word' }, { messageId: 'word' }],
    },
    // One word over the kit's, written out.
    { code: `const status = { ...taskStatusText, [TaskStatus.Done]: 'Ready' }`, errors: [{ messageId: 'word' }] },
    { code: `const status = { [TaskStatus.Stopped]: \`Stopped by you\` }`, errors: [{ messageId: 'word' }] },
    { code: `const status = { [TaskStatus.Queued]: 'Waiting' as const }`, errors: [{ messageId: 'word' }] },
  ],
})

check(ts, 'no-host-names', noHostNames, {
  valid: [
    // What differs is the adapter's to say.
    `const ref = host.hosting.changeRef(pull.number) ?? \`refs/heads/\${pull.source}\``,
    `if (!host.hosting.teams && teams.length > 0) refuse()`,
    `const listed = trackerCapabilities(product)?.repositories === true`,
    // A host named where nothing is decided by it: a value it is given, a default, a list of every product.
    `fail(new NotConnected({ product: known?.product ?? 'github', what }))`,
    `const copilot = { product: 'github', webUrl }`,
    `const PRODUCTS = ['github', 'gitlab', 'bitbucket_cloud', 'linear'] as const`,
    `const ids = [['github', given('ALTHAR_GITHUB_CLIENT_ID')], ['gitlab', given('ALTHAR_GITLAB_CLIENT_ID')]]`,
    // Another name, and a host's name read off a value rather than compared.
    `if (product === 'linear') read()`,
    `const { github } = baked`,
    `const url = \`https://github.com/\${path}\``,
    `if (url.includes('github.com')) link()`,
    // A start of no host's name alone, a regex naming none, a list nothing looks in, and lookups that name no host.
    `if (program.startsWith('git-credential')) refuse()`,
    `const ssh = remote.startsWith('git@')`,
    `const yaml = /\\.ya?ml$/.test(file)`,
    `const LISTED = ['.github/', 'docs/']\nconst listed = LISTED.includes(path)`,
    `const known = Object.keys(table).includes(key)`,
    // A host in a regex as an address, a scheme, what a server wrote or a token's start: where, not which host decides.
    `const credit = /Opened by \\[Althar\\]\\(https:\\/\\/github\\.com\\/AltharIDE\\/althar\\)/`,
    `const git = /^(git\\+|github:|gitlab:|bitbucket:)/`,
    `const said = line.replace(/^(GitLab:|error:)\\s*/i, '')`,
    `const secret = /\\b(?:gh[pousr]_|github_pat_)[A-Za-z0-9_]{16,}/g`,
  ],
  invalid: [
    { code: `if (host.product === 'github') teams()`, errors: [{ messageId: 'named', data: { name: 'github' } }] },
    { code: `const words = 'gitlab' !== product ? a : b`, errors: [{ messageId: 'named', data: { name: 'gitlab' } }] },
    {
      code: `const two = product === 'github' || product === 'gitlab'`,
      errors: [
        { messageId: 'named', data: { name: 'github' } },
        { messageId: 'named', data: { name: 'gitlab' } },
      ],
    },
    { code: `if (link.product == 'bitbucket_cloud') refuse()`, errors: [{ messageId: 'named', data: { name: 'bitbucket_cloud' } }] },
    { code: `const scm = product === \`bitbucket_dc\``, errors: [{ messageId: 'named', data: { name: 'bitbucket_dc' } }] },
    // The service's name, and its name as the person reads it.
    { code: `const tool = service === 'bitbucket' ? null : 'gh'`, errors: [{ messageId: 'named', data: { name: 'bitbucket' } }] },
    { code: `if (name === 'GitHub') seal()`, errors: [{ messageId: 'named', data: { name: 'GitHub' } }] },
    {
      code: `const tool = (product) => {\n  switch (product) {\n    case 'github':\n      return 'gh'\n    default:\n      return null\n  }\n}`,
      errors: [{ messageId: 'named', data: { name: 'github' } }],
    },
    { code: `const bitbucket = product.startsWith('bitbucket')`, errors: [{ messageId: 'named', data: { name: 'bitbucket' } }] },
    { code: `const host = ['github', 'gitlab'].includes(product)`, errors: [{ messageId: 'named', data: { name: 'github' } }] },
    { code: `const host = new Set(['gitlab']).has(product)`, errors: [{ messageId: 'named', data: { name: 'gitlab' } }] },
    { code: `const host = HOSTED.has('github')`, errors: [{ messageId: 'named', data: { name: 'github' } }] },
    // Under a cast, through Object.is, by a start of its name, in a regex.
    { code: `if (product === ('github' as Product)) teams()`, errors: [{ messageId: 'named', data: { name: 'github' } }] },
    { code: `const lab = product === ('gitlab' satisfies Product)`, errors: [{ messageId: 'named', data: { name: 'gitlab' } }] },
    { code: `const hub = Object.is(product, 'github')`, errors: [{ messageId: 'named', data: { name: 'github' } }] },
    { code: `const cloud = product.startsWith('bitbucket_')`, errors: [{ messageId: 'named', data: { name: 'bitbucket_' } }] },
    { code: `const bitbucket = /^bitbucket/.test(product)`, errors: [{ messageId: 'named', data: { name: 'bitbucket' } }] },
    { code: `const lab = product.match(/gitlab/)`, errors: [{ messageId: 'named', data: { name: 'gitlab' } }] },
    // A list under a cast, or held in a constant and looked in; a set or a map made of names.
    {
      code: `const host = (['github', 'gitlab'] as const).includes(product)`,
      errors: [{ messageId: 'named', data: { name: 'github' } }],
    },
    {
      code: `const HOSTS = ['github', 'gitlab']\nconst host = HOSTS.includes(product)`,
      errors: [{ messageId: 'named', data: { name: 'github' } }],
    },
    {
      code: `const host = (product) => HOSTS.includes(product)\nconst HOSTS = ['gitlab'] as const`,
      errors: [{ messageId: 'named', data: { name: 'gitlab' } }],
    },
    {
      code: `const HOSTS = new Set(['github'])\nconst host = HOSTS.has(product)`,
      errors: [{ messageId: 'named', data: { name: 'github' } }],
    },
    { code: `const ALLOWED = new Map([['github', 5_000]])`, errors: [{ messageId: 'named', data: { name: 'github' } }] },
    // A table by host decides by its name as a comparison does, however its key is written.
    {
      code: `const ALLOWED = { github: 5_000, 'gitlab': 3_600 }`,
      errors: [
        { messageId: 'keyed', data: { name: 'github' } },
        { messageId: 'keyed', data: { name: 'gitlab' } },
      ],
    },
    { code: `const ALLOWED = { ['github']: 5_000 }`, errors: [{ messageId: 'keyed', data: { name: 'github' } }] },
    { code: `const ALLOWED = { GitHub: 5_000 }`, errors: [{ messageId: 'keyed', data: { name: 'GitHub' } }] },
    // A key that only happens to be one is named otherwise.
    { code: `const said = { github }`, errors: [{ messageId: 'keyed', data: { name: 'github' } }] },
  ],
})

check(ts, 'no-agent-ids', noAgentIds, {
  valid: [
    // What differs is the agent's strategy, or the person's agent's keeper, to say.
    `if (definition.strategy.compacts) compact()`,
    `const lists = definition.strategy.usage === 'listing'`,
    `const { program, keeps } = keeperOf(agent)`,
    `if (definition.native !== undefined) return copilot.status(account.id)`,
    // An agent named where nothing is decided by it: a value it is given, a default lead, a list of every agent.
    `const wanted = agentId ?? implement?.agentId ?? 'claude-code'`,
    `noteServerStatus(io, 'claude', server.name, status)`,
    `const BROUGHT = [{ tool: 'codex', agentId: 'codex', programs: ['codex'] }]`,
    `export const SYNCED_AGENTS = ['claude', 'codex', 'opencode'] as const`,
    // Another id, a provider's, and an agent's id read off a value rather than compared.
    `if (provider === 'openai') week()`,
    `if (credential.provider === 'opencode-go') go()`,
    `const { codex } = places`,
    `const workspace = places.claude`,
    // A model's name, a program's path and a call's name: a start, a regex, another case.
    `if (model.startsWith('claude-')) anthropic()`,
    `const openAi = /\\b(gpt[- ]|codex\\b|o[1-9]\\b)/.test(name)`,
    `if (path.endsWith('/codex')) found()`,
    `const handlers = { OpenCode: open, OpenInEditor: open }`,
    `if (name === 'Codex') say()`,
    // A list nothing looks in, an id held and given as a value, and lookups that name no agent.
    `const LISTED = ['claude', 'codex']\nconst all = [...LISTED, 'aider']`,
    `const LEAD = 'claude-code'\nconst lead = { agentId: LEAD, model: null }`,
    `const lead = 'claude-code'\nconst same = agentId === other`,
    // Rows found by a field, each naming its agent among its facts, as the registry's entries are found by their id.
    `const TOOLS = [{ tool: 'codex', name: 'Codex' }]\nconst tool = TOOLS.find((one) => one.tool === given)`,
    // A table made for every agent, a set of other names, and a key from a constant that holds no agent's id.
    `const none = Object.fromEntries(SYNCED_AGENTS.map((agent) => [agent, []]))`,
    `const HOSTS = ['github']\nconst hosted = new Set(HOSTS)`,
    `const KEY = 'tool'\nconst row = { [KEY]: 1 }`,
    `const known = Object.keys(table).includes(key)`,
  ],
  invalid: [
    { code: `if (account.agentId === 'copilot') host()`, errors: [{ messageId: 'named', data: { name: 'copilot' } }] },
    { code: `const words = 'codex' !== agentId ? a : b`, errors: [{ messageId: 'named', data: { name: 'codex' } }] },
    {
      code: `const compacts = id === 'claude-code' || id === 'codex' || id === 'opencode'`,
      errors: [
        { messageId: 'named', data: { name: 'claude-code' } },
        { messageId: 'named', data: { name: 'codex' } },
        { messageId: 'named', data: { name: 'opencode' } },
      ],
    },
    { code: `if (agent == 'claude') run()`, errors: [{ messageId: 'named', data: { name: 'claude' } }] },
    { code: `const native = definition.native === \`copilot\``, errors: [{ messageId: 'named', data: { name: 'copilot' } }] },
    { code: `const shared = 'codex' in week`, errors: [{ messageId: 'named', data: { name: 'codex' } }] },
    {
      code: `const switchers = (agentId) => {\n  switch (agentId) {\n    case 'codex':\n      return codexProfiles\n    default:\n      return []\n  }\n}`,
      errors: [{ messageId: 'named', data: { name: 'codex' } }],
    },
    // Under a cast, through Object.is, matched, in a list written there or held, in a set or a map.
    { code: `if (agentId === ('codex' as AgentId)) app()`, errors: [{ messageId: 'named', data: { name: 'codex' } }] },
    { code: `const kimi = Object.is(agentId, 'kimi')`, errors: [{ messageId: 'named', data: { name: 'kimi' } }] },
    { code: `const listed = ids.includes('opencode')`, errors: [{ messageId: 'named', data: { name: 'opencode' } }] },
    { code: `const any = HOMES.has('grok')`, errors: [{ messageId: 'named', data: { name: 'grok' } }] },
    { code: `const two = ['codex', 'opencode'].includes(agentId)`, errors: [{ messageId: 'named', data: { name: 'codex' } }] },
    {
      code: `const WEEK = ['codex', 'opencode'] as const\nconst draws = WEEK.includes(agentId)`,
      errors: [{ messageId: 'named', data: { name: 'codex' } }],
    },
    { code: `const ONE = new Set(['mistral-vibe'])`, errors: [{ messageId: 'named', data: { name: 'mistral-vibe' } }] },
    { code: `const MAKERS = new Map([['codex', 'OpenAI']])`, errors: [{ messageId: 'named', data: { name: 'codex' } }] },
    // A table by agent decides by its id as a comparison does, however its key is written.
    {
      code: `const AGENT_MAKERS = { 'claude-code': 'Anthropic', codex: 'OpenAI' }`,
      errors: [
        { messageId: 'keyed', data: { name: 'claude-code' } },
        { messageId: 'keyed', data: { name: 'codex' } },
      ],
    },
    { code: `const plans = { ['opencode']: 'OpenCode' }`, errors: [{ messageId: 'keyed', data: { name: 'opencode' } }] },
    {
      code: `const none = { claude: [], codex: [], opencode: [] }`,
      errors: [
        { messageId: 'keyed', data: { name: 'claude' } },
        { messageId: 'keyed', data: { name: 'codex' } },
        { messageId: 'keyed', data: { name: 'opencode' } },
      ],
    },
    // A key that only happens to be one is named otherwise.
    { code: `const week = { codex: onPlan[0], openCode }`, errors: [{ messageId: 'keyed', data: { name: 'codex' } }] },
    // A set made of a list held in a constant, an object made of pairs, and a key computed from a constant holding one.
    {
      code: `const LISTING = ['opencode']\nconst lists = new Set(LISTING).has(agentId)`,
      errors: [{ messageId: 'named', data: { name: 'opencode' } }],
    },
    { code: `const MAKERS = Object.fromEntries([['codex', 'OpenAI']])`, errors: [{ messageId: 'named', data: { name: 'codex' } }] },
    {
      code: `const CODEX = 'codex'\nconst makers = { [CODEX]: 'OpenAI' }`,
      errors: [{ messageId: 'keyed', data: { name: 'codex' } }],
    },
    // An id held in a constant, then compared or switched on.
    { code: `const LEAD = 'claude-code'\nconst leads = agentId === LEAD`, errors: [{ messageId: 'named', data: { name: 'claude-code' } }] },
    {
      code: `const shares = (agentId) => {\n  switch (agentId) {\n    case CODEX:\n      return true\n  }\n}\nconst CODEX = 'codex' as const`,
      errors: [{ messageId: 'named', data: { name: 'codex' } }],
    },
  ],
})

/** A module of the kit, by its path under src/: the file itself, so the rule finds a part's `.tsx` and its styles. */
const kit = (path: string) => join(import.meta.dirname, '../../ui/src', path)

/** What the rule says of an import across the kit's parts. */
const beside = (path: string, target: string) => ({
  messageId: 'beside',
  data: { path, from: path.split('/')[0], target, to: target.split('/')[0], layer: 'parts' },
})

check(tsx, 'layers, in the kit', layers, {
  valid: [
    // Down the layers: a part takes primitives, a primitive foundations, foundations the helpers.
    { filename: kit('thread/Step/Step.tsx'), code: `import { Button } from '../../primitives/Button/Button'` },
    { filename: kit('foundations/Icon/Icon.tsx'), code: `import { cx } from '../../lib/cx'` },
    { filename: kit('seal/seal.ts'), code: `import { LOGO_BORE } from '../foundations/Logo/Logo.paths'` },
    // Within an area, and its own styles.
    { filename: kit('thread/Review/Review.tsx'), code: `import { Step } from '../Step/Step'\nimport s from './Review.module.css'` },
    // A screen is made of any area's parts; the opening takes the launch's timeline.
    {
      filename: kit('screens/Home/Home.tsx'),
      code: `import { ProjectList } from '../../home/ProjectList/ProjectList'\nimport { Composer } from '../../composer/Composer/Composer'`,
    },
    { filename: kit('opening.ts'), code: `export * from './screens/Launch/timeline'` },
    // A story shows any part, with the demo world.
    {
      filename: kit('thread/Turn/Turn.stories.tsx'),
      code: `import { Composer } from '../../composer/Composer/Composer'\nimport { STAGES } from '../../fixtures/coordinator'\nimport { States } from '../../storybook/States'`,
    },
    // A type loads nothing.
    { filename: kit('outputs/LineComments/LineComments.tsx'), code: `import type { DiffLine } from '../../thread/Diff/Diff'` },
    // An import the table lists, with why.
    { filename: kit('thread/CheckoutAsk/CheckoutAsk.tsx'), code: `import { FileChips } from '../../board/BoardCard/Chips'` },
    // A module loaded by a name it is given, what lies outside the table's folder, and a file of no table's.
    { filename: kit('thread/Step/Step.tsx'), code: `const load = (name) => import(name)` },
    { filename: kit('lib/cx.ts'), code: `import { version } from '../../package.json'` },
    {
      filename: '/work/apps/desktop/src/renderer/main.tsx',
      code: `import { Composer } from '../../../../packages/ui/src/composer/Composer/Composer'`,
    },
  ],
  invalid: [
    // Across the parts' areas, which take a slot instead.
    {
      filename: kit('setup/ProjectNotes/ProjectNotes.tsx'),
      code: `import { Diff } from '../../thread/Diff/Diff'`,
      errors: [beside('setup/ProjectNotes/ProjectNotes.tsx', 'thread/Diff/Diff.tsx')],
    },
    {
      filename: kit('outputs/LineComments/LineComments.tsx'),
      code: `import { type DiffLine } from '../../thread/Diff/Diff'`,
      errors: [beside('outputs/LineComments/LineComments.tsx', 'thread/Diff/Diff.tsx')],
    },
    {
      filename: kit('setup/Accounts/Accounts.tsx'),
      code: `import peek from '../../chrome/LoadMeter/LoadPeek.module.css'`,
      errors: [beside('setup/Accounts/Accounts.tsx', 'chrome/LoadMeter/LoadPeek.module.css')],
    },
    // Up: a primitive takes a part, a part a screen or the demo world, the helpers a foundation.
    {
      filename: kit('primitives/Button/Button.tsx'),
      code: `import { Thread } from '../../thread/Thread/Thread'`,
      errors: [
        {
          messageId: 'upward',
          data: { path: 'primitives/Button/Button.tsx', from: 'primitives', target: 'thread/Thread/Thread.tsx', to: 'parts' },
        },
      ],
    },
    {
      filename: kit('home/ProjectList/ProjectList.tsx'),
      code: `import { Home } from '../../screens/Home/Home'`,
      errors: [
        {
          messageId: 'upward',
          data: { path: 'home/ProjectList/ProjectList.tsx', from: 'parts', target: 'screens/Home/Home.tsx', to: 'screens' },
        },
      ],
    },
    {
      filename: kit('thread/Turn/Turn.tsx'),
      code: `import { STAGES } from '../../fixtures/coordinator'`,
      errors: [
        { messageId: 'upward', data: { path: 'thread/Turn/Turn.tsx', from: 'parts', target: 'fixtures/coordinator.ts', to: 'stories' } },
      ],
    },
    {
      filename: kit('lib/cx.ts'),
      code: `export { Icon } from '../foundations/Icon/Icon'`,
      errors: [{ messageId: 'upward', data: { path: 'lib/cx.ts', from: 'lib', target: 'foundations/Icon/Icon.tsx', to: 'foundations' } }],
    },
    // Loaded when it is used, it is loaded all the same.
    {
      filename: kit('lib/cx.ts'),
      code: `const icon = () => import('../foundations/Icon/Icon')`,
      errors: [{ messageId: 'upward', data: { path: 'lib/cx.ts', from: 'lib', target: 'foundations/Icon/Icon.tsx', to: 'foundations' } }],
    },
    // A module the table doesn't place: a new area picks its layer.
    {
      filename: kit('widgets/Gadget/Gadget.tsx'),
      code: `export const n = 1`,
      errors: [{ messageId: 'unplaced', data: { path: 'widgets/Gadget/Gadget.tsx', table: 'packages/ui/layers.js' } }],
    },
  ],
})

check(ts, 'exported-where-made', exportedWhereMade, {
  valid: [
    `export const made = 1`,
    `import { made } from './made'\nexport const more = made + 1`,
    `import { made } from './made'\nconst kept = made\nexport { kept }`,
    `const kept = 1\nexport { kept as alsoKept }`,
    `import type { Made } from './made'\nexport type Kept = Made`,
    `const kept = 1\nexport default kept`,
    `export default function made() {}`,
    // An index.ts is a package's or a folder's entry: it passes on what its modules make.
    {
      filename: '/work/packages/runtime/src/index.ts',
      code: `export { Sessions } from './sessions/sessions'\nexport * from './kit/errors/errors'`,
    },
    { filename: '/work/packages/ui/src/thread/index.tsx', code: `export * from './Step/Step'` },
  ],
  invalid: [
    { code: `export { made } from './made'`, errors: [{ messageId: 'from', data: { name: 'made', source: './made' } }] },
    { code: `export { made as again } from './made'`, errors: [{ messageId: 'from', data: { name: 'again', source: './made' } }] },
    {
      code: `export { made as 'made here' } from './made'`,
      errors: [{ messageId: 'from', data: { name: 'made here', source: './made' } }],
    },
    { code: `export type { Made } from './made'`, errors: [{ messageId: 'from', data: { name: 'Made', source: './made' } }] },
    { code: `export * from './made'`, errors: [{ messageId: 'from', data: { name: '*', source: './made' } }] },
    { code: `export * as Made from './made'`, errors: [{ messageId: 'from', data: { name: 'Made', source: './made' } }] },
    { code: `export { pictureType } from '@althar/contracts'`, errors: [{ messageId: 'from' }] },
    // A file named index that isn't one is a module like any.
    {
      filename: '/work/packages/runtime/src/read/reindex.ts',
      code: `export * from './made'`,
      errors: [{ messageId: 'from', data: { name: '*', source: './made' } }],
    },
    {
      code: `import { made, type Made } from './made'\nexport { made, type Made }`,
      errors: [
        { messageId: 'imported', data: { name: 'made', source: './made' } },
        { messageId: 'imported', data: { name: 'Made', source: './made' } },
      ],
    },
    {
      code: `import made from './made'\nexport default made`,
      errors: [{ messageId: 'imported', data: { name: 'default', source: './made' } }],
    },
  ],
})

/** How files and folders are laid out (lint/names.js, lint/structure.js), over tables of their own, from a repository at /work. */
const { tableOf } = (await import(new URL('../../../lint/tables.js', import.meta.url).href)) as {
  tableOf: (table: object) => object
}
const { namesRule } = (await import(new URL('../../../lint/names.js', import.meta.url).href)) as {
  namesRule: (options: object) => Parameters<RuleTester['run']>[1]
}
const { structureRule } = (await import(new URL('../../../lint/structure.js', import.meta.url).href)) as {
  structureRule: (options: object) => Parameters<RuleTester['run']>[1]
}

const WHY = 'one file per area of the API, as the contract has them'
const TABLES = [
  tableOf({
    root: 'packages/kit/src',
    file: 'packages/kit/structure.js',
    entries: [{ path: 'index.ts', purpose: 'What the package exports' }],
    folders: [
      { path: 'parts', purpose: 'Its parts, a folder each' },
      { path: 'api', purpose: 'Its calls, a module for each area', cap: 30, why: WHY },
      { path: 'loose', purpose: 'A folder given a cap without why', cap: 40 },
      { path: 'misc', purpose: '' },
    ],
  }),
  // An exempt table need say nothing else.
  tableOf({ root: 'packages/old/src', file: 'packages/old/structure.js', exempt: true }),
  tableOf({ root: 'packages/flat/src', file: 'packages/flat/structure.js', entries: [{ path: 'index.ts', purpose: 'Everything' }] }),
  // A layers table, by folder, as the runtime's will be once it is moved.
  tableOf({
    root: 'packages/runtime/src',
    file: 'packages/runtime/layers.js',
    layers: [
      { name: 'api', modules: ['index.ts', 'host.ts', { path: 'api/**', cap: 30, why: WHY }] },
      { name: 'workflow', modules: ['workflow/**'] },
      { name: 'agents · policy', areas: { agents: ['agents/**'], policy: ['policy/**'] } },
      { name: 'kit', modules: ['kit/clock.ts'] },
    ],
    exceptions: [],
  }),
]

/** How many source files each folder holds of its own, as the rule would count them on the disk. */
const FILES: Record<string, number> = {
  '/work/packages/kit/src': 2,
  '/work/packages/kit/src/parts': 12,
  '/work/packages/kit/src/parts/big': 21,
  '/work/packages/kit/src/api': 25,
  '/work/packages/kit/src/loose': 25,
  '/work/packages/runtime/src/api': 31,
  '/work/packages/runtime/src/workflow/runs': 20,
  '/work/packages/flat/src': 21,
}
const structure = structureRule({ root: '/work', tables: TABLES, count: (folder: string) => FILES[folder] ?? 0 })
/** The folders that hold a component's file, named after one or a family, as the disk holds them. */
const COMPONENTS = new Set(['/work/packages/kit/src/parts/TaskCard', '/work/packages/kit/src/parts/ClearChat'])
const fileNames = namesRule({ root: '/work', tables: TABLES, holdsComponent: (folder: string) => COMPONENTS.has(folder) })

/** A file of the repository at /work, by its path from the root. */
const at = (path: string) => `/work/${path}`

check(ts, 'structure', structure, {
  valid: [
    // An entry at the root, and code in the folders the table names, a folder inside one of them too.
    { filename: at('packages/kit/src/index.ts'), code: 'export {}' },
    { filename: at('packages/kit/src/parts/Button.tsx'), code: 'export {}' },
    { filename: at('packages/kit/src/parts/deep/thing.ts'), code: 'export {}' },
    // A test or a story beside an entry, which counts for nothing.
    { filename: at('packages/kit/src/index.test.ts'), code: 'export {}' },
    { filename: at('packages/kit/src/parts/big/Big.stories.tsx'), code: 'export {}' },
    // A folder within the cap its table gives it, with why.
    { filename: at('packages/kit/src/api/sessions.ts'), code: 'export {}' },
    // A layers table by folder: its entries, its layers' and areas' folders, and the folder of a module it names.
    { filename: at('packages/runtime/src/host.ts'), code: 'export {}' },
    { filename: at('packages/runtime/src/workflow/runs/runs.ts'), code: 'export {}' },
    { filename: at('packages/runtime/src/agents/accounts.ts'), code: 'export {}' },
    { filename: at('packages/runtime/src/kit/clock.ts'), code: 'export {}' },
    // An exempt package, a package's tests, a file of no package, and one outside the repository.
    { filename: at('packages/old/src/Flat-File.ts'), code: 'export {}' },
    { filename: at('packages/kit/tests/parts.test.ts'), code: 'export {}' },
    { filename: at('scripts/structure/move.ts'), code: 'export {}' },
    { filename: '/elsewhere/packages/fresh/src/index.ts', code: 'export {}' },
  ],
  invalid: [
    {
      filename: at('packages/kit/src/helpers.ts'),
      code: 'export {}',
      errors: [{ messageId: 'entry', data: { path: 'helpers.ts', root: 'packages/kit/src', table: 'packages/kit/structure.js' } }],
    },
    {
      filename: at('packages/kit/src/widgets/Gadget.tsx'),
      code: 'export {}',
      errors: [{ messageId: 'unnamed', data: { path: 'widgets/Gadget.tsx', folder: 'widgets', table: 'packages/kit/structure.js' } }],
    },
    {
      filename: at('packages/kit/src/parts/big/one.ts'),
      code: 'export {}',
      errors: [
        { messageId: 'crowded', data: { folder: 'packages/kit/src/parts/big', count: 21, cap: 20, table: 'packages/kit/structure.js' } },
      ],
    },
    // A cap without why is no cap.
    {
      filename: at('packages/kit/src/loose/one.ts'),
      code: 'export {}',
      errors: [
        { messageId: 'crowded', data: { folder: 'packages/kit/src/loose', count: 25, cap: 20, table: 'packages/kit/structure.js' } },
      ],
    },
    {
      filename: at('packages/kit/structure.js'),
      code: 'export const structure = {}',
      errors: [
        { messageId: 'unexplained', data: { table: 'packages/kit/structure.js', folder: 'loose', cap: 40, default: 20 } },
        { messageId: 'unsaid', data: { table: 'packages/kit/structure.js', path: 'misc' } },
      ],
    },
    {
      filename: at('packages/runtime/src/api/workspace.ts'),
      code: 'export {}',
      errors: [
        { messageId: 'crowded', data: { folder: 'packages/runtime/src/api', count: 31, cap: 30, table: 'packages/runtime/layers.js' } },
      ],
    },
    // A root of entries alone is crowded past twenty too.
    {
      filename: at('packages/flat/src/index.ts'),
      code: 'export {}',
      errors: [{ messageId: 'crowded', data: { folder: 'packages/flat/src', count: 21, cap: 20, table: 'packages/flat/structure.js' } }],
    },
    {
      filename: at('packages/runtime/src/Sessions.ts'),
      code: 'export {}',
      errors: [{ messageId: 'entry', data: { path: 'Sessions.ts', root: 'packages/runtime/src', table: 'packages/runtime/layers.js' } }],
    },
    {
      filename: at('packages/runtime/src/sessions/sessions.ts'),
      code: 'export {}',
      errors: [{ messageId: 'unnamed', data: { path: 'sessions/sessions.ts', folder: 'sessions', table: 'packages/runtime/layers.js' } }],
    },
    // A package with src/ and no table.
    { filename: at('apps/fresh/src/main.ts'), code: 'export {}', errors: [{ messageId: 'untabled', data: { package: 'apps/fresh' } }] },
  ],
})

check(tsx, 'file-names', fileNames, {
  valid: [
    // camelCase, and a component's file after it in PascalCase: a function, an arrow, memo and forwardRef of one, a class.
    { filename: at('packages/kit/src/parts/sessionTurns.ts'), code: 'export const turns = 1' },
    {
      filename: at('packages/kit/src/parts/TaskCard.tsx'),
      code: 'export interface TaskCardProps {}\nexport const cardWidth = 2\nexport function TaskCard() { return <div /> }',
    },
    { filename: at('packages/kit/src/parts/Board.tsx'), code: 'export const Board = memo(function Board() { return <div /> })' },
    { filename: at('packages/kit/src/parts/Field.tsx'), code: 'export const Field = forwardRef((props, ref) => <input ref={ref} />)' },
    {
      filename: at('packages/kit/src/parts/Lanes.tsx'),
      code: 'const Lanes = ({ lanes }) => <>{lanes.map((lane) => <p>{lane}</p>)}</>\nexport default Lanes',
    },
    {
      filename: at('packages/kit/src/parts/Panel.tsx'),
      code: 'export class Panel extends React.Component { render() { return <div /> } }',
    },
    // A .tsx whose main export isn't a component, though it holds some JSX.
    {
      filename: at('packages/kit/src/parts/columns.tsx'),
      code: 'export const columns = [{ render: () => <div /> }]\nexport const Cell = () => <td />',
    },
    {
      filename: at('packages/kit/src/parts/useBoard.tsx'),
      code: 'export const useBoard = () => { const lanes = [<p />]; return <div>{lanes}</div> }',
    },
    // A camelCase function that returns JSX renders a part; it isn't a component.
    { filename: at('packages/kit/src/parts/noteLinks.tsx'), code: 'export const linkedWords = (text) => <span>{text}</span>' },
    // Exported by name, past a type's; one with no name that returns JSX where it shows anything; and one cast as a type.
    {
      filename: at('packages/kit/src/parts/Rows.tsx'),
      code: 'type RowsProps = {}\nconst Rows = () => <div />\nexport { type RowsProps, Rows }',
    },
    {
      filename: at('packages/kit/src/parts/Shown.tsx'),
      code: 'export default function ({ shown }) { if (!shown) return; return [<p key="a" />] }',
    },
    { filename: at('packages/kit/src/parts/View.tsx'), code: 'const View = () => <div />\nexport default View as ComponentType' },
    { filename: at('packages/kit/src/parts/Grid.tsx'), code: 'export const Grid = (() => <div />) satisfies FC' },
    // JSX made in a function of its own isn't what a function returns, and a component passed on is its own file's to name.
    { filename: at('packages/kit/src/parts/render.tsx'), code: 'export default function () { const row = () => <p />; return null }' },
    { filename: at('packages/kit/src/parts/cards.tsx'), code: "import { Card } from './Card'\nexport { Card }" },
    // A component that returns what its children make, and one after the words it shows.
    { filename: at('packages/kit/src/parts/Now.tsx'), code: 'export function Now({ children }) { return children(1) }' },
    {
      filename: at('packages/kit/src/parts/Pending.tsx'),
      code: "export const pendingText = { waiting: 'Waiting' }\nexport function ThreadPending() { return <div /> }",
    },
    // A component named as the file is, before a value whose name differs from it in case alone.
    {
      filename: at('packages/kit/src/parts/Typing.tsx'),
      code: 'export const typing = (text) => text.length\nexport function Typing() { return <div /> }',
    },
    // Named after what they cover, or the tool's own way.
    { filename: at('packages/kit/tests/TaskCard.test.tsx'), code: 'export {}' },
    { filename: at('packages/kit/tests/stories.thread.test.tsx'), code: 'export {}' },
    { filename: at('packages/kit/src/parts/TaskCard.stories.tsx'), code: 'export default {}' },
    { filename: at('packages/kit/vite.node.config.ts'), code: 'export default {}' },
    { filename: at('packages/kit/src/parts/rank.worker.ts'), code: 'export {}' },
    { filename: at('packages/kit/tests/fixtures/once.fixture.ts'), code: 'export {}' },
    { filename: at('packages/kit/src/vite-env.d.ts'), code: 'export {}' },
    // A migration, generated code, and a tool's own folders.
    { filename: at('packages/kit/src/migrations/0111_goal_setters.ts'), code: 'export {}' },
    { filename: at('packages/kit/src/migrations/0001_initial/columns.ts'), code: 'export {}' },
    { filename: at('packages/kit/src/gen/althar/worker/v1/control_pb.ts'), code: 'export {}' },
    { filename: at('packages/kit/.storybook/main.ts'), code: 'export {}' },
    { filename: at('packages/kit/tests/__snapshots__/board.ts'), code: 'export {}' },
    // A folder named after the component it holds keeps its name, for that file and the rest.
    { filename: at('packages/kit/src/parts/TaskCard/TaskCard.tsx'), code: 'export function TaskCard() { return <div /> }' },
    { filename: at('packages/kit/src/parts/TaskCard/cardWords.ts'), code: 'export const words = 1' },
    // One named after the family of components it holds, and a test's folder that mirrors either.
    { filename: at('packages/kit/src/parts/ClearChat/clearing.ts'), code: 'export const clearing = 1' },
    { filename: at('packages/kit/tests/parts/TaskCard/TaskCard.test.tsx'), code: 'export {}' },
    { filename: at('packages/kit/tests/parts/ClearChat/clearing.test.ts'), code: 'export {}' },
    // An exempt package, a file of no package, and one outside the repository.
    { filename: at('packages/old/src/Bad-Name/Sessions.ts'), code: 'export {}' },
    { filename: at('scripts/structure/move.ts'), code: 'export {}' },
    { filename: '/elsewhere/tools/checkNames.ts', code: 'export {}' },
  ],
  invalid: [
    {
      filename: at('packages/kit/src/Sessions.ts'),
      code: 'export const Sessions = 1',
      errors: [{ messageId: 'camel', data: { name: 'Sessions.ts', suggested: 'sessions.ts' } }],
    },
    {
      filename: at('packages/kit/scripts/check-source-size.ts'),
      code: 'export {}',
      errors: [{ messageId: 'camel', data: { name: 'check-source-size.ts', suggested: 'checkSourceSize.ts' } }],
    },
    {
      filename: at('packages/kit/src/parts/taskCard.tsx'),
      code: 'export function TaskCard() { return <div /> }',
      errors: [{ messageId: 'component', data: { name: 'taskCard.tsx', main: 'TaskCard', suggested: 'TaskCard.tsx' } }],
    },
    {
      filename: at('packages/kit/src/parts/inner.tsx'),
      code: 'const Inner = () => <div />\nexport default memo(Inner)',
      errors: [{ messageId: 'component', data: { name: 'inner.tsx', main: 'its default export', suggested: 'Inner.tsx' } }],
    },
    {
      filename: at('packages/kit/src/parts/lanes.tsx'),
      code: 'const Lanes = () => <div />\nexport { Lanes as default }',
      errors: [{ messageId: 'component', data: { name: 'lanes.tsx', main: 'its default export', suggested: 'Lanes.tsx' } }],
    },
    {
      filename: at('packages/kit/src/parts/shown.tsx'),
      code: 'export default memo(({ shown }) => (shown ? <div /> : null))',
      errors: [{ messageId: 'component', data: { name: 'shown.tsx', main: 'its default export', suggested: 'Shown.tsx' } }],
    },
    // A class that isn't React's is no component.
    {
      filename: at('packages/kit/src/parts/Store.tsx'),
      code: 'export class Store {}',
      errors: [{ messageId: 'notComponent', data: { name: 'Store.tsx', main: 'Store', suggested: 'store.tsx' } }],
    },
    // Named after its first component, where none is named as the file.
    {
      filename: at('packages/kit/src/parts/services.tsx'),
      code: 'export const keys = 1\nexport const ServicesProvider = ({ children }) => <Services.Provider>{children}</Services.Provider>',
      errors: [{ messageId: 'component', data: { name: 'services.tsx', main: 'ServicesProvider', suggested: 'ServicesProvider.tsx' } }],
    },
    {
      filename: at('packages/kit/src/parts/Columns.tsx'),
      code: 'export const columns = [{ render: () => <div /> }]',
      errors: [{ messageId: 'notComponent', data: { name: 'Columns.tsx', main: 'columns', suggested: 'columns.tsx' } }],
    },
    {
      filename: at('packages/kit/src/entry-server.tsx'),
      code: 'export const render = (url) => url',
      errors: [{ messageId: 'camel', data: { name: 'entry-server.tsx', suggested: 'entryServer.tsx' } }],
    },
    {
      filename: at('packages/kit/e2e/terminal-bar.spec.ts'),
      code: 'export {}',
      errors: [{ messageId: 'role', data: { name: 'terminal-bar.spec.ts', suggested: 'terminalBar.spec.ts' } }],
    },
    {
      filename: at('packages/kit/src/parts/TaskCard.thread-view.stories.tsx'),
      code: 'export default {}',
      errors: [{ messageId: 'role', data: { name: 'TaskCard.thread-view.stories.tsx', suggested: 'TaskCard.threadView.stories.tsx' } }],
    },
    // Folders in PascalCase with no component of their names.
    {
      filename: at('packages/kit/src/parts/Chips/chipWords.ts'),
      code: 'export const words = 1',
      errors: [{ messageId: 'folder', data: { folder: 'Chips', path: 'packages/kit/src/parts/Chips/chipWords.ts', suggested: 'chips' } }],
    },
    // A test's folder in PascalCase that mirrors no component's folder.
    {
      filename: at('packages/kit/tests/parts/Chips/chips.test.ts'),
      code: 'export {}',
      errors: [
        { messageId: 'folder', data: { folder: 'Chips', path: 'packages/kit/tests/parts/Chips/chips.test.ts', suggested: 'chips' } },
      ],
    },
    // A migration's folder's name, but not in a migrations folder.
    {
      filename: at('packages/kit/src/0001_initial/columns.ts'),
      code: 'export {}',
      errors: [
        {
          messageId: 'folder',
          data: { folder: '0001_initial', path: 'packages/kit/src/0001_initial/columns.ts', suggested: '0001Initial' },
        },
      ],
    },
    {
      filename: at('packages/kit/src/Thread/Shell/index.ts'),
      code: 'export {}',
      errors: [
        { messageId: 'folder', data: { folder: 'Thread', path: 'packages/kit/src/Thread/Shell/index.ts', suggested: 'thread' } },
        { messageId: 'folder', data: { folder: 'Shell', path: 'packages/kit/src/Thread/Shell/index.ts', suggested: 'shell' } },
      ],
    },
  ],
})

/** The two rules as lint runs them: over the repository's own tables, counting and finding files on its disk. */
const repositoryStructure = await rule('structure.js', 'structure')
const repositoryNames = await rule('names.js', 'fileNames')

/** A file of this repository, by its path from the root. */
const here = (path: string) => join(import.meta.dirname, '../../..', path)

check(ts, 'structure, on the disk', repositoryStructure, {
  valid: [
    // A folder that holds what it does on the disk, and one not made yet.
    { filename: here('packages/testing/src/ci/select.ts'), code: 'export {}' },
    { filename: here('packages/testing/src/ci/later/plan.ts'), code: 'export {}' },
  ],
  invalid: [
    {
      filename: here('packages/testing/src/later/plan.ts'),
      code: 'export {}',
      errors: [{ messageId: 'unnamed', data: { path: 'later/plan.ts', folder: 'later', table: 'packages/testing/structure.js' } }],
    },
  ],
})

check(tsx, 'file-names, on the disk', repositoryNames, {
  valid: [
    // A component's folder, after the component the disk has in it, and a test's folder that mirrors it.
    { filename: here('packages/ui/src/thread/Step/Step.tsx'), code: 'export function Step() { return <div /> }' },
    { filename: here('packages/ui/tests/thread/Step/Step.test.tsx'), code: 'export {}' },
  ],
  invalid: [
    // One in PascalCase with no component of its name there.
    {
      filename: here('packages/ui/src/thread/Steps/steps.ts'),
      code: 'export {}',
      errors: [{ messageId: 'folder', data: { folder: 'Steps', path: 'packages/ui/src/thread/Steps/steps.ts', suggested: 'steps' } }],
    },
  ],
})

const macs = (found: string) => [{ messageId: 'mac', data: { found } }]

check(tsx, 'mac-only', macOnly, {
  valid: [
    // This computer by its own name, and its keys as it draws them.
    `const more = (computer) => \`with all of \${computer} and the network\``,
    `const view = <Kbd>{modKey('J')}</Kbd>`,
    // What only a Mac reads, said so: under its name, or past a test that the system is one.
    `const words = { mac: 'Show in Finder', windows: 'Show in File Explorer' }`,
    `const keys = { darwin: '⌘K' }`,
    `const label = platform === 'darwin' ? 'Show in Finder' : files`,
    `const label = platform !== 'darwin' ? files : 'Show in Finder'`,
    `const label = !isMac ? files : '⌘K'`,
    `const off = platform === 'darwin' && 'Turn it on in System Settings.'`,
    `if (process.platform === 'darwin') say('Open it from Spotlight.')`,
    // A platform's name, on its own or beside the others, and a word that is code's own.
    `const name = 'macOS'`,
    `const runsOn = 'Runs on macOS, Windows and Linux.'`,
    `app.commandLine.appendSwitch('use-mock-keychain')`,
    `const path = '/System/Library/CoreServices/Finder.app'`,
    `const span = 'Finder.index'`,
    `import { Dock } from './Dock'`,
    `type Backend = 'keychain'`,
    // An exception that says why, which the linter itself then honours.
    `// oxlint-disable-next-line althar/mac-only -- only a Mac offers it\nconst title = ''`,
  ],
  invalid: [
    { code: `const group = 'This Mac'`, errors: macs('Mac') },
    { code: `const more = \`\${n} commits this Mac doesn’t have\``, errors: macs('Mac') },
    { code: `const view = <p>Kept in the keychain.</p>`, errors: macs('keychain') },
    { code: `const view = <Aside searchKbd="⌘J" />`, errors: macs('⌘') },
    { code: `const hint = '⇧1'`, errors: macs('⇧') },
    { code: `const send = '↵'`, errors: macs('↵') },
    { code: `const show = 'Show in Finder'`, errors: macs('Finder') },
    { code: `const note = 'How Althar shows in the Dock.'`, errors: macs('Dock') },
    { code: `const note = 'Turn it on in System Settings.'`, errors: macs('System Settings') },
    { code: `const note = 'Click the mark in the menu bar.'`, errors: macs('menu bar') },
    { code: `const note = 'The sign-in is in the macOS keychain.'`, errors: macs('macOS') },
    // The other side of a test is every other system's.
    { code: `const label = platform === 'darwin' ? files : 'Show in Finder'`, errors: macs('Finder') },
    { code: `const words = { windows: 'Show in Finder' }`, errors: macs('Finder') },
    // An exception that doesn't say why, however it is spelled.
    { code: `// oxlint-disable-next-line althar/mac-only\nconst a = 1`, errors: [{ messageId: 'why' }] },
    { code: `// eslint-disable-next-line althar/mac-only\nconst a = 1`, errors: [{ messageId: 'why' }] },
    { code: `const a = 1 // eslint-disable-line althar/mac-only`, errors: [{ messageId: 'why' }] },
    { code: `/* oxlint-disable althar/mac-only */\nconst a = 1`, errors: [{ messageId: 'why' }] },
  ],
})
