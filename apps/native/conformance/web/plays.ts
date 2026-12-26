/*
 * A play's script (crates/gallery/data/plays, whose README says the format), run in a page of the kit's Storybook
 * through Playwright: the web side of what the native gallery's driver does, so a play is one case run on both
 * (docs/plans/native.md, C1). capture.ts runs it with --plays on a story opened with Storybook's own play left out,
 * and playsAgree.ts holds the capture that leaves to the one Storybook's own play leaves.
 *
 * An element is found in the page by Testing Library itself, as the play found it (storybook/test's own queries,
 * which the preview keeps on the window), and kept there under the name a `find` step gives it. What a step does is
 * done one of two ways (`Input`): `real`, as a person would, through Playwright's mouse and keyboard (trusted events,
 * the pointer moved, the key pressed), which is what the native driver does too; or `testing-library`, through
 * storybook/test's own user-event, as the play itself did, the whole script run in the page (runSteps) so that it
 * steps on the page's clock as the play did: the motion capture runs it so, on its clock. A check is made with storybook/test's `expect`, so it
 * holds exactly where the play's held. A step that fails stops the script with what failed, as a play's throw does.
 */

import { existsSync, readFileSync, readdirSync } from 'node:fs'
import { join, resolve } from 'node:path'

import type { ElementHandle, Page } from 'playwright'

/** One step of a script: an object with one of `find`, `do`, `assert`, `let`, `expect`, `loop`, `called`, `waitFor`, `step`, `if`, `fail`. */
export type Step = { readonly [key: string]: unknown }

/** How a script's actions are made: as a person would (`real`) or as the play did (`testing-library`). */
export type Input = 'real' | 'testing-library'
export const inputs: readonly Input[] = ['real', 'testing-library']

/**
 * The script a story's motion is played again from: its own, where its play threw on the motion clock and wasn't
 * run from a script. No time passes between a play's steps there, so a check of what is still fading in fails where
 * it would hold a moment later, and the play stops short of what it does; a script gives each check a while.
 */
export const replayFor = (script: readonly Step[] | undefined, threw: string | null, own: () => readonly Step[] | undefined) =>
  !script && threw !== null ? own() : undefined

const data = resolve(import.meta.dir, '../../crates/gallery/data/plays')

interface Written {
  readonly unported?: number
  readonly steps: readonly Step[]
}

let scripts: ReadonlyMap<string, readonly Step[]> | undefined

/** Every script with every step said, by story id (`bun run plays` writes them). */
export const allScripts = (): ReadonlyMap<string, readonly Step[]> => {
  if (scripts) return scripts
  const found = new Map<string, readonly Step[]>()
  if (existsSync(data))
    for (const file of readdirSync(data).filter((name) => name.endsWith('.json'))) {
      const { plays } = JSON.parse(readFileSync(join(data, file), 'utf8')) as { plays: Record<string, Written> }
      for (const [id, play] of Object.entries(plays)) if (!play.unported) found.set(id, play.steps)
    }
  scripts = found
  return found
}

/** A story's script, or undefined where its play has steps the translator couldn't say (its own play runs then). */
export const scriptOf = (story: string) => allScripts().get(story)

/** A story's address with Storybook's own play left out: an embedded story isn't played (the preview's shouldAutoplay). */
export const withoutPlay = (url: string) => `${url}&embed=true`

/**
 * An init script for a page that runs scripts. The preview's afterEach puts focus down once a story has drawn
 * (.storybook/preview.tsx), which Storybook does after its own play; a story drawn without it reaches afterEach before
 * its script has run, and would lose the focus the play started from (a field that takes it as it opens). So that blur
 * is held over until the script has played (afterPlay does it then).
 */
export const holdFocusForScript = () => {
  if (new URLSearchParams(location.search).get('embed') !== 'true') return
  // Said for the motion capture's clock (motionInPage.ts), whose play is then the script, done once it has played.
  ;(window as unknown as { __playsScripted: boolean }).__playsScripted = true
  const blur = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'blur')!.value as (this: HTMLElement) => void
  HTMLElement.prototype.blur = function (this: HTMLElement) {
    const page = window as unknown as { __STORYBOOK_PREVIEW__?: { currentRender?: { phase?: string } }; __played?: boolean }
    if (!page.__played && page.__STORYBOOK_PREVIEW__?.currentRender?.phase === 'afterEach') return
    blur.call(this)
  }
}

/* ---- In the page ------------------------------------------------------------------------------------------------- */

/** What a target is, as the page reads it (crates/gallery/data/README.md, "Plays"). */
interface Target {
  readonly ref?: string
  readonly index?: number
  readonly closest?: string | { readonly selector: string }
  readonly walk?: 'parent' | 'previous' | 'next' | 'children'
  readonly selector?: string
  readonly of?: Target
  readonly in?: 'document' | Target
  readonly all?: true
  readonly wait?: true | number
  readonly focused?: true
  readonly root?: true
  readonly body?: true
  /** What an expression of the play's comes to (the README's "Expressions"). */
  readonly js?: Expr
  /** One already worked out, in a target an expression holds. */
  readonly found?: Found
  readonly [key: string]: unknown
}
type Found = Element | Element[] | null
/** An expression of the play's, as `bun run plays` writes one. */
type Expr = { readonly [key: string]: unknown }

/*
 * Installed in the page once the story has drawn: finding by Testing Library's queries (storybook/test's, kept on the
 * window as __STORYBOOK_MODULE_TEST__), the elements kept by name, the checks by storybook/test's expect, and what's
 * done in the page itself (a DOM event fired, a scroll, a caret). Self-contained, as page.evaluate needs it.
 */
const install = (story: string) => {
  type Query = (container: Element, matcher: unknown, options?: object) => Found
  const page = window as unknown as Record<string, unknown> & { __plays?: unknown }
  const t = page.__STORYBOOK_MODULE_TEST__ as Record<string, unknown> & {
    expect: (value: unknown) => Record<string, (...args: unknown[]) => unknown> & { not: Record<string, (...args: unknown[]) => unknown> }
    fireEvent: Record<string, (element: Element, init?: object) => boolean>
    uninstrumentedUserEvent: Record<string, (...args: unknown[]) => Promise<void>>
  }
  const expectAny = t.expect as unknown as Record<string, (...args: unknown[]) => unknown>
  const waitFor = t.waitFor as unknown as <T>(callback: () => T | Promise<T>, options: { timeout: number; interval: number }) => Promise<T>
  const root = document.getElementById('storybook-root') as Element
  const refs = new Map<string, Found>()
  const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms))
  /** A task of the page's, after those that wait already. */
  const task = () =>
    new Promise<void>((done) => {
      const channel = new MessageChannel()
      channel.port1.addEventListener('message', () => {
        channel.port1.close()
        done()
      })
      channel.port1.start()
      channel.port2.postMessage(null)
    })
  /** What waits its turn has had it, with no time passed: React draws what a drag over the page changes in tasks of its own. */
  const turn = async () => {
    await task()
    await task()
  }

  const matcherOf = (text: unknown) =>
    typeof text === 'string' ? text : new RegExp((text as { regexp: string }).regexp, (text as { flags?: string }).flags ?? '')
  const ROLE_OPTIONS = ['selected', 'checked', 'pressed', 'expanded', 'current', 'busy', 'level', 'hidden']
  const BY: [string, string][] = [
    ['role', 'Role'],
    ['text', 'Text'],
    ['label', 'LabelText'],
    ['placeholder', 'PlaceholderText'],
    ['testId', 'TestId'],
    ['title', 'Title'],
    ['displayValue', 'DisplayValue'],
    ['altText', 'AltText'],
  ]
  const queryOf = (target: Target): [string, unknown, Record<string, unknown>] => {
    const [key, by] = BY.find(([one]) => target[one] !== undefined) ?? ['', '']
    if (!key) throw new Error(`a target that says nothing of how it's found: ${JSON.stringify(target)}`)
    const options: Record<string, unknown> = {}
    if (key === 'role') {
      if (target.name !== undefined) options.name = matcherOf(target.name)
      if (target.description !== undefined) options.description = matcherOf(target.description)
      for (const option of ROLE_OPTIONS) if (target[option] !== undefined) options[option] = target[option]
      return [by, target.role, options]
    }
    if (target.exact === false) options.exact = false
    if (key === 'text' && typeof target.matching === 'string') options.selector = target.matching
    if (key === 'text' && typeof target.ignore === 'string') options.ignore = target.ignore
    return [by, matcherOf(target[key]), options]
  }
  const query = (name: string) => t[name] as Query
  const atIndex = <T>(list: readonly T[], index: number) => list[index < 0 ? list.length + index : index]

  // An element's role, where `closest` asks for one: its own, or the one its tag has.
  const IMPLICIT: Record<string, string> = {
    LI: 'listitem',
    P: 'paragraph',
    ARTICLE: 'article',
    BUTTON: 'button',
    UL: 'list',
    OL: 'list',
    NAV: 'navigation',
    DIALOG: 'dialog',
    TABLE: 'table',
    TR: 'row',
    CODE: 'code',
    BLOCKQUOTE: 'blockquote',
    STRONG: 'strong',
    EM: 'emphasis',
    DEL: 'deletion',
    INS: 'insertion',
  }
  const roleOf = (element: Element) => element.getAttribute('role')?.split(' ')[0] ?? IMPLICIT[element.tagName] ?? ''

  /** What a target finds now: getBy's one (which throws on none or several), queryBy's one or null, or all of them. */
  const findNow = (target: Target, optional = false): Found => {
    if (target.ref !== undefined) {
      const kept = refs.get(target.ref)
      if (kept === undefined) throw new Error(`nothing was kept as ${target.ref}`)
      if (target.index === undefined) return kept
      if (!Array.isArray(kept)) throw new Error(`${target.ref} isn't a list`)
      return atIndex(kept, Number(target.index)) ?? (optional ? null : fail(`${target.ref} has no item ${target.index}`))
    }
    if (target.found !== undefined) return target.found
    if (target.js !== undefined) {
      const found = work(target.js, TOP)
      const all =
        Array.isArray(found) || found instanceof NodeList || found instanceof HTMLCollection ? ([...found] as Element[]) : undefined
      if (target.all) return all ?? fail("what it comes to isn't a list")
      if (all) return fail('what it comes to is a list, not one element')
      return (found as Element | null | undefined) ?? (optional ? null : fail("it isn't there"))
    }
    if (target.focused) return document.activeElement
    if (target.root) return root
    if (target.body) return document.body
    // Where a walk starts. Where it may find nothing (`kept[0]?.closest(…)`), one kept before that isn't there starts none.
    const startOf = (of: Target): Element | null => {
      if (optional && of.ref !== undefined) {
        const kept = findNow(of, true)
        if (kept === null || kept === undefined) return null
      }
      return findOne(of)
    }
    if (target.closest !== undefined) {
      const from = startOf(target.of as Target)
      if (!from) return null
      if (typeof target.closest !== 'string')
        return from.closest(target.closest.selector) ?? (optional ? null : fail(`nothing holding it matches ${target.closest.selector}`))
      for (let at: Element | null = from; at; at = at.parentElement) if (roleOf(at) === target.closest) return at
      return optional ? null : fail(`nothing holding it is a ${target.closest}`)
    }
    // A step through the document from an element, as the play took it.
    if (target.walk !== undefined) {
      const from = startOf(target.of as Target)
      if (!from) return null
      if (target.walk === 'children') {
        const children = [...from.children]
        if (target.index === undefined) return target.all ? children : (children[0] ?? null)
        return atIndex(children, Number(target.index)) ?? (optional ? null : fail(`no child ${target.index} of ${children.length}`))
      }
      const next = { parent: from.parentElement, previous: from.previousElementSibling, next: from.nextElementSibling }[target.walk]
      return next ?? (optional || target.walk !== 'parent' ? null : fail('it has no parent'))
    }
    const scope = target.in === 'document' ? document.body : target.in ? findOne(target.in as Target) : root
    // The play's own querySelector(All), of the selector it said.
    if (target.selector !== undefined) {
      const all = [...scope.querySelectorAll(target.selector)]
      if (!target.all) return all[0] ?? null
      if (target.index === undefined) return all
      return (
        atIndex(all, Number(target.index)) ??
        (optional ? null : fail(`no item ${target.index} of ${all.length} matching ${target.selector}`))
      )
    }
    const [by, matcher, options] = queryOf(target)
    if (target.all) {
      const all = query(`queryAllBy${by}`)(scope, matcher, options) as Element[]
      if (target.index === undefined) return all
      return atIndex(all, Number(target.index)) ?? (optional ? null : fail(`no item ${target.index} of ${all.length} found by ${by}`))
    }
    return query(`${optional ? 'query' : 'get'}By${by}`)(scope, matcher, options)
  }
  const fail = (why: string): never => {
    throw new Error(why)
  }
  const findOne = (target: Target): Element => {
    const found = findNow(target)
    if (!found || Array.isArray(found)) throw new Error(`not one element: ${JSON.stringify(target)}`)
    return found
  }
  /**
   * What a target finds, waiting as findBy… waits where it says to (1000 ms, or its own). One the script needs there
   * (anything but queryBy's) is given that long too: real input arrives at its own pace, and the native driver's will.
   */
  // How long an element a step needs is looked for beyond what its query waits: none inside a waitFor, which retries.
  let patience = 1000
  const find = async (target: Target, optional = false): Promise<Found> => {
    const wait = Math.max(target.wait === true ? 1000 : typeof target.wait === 'number' ? target.wait : 0, optional ? 0 : patience)
    if (wait === 0) return findNow(target, optional)
    // Testing Library's own waitFor, as findBy… waits: looked for again on every change to the page and every 50 ms.
    try {
      return (await waitFor(
        () => {
          const found = findNow(target)
          if (Array.isArray(found) ? found.length === 0 : found === null) throw new Error('not there yet')
          return found
        },
        { timeout: wait, interval: 50 },
      )) as Found
    } catch {
      return findNow(target, optional)
    }
  }
  const one = async (target: Target) => {
    const found = await find(target)
    if (!found || Array.isArray(found)) throw new Error(`not one element: ${JSON.stringify(target)}`)
    return found
  }
  const many = async (target: Target) => {
    const found = await find(target)
    if (!Array.isArray(found)) throw new Error(`not a list: ${JSON.stringify(target)}`)
    return found
  }

  /** A value of the script, made what the play compared with: expect's asymmetric matchers, a RegExp, a Date, a File. */
  const valueOf = (value: unknown): unknown => {
    if (Array.isArray(value)) return value.map(valueOf)
    if (value === null || typeof value !== 'object') return value
    const object = value as Record<string, unknown>
    const [first] = Object.keys(object)
    if (first?.startsWith('$')) {
      const said = object[first]
      const text = (one: unknown) => (typeof one === 'string' ? one : JSON.stringify(one))
      switch (first) {
        case '$anything':
          return expectAny.anything!()
        case '$any':
          return expectAny.any!((globalThis as Record<string, unknown>)[text(said)])
        case '$objectContaining':
        case '$arrayContaining':
          return expectAny[first.slice(1)]!(valueOf(said))
        case '$stringContaining':
          return expectAny.stringContaining!(said)
        case '$stringMatching':
          return expectAny.stringMatching!(matcherOf(said))
        case '$undefined':
          return undefined
        case '$number':
          return Number(said)
        case '$regexp':
          return new RegExp(text(said), text(object.flags ?? ''))
        case '$date':
          return said === null ? new Date(Number.NaN) : new Date(text(said))
        case '$fn':
          return expectAny.any!(Function)
        case '$file':
          return new File([new Uint8Array(Number(object.size ?? 0))], text(said), { type: text(object.type ?? '') })
        case '$set':
          return new Set(valueOf(said) as unknown[])
        case '$map':
          return new Map(valueOf(said) as [unknown, unknown][])
        case '$object':
          return valueOf(said)
        default:
          return value
      }
    }
    return Object.fromEntries(Object.entries(object).map(([key, item]) => [key, valueOf(item)]))
  }

  const currentArgs = () => {
    const preview = page.__STORYBOOK_PREVIEW__ as { storyStoreValue: { args: { get: (id: string) => Record<string, unknown> } } }
    return preview.storyStoreValue.args.get(story)
  }
  const spyAt = (path: string) =>
    path.split('.').reduce<unknown>((at, key) => (at as Record<string, unknown> | undefined)?.[key], currentArgs())

  /**
   * A measure's number now: a number itself, a box's edge or size (`{ box, of }`, or of a box kept, `{ box, measured }`),
   * an element's scroll, client or offset size (`{ scroll: 'width', of }`), one kept (`{ measured }`), or worked out
   * (`{ op, of: [...] }`).
   */
  const boxes = new Map<string, DOMRect>()
  const numbers = new Map<string, number>()
  /** A measure an expression holds: one of what is there now. */
  const measureNow = (said: unknown): number => {
    if (typeof said === 'number') return said
    const m = said as { op?: string; of?: unknown; box?: 'top'; measured?: string; js?: Expr }
    if (m.js !== undefined) return Number(work(m.js, TOP))
    if (typeof m.op === 'string') return compute(m.op, (m.of as unknown[]).map(measureNow))
    if (typeof m.box === 'string')
      return (m.measured === undefined ? findOne(m.of as Target).getBoundingClientRect() : boxes.get(m.measured))?.[m.box] ?? Number.NaN
    if (m.measured !== undefined) return numbers.get(m.measured) ?? fail(`no measure was kept as ${m.measured}`)
    return sizeOf(findOne(m.of as Target) as HTMLElement, said)
  }
  const compute = (op: string, of: readonly number[]): number => {
    const [a = 0, b = 0] = of
    switch (op) {
      case '+':
        return a + b
      case '-':
        return a - b
      case '*':
        return a * b
      case '/':
        return a / b
      case 'abs':
      case 'round':
      case 'floor':
      case 'ceil':
        return Math[op](a)
      case 'min':
        return Math.min(...of)
      case 'max':
        return Math.max(...of)
      default:
        return fail(`there is no measure ${op}`)
    }
  }
  const sizeOf = (element: HTMLElement, said: unknown): number => {
    const m = said as { scroll?: string; client?: string; offset?: string }
    const [kind, side] =
      (['scroll', 'client', 'offset'] as const).flatMap((one) => (m[one] ? [[one, m[one]] as const] : []))[0] ??
      fail(`a measure it can't take: ${JSON.stringify(said)}`)
    return element[`${kind}${side[0]!.toUpperCase()}${side.slice(1)}` as 'scrollWidth']
  }
  const measure = async (said: unknown): Promise<number> => {
    if (typeof said === 'number') return said
    const worked = (said as { js?: Expr }).js
    if (worked !== undefined) return Number(work(worked, TOP))
    const m = said as { op?: string; of?: unknown; box?: 'top'; measured?: string; scroll?: string; client?: string; offset?: string }
    if (typeof m.op === 'string') return compute(m.op, await Promise.all((m.of as unknown[]).map(measure)))
    if (typeof m.box === 'string') {
      const box = m.measured !== undefined ? boxes.get(m.measured) : (await one(m.of as Target)).getBoundingClientRect()
      if (!box) return fail(`no box was kept as ${m.measured}`)
      return box[m.box]
    }
    if (m.measured !== undefined) return numbers.get(m.measured) ?? fail(`no measure was kept as ${m.measured}`)
    return sizeOf((await one(m.of as Target)) as HTMLElement, said)
  }
  /** A measure kept as the play's const keeps it: the number, or the whole box, as it is now. */
  const keepMeasure = async (said: unknown, as: string) => {
    const rect = (said as { rect?: Target }).rect
    if (rect !== undefined) boxes.set(as, (await one(rect)).getBoundingClientRect())
    else numbers.set(as, await measure(said))
  }
  /** How a measure compares as expect's matchers compare: `≈` as toBeCloseTo, to `digits` places (2 unless said). */
  const compares = (left: number, is: string, right: number, digits: number) => {
    switch (is) {
      case '==':
        return Object.is(left, right)
      case '>':
        return left > right
      case '>=':
        return left >= right
      case '<':
        return left < right
      case '<=':
        return left <= right
      case '≈':
        return Math.abs(left - right) < 10 ** -digits / 2
      default:
        return fail(`there is no comparison ${is}`)
    }
  }

  /* ---- Expressions (the README's "Expressions"): what the play works out from the page, worked out here ---- */

  /** The names an expression reads: a function's own, those round it, and the play's (`let`, `loop`). */
  interface Names {
    readonly own: Map<string, unknown>
    readonly up?: Names
  }
  const TOP: Names = { own: new Map() }
  const holderOf = (name: string, names: Names): Names => {
    for (let at: Names | undefined = names; at; at = at.up) if (at.own.has(name)) return at
    return fail(`nothing is kept as ${name}`)
  }
  /** Binds what a pattern names: a name, a list's parts by their places, an object's by their keys. */
  const name = (pattern: unknown, value: unknown, names: Names) => {
    if (pattern === null) return
    if (typeof pattern === 'string') {
      names.own.set(pattern, value)
      return
    }
    const { list, parts } = pattern as { list?: unknown[]; parts?: [string, unknown][] }
    if (list) [...(value as Iterable<unknown>)].slice(0, list.length).forEach((one, index) => name(list[index], one, names))
    for (const [key, inner] of parts ?? []) name(inner, (value as Record<string, unknown>)[key], names)
  }
  /** A target an expression holds, with what it works out itself (`within(card)`) given as it is now. */
  const workedOut = (target: Target, names: Names): Target =>
    Object.fromEntries(
      Object.entries(target).map(([key, one]) => {
        if ((key === 'in' || key === 'of') && typeof one === 'object') {
          const inner = one as Target
          return [key, inner.js === undefined ? workedOut(inner, names) : { found: work(inner.js, names) as Found }]
        }
        return [key, one]
      }),
    )
  const RETURNED = Symbol('returned')
  /** Runs a function's statements: what it returns, marked, or nothing. */
  const does = (steps: readonly Expr[], names: Names): { [RETURNED]: unknown } | undefined => {
    for (const step of steps) {
      if ('ret' in step) return { [RETURNED]: work(step.ret as Expr, names) }
      if ('let' in step) name(step.let, work(step.be as Expr, names), names)
      else if ('set' in step) holderOf(String(step.set), names).own.set(String(step.set), work(step.be as Expr, names))
      else if ('throw' in step) fail(`the play fails: ${String(step.throw)}`)
      else if ('when' in step) {
        const ended = does((work(step.when as Expr, names) ? step.yes : step.no) as Expr[], { own: new Map(), up: names })
        if (ended) return ended
      } else if ('for' in step) {
        for (const one of work(step.of as Expr, names) as Iterable<unknown>) {
          const inner = { own: new Map(), up: names }
          name(step.for, one, inner)
          const ended = does(step.do as Expr[], inner)
          if (ended) return ended
        }
      } else fail(`a statement it can't run: ${JSON.stringify(step)}`)
    }
    return undefined
  }
  const work = (e: Expr, names: Names): unknown => {
    const all = (list: unknown) => (list as Expr[]).map((one) => work(one, names))
    const [kind] = Object.keys(e)
    switch (kind) {
      case 'v':
        return valueOf(e.v)
      case 'n':
        return holderOf(String(e.n), names).own.get(String(e.n))
      case 'q':
        return findNow(workedOut(e.q as Target, names), e.maybe === true)
      case 'one': {
        const found = work(e.one as Expr, names) as unknown[]
        return found.length === 1 ? found[0] : fail(`found ${found.length}, not one`)
      }
      case 'rect':
        return boxes.get(String(e.rect))
      case 'm':
        return measureNow(e.m)
      case 'spy':
        return spyAt(String(e.spy)) ?? fail(`the page can't reach the mock ${String(e.spy)}`)
      case 'global':
        return (globalThis as unknown as Record<string, unknown>)[String(e.global)]
      case 'get': {
        const [of, key] = e.get as [Expr, unknown]
        // `a?.b` as `a.b`: what isn't there has nothing, as the play that asks for it expects.
        const from = work(of, names) as Record<string, unknown> | null | undefined
        return from?.[typeof key === 'string' ? key : String(work(key as Expr, names))]
      }
      case 'do': {
        const [of, method, args] = e.do as [Expr, string, Expr[]]
        const from = work(of, names) as Record<string, (...given: unknown[]) => unknown> | null | undefined
        return from === null || from === undefined ? undefined : from[method]!(...all(args))
      }
      case 'call': {
        const [fn, args] = e.call as [Expr, Expr[]]
        return (work(fn, names) as (...given: unknown[]) => unknown)(...all(args))
      }
      case 'fn':
        return (...given: unknown[]) => {
          const inner: Names = { own: new Map(), up: names }
          ;(e.fn as unknown[]).forEach((pattern, index) => name(pattern, given[index], inner))
          return 'is' in e ? work(e.is as Expr, inner) : does(e.does as Expr[], inner)?.[RETURNED]
        }
      case 'pick': {
        const [test, yes, no] = e.pick as [Expr, Expr, Expr]
        return work(work(test, names) ? yes : no, names)
      }
      case 'list':
        return (e.list as Expr[]).flatMap((one) =>
          'spread' in one ? [...(work(one.spread as Expr, names) as Iterable<unknown>)] : [work(one, names)],
        )
      case 'object':
        return Object.assign(
          {},
          ...(e.object as (Expr | [string, Expr])[]).map((one) =>
            Array.isArray(one) ? { [one[0]]: work(one[1], names) } : work((one as { spread: Expr }).spread, names),
          ),
        )
      case 'op': {
        const [operator, left, right] = e.op as [string, Expr, Expr]
        const a = work(left, names) as number
        if (operator === '!') return !a
        if (operator === '&&') return a && work(right, names)
        if (operator === '||') return a || work(right, names)
        if (operator === '??') return a ?? work(right, names)
        const b = work(right, names) as number
        switch (operator) {
          case '+':
            return a + b
          case '-':
            return a - b
          case '*':
            return a * b
          case '/':
            return a / b
          case '%':
            return a % b
          case '===':
          case '==':
            return a === b || (operator === '==' && (a ?? null) === null && (b ?? null) === null)
          case '!==':
          case '!=':
            return !(a === b || (operator === '!=' && (a ?? null) === null && (b ?? null) === null))
          case '<':
            return a < b
          case '<=':
            return a <= b
          case '>':
            return a > b
          case '>=':
            return a >= b
          default:
            return fail(`there is no operator ${operator}`)
        }
      }
      default:
        return fail(`an expression it can't work out: ${JSON.stringify(e).slice(0, 200)}`)
    }
  }

  /** A check, as storybook/test's expect makes it: null where it holds, else why not. */
  const check = async (step: Step): Promise<string | null> => {
    if ('expect' in step) {
      try {
        const made = t.expect(work(step.expect as Expr, TOP))
        await (step.not === true ? made.not : made)[String(step.to)]!(...(step.args as Expr[]).map((one) => work(one, TOP)))
        return null
      } catch (error) {
        return error instanceof Error ? error.message : String(error)
      }
    }
    const target = step.target as Target
    const not = step.not === true
    try {
      const matchers = (value: unknown) => (not ? t.expect(value).not : t.expect(value))
      switch (step.assert) {
        case 'present':
          await matchers(await one(target)).toBeInTheDocument!()
          return null
        case 'absent': {
          if (target.ref !== undefined || target.focused || target.root) {
            const found = findNow(target, true)
            const there = Array.isArray(found) ? found.length > 0 : found !== null && found.isConnected
            return there ? 'it is there' : null
          }
          const found = findNow({ ...target, all: true, wait: undefined }, true)
          const count = Array.isArray(found) ? found.length : found ? 1 : 0
          return count === 0 ? null : `${count} found`
        }
        case 'count': {
          const found = await many(target)
          const holds =
            (step.count === undefined || found.length === step.count) &&
            (step.min === undefined || found.length >= Number(step.min)) &&
            (step.max === undefined || found.length <= Number(step.max))
          return holds !== not ? null : `${found.length} found`
        }
        case 'texts': {
          const found = await many(target)
          matchers(found.map((element) => element.textContent)).toEqual!(valueOf(step.texts))
          return null
        }
        case 'measure': {
          const left = await measure(step.left)
          const right = await measure(step.right)
          const holds = compares(left, String(step.is), right, typeof step.digits === 'number' ? step.digits : 2)
          return holds !== not ? null : `${left} ${not ? 'is' : 'isn’t'} ${String(step.is)} ${right}`
        }
        case 'role': {
          const role = roleOf(await one(target))
          return (role === step.role) !== not ? null : `its role is ${role || 'none'}`
        }
        case 'before': {
          const first = await one(target)
          const holds = (first.compareDocumentPosition(await one(step.other as Target)) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0
          return holds !== not ? null : 'it comes after'
        }
        case 'focusWithin': {
          const holds = (await one(target)).contains(document.activeElement)
          return holds !== not ? null : 'focus is elsewhere'
        }
        case 'same':
          matchers(await one(target)).toBe!(await one(step.other as Target))
          return null
        case 'contains':
          matchers(await one(target)).toContainElement!(await one(step.other as Target))
          return null
        case 'text':
          if (typeof step.times === 'number') {
            // How many times its text has the pattern: `text.match(/…/g)` has that length.
            const said = step.text as string | { regexp: string; flags?: string }
            const pattern =
              typeof said === 'string'
                ? new RegExp(said.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'g')
                : new RegExp(said.regexp, `${(said.flags ?? '').replace('g', '')}g`)
            const found = ((await one(target)).textContent ?? '').match(pattern)?.length ?? 0
            return (found === step.times) !== not ? null : `it is found ${found} times`
          }
          if (step.equals !== undefined) matchers((await one(target)).textContent).toBe!(step.equals)
          else matchers(await one(target)).toHaveTextContent!(matcherOf(step.text))
          return null
        case 'attribute':
          if (step.value === undefined) matchers(await one(target)).toHaveAttribute!(step.name)
          else {
            const value = step.value
            matchers(await one(target)).toHaveAttribute!(
              step.name,
              typeof value === 'string' ? value : expectAny.stringMatching!(matcherOf(value)),
            )
          }
          return null
        case 'style': {
          // Its inline style's property (`el.style.width`), or its computed one, as toHaveStyle reads it.
          const element = (await one(target)) as HTMLElement
          const property = String(step.property)
          const has = (step.inline ? element.style : getComputedStyle(element)).getPropertyValue(property).trim()
          return (has === step.value) !== not ? null : `its ${property} is “${has}”`
        }
        case 'value':
          matchers(await one(target)).toHaveValue!(valueOf(step.value))
          return null
        case 'displayValue':
          matchers(await one(target)).toHaveDisplayValue!((step.value as unknown[]).map(matcherOf))
          return null
        case 'name':
        case 'description': {
          const matcher = step.assert === 'name' ? 'toHaveAccessibleName' : 'toHaveAccessibleDescription'
          if (step.text === undefined) matchers(await one(target))[matcher]!()
          else matchers(await one(target))[matcher]!(matcherOf(step.text))
          return null
        }
        default: {
          const matcher = {
            visible: 'toBeVisible',
            focused: 'toHaveFocus',
            disabled: 'toBeDisabled',
            checked: 'toBeChecked',
            mixed: 'toBePartiallyChecked',
            required: 'toBeRequired',
            invalid: 'toBeInvalid',
            empty: 'toBeEmptyDOMElement',
          }[String(step.assert)]
          if (!matcher) return `there is no check ${String(step.assert)}`
          matchers(await one(target))[matcher]!()
          return null
        }
      }
    } catch (error) {
      return error instanceof Error ? error.message.split('\n')[0]!.slice(0, 300) : String(error)
    }
  }

  /**
   * Whether a mock handler was called as a `called` step says: null where it was, else why not; undefined for one the
   * page can't reach (`local`, the stories file's own: one the args have, among others of its key, it reaches by its path).
   */
  const called = (step: Step): string | null | undefined => {
    const mock = spyAt(String(step.called))
    if (step.local && typeof mock !== 'function') return undefined
    if (typeof mock !== 'function') return `the story has no mock ${String(step.called)}`
    try {
      const matchers = step.not ? t.expect(mock).not : t.expect(mock)
      const given = Array.isArray(step.with) ? (step.with as unknown[]).map(valueOf) : undefined
      if (given && step.last) matchers.toHaveBeenLastCalledWith!(...given)
      else if (given && step.nth !== undefined) matchers.toHaveBeenNthCalledWith!(step.nth, ...given)
      else if (given) matchers.toHaveBeenCalledWith!(...given)
      else if (step.times !== undefined) matchers.toHaveBeenCalledTimes!(step.times)
      else matchers.toHaveBeenCalled!()
      return null
    } catch (error) {
      return error instanceof Error ? error.message.split('\n')[0]!.slice(0, 300) : String(error)
    }
  }

  /** What's done in the page itself, either way: a DOM event, a scroll, the caret, frames, a mock's calls forgotten. */
  const pointing = (t.uninstrumentedUserEvent.setup as unknown as () => typeof t.uninstrumentedUserEvent)()
  const inPage = async (step: Step) => {
    const target = step.target as Target | undefined
    switch (step.do) {
      case 'fire': {
        const element = await one(target!)
        const said = (step.init ?? {}) as { js?: Expr }
        const init = (said.js === undefined ? valueOf(said) : work(said.js, TOP)) as Record<string, unknown>
        const carried = ['dataTransfer', 'clipboardData'].filter((key) => typeof init[key] === 'object' && init[key] !== null)
        if (carried.length === 0) {
          t.fireEvent[String(step.event)]!(element, init)
          // As a play's own fireEvent, awaited, comes back once the page has drawn what it did.
          await turn()
          return
        }
        // What a drag or a paste carries is an object whose files are Files, which Chromium's DragEvent and
        // ClipboardEvent won't be made with: the event is made without it, then given it on a DataTransfer of the
        // page's, as Testing Library gives one, and fired.
        const { dataTransfer: _dragged, clipboardData: _pasted, ...rest } = init
        const made = (t.createEvent as unknown as Record<string, (element: Element, init?: object) => Event>)[String(step.event)]!(
          element,
          rest,
        )
        for (const key of carried) {
          const given = init[key] as Record<string, unknown>
          const transfer = new DataTransfer()
          for (const name of Object.getOwnPropertyNames(given)) Object.defineProperty(transfer, name, { value: given[name] })
          Object.defineProperty(made, key, { value: transfer })
        }
        ;(t.fireEvent as unknown as (element: Element, event: Event) => boolean)(element, made)
        await turn()
        return
      }
      case 'scroll': {
        const element = (await one(target!)) as HTMLElement
        if (step.into) element.scrollIntoView()
        if (step.top !== undefined) element.scrollTop = await measure(step.top)
        if (step.left !== undefined) element.scrollLeft = await measure(step.left)
        return
      }
      case 'caret': {
        const element = (await one(target!)) as HTMLInputElement
        const at = (where: unknown) => (where === 'end' ? element.value.length : Number(where))
        // An email, a number or a time field has no caret to set: user-event leaves it, as here.
        if (element.selectionStart !== null) element.setSelectionRange(at(step.start), at(step.end))
        return
      }
      case 'wait':
        // On the page's own clock, as the play's setTimeout was: the motion capture's, where it runs on one.
        if (typeof step.ms === 'number') return sleep(step.ms)
        for (let frame = 0; frame < Number(step.frames ?? 1); frame += 1)
          await new Promise((done) => requestAnimationFrame(() => done(null)))
        return
      case 'frames':
        for (let frame = 0; frame < Number(step.frames ?? 1); frame += 1)
          await new Promise((done) => requestAnimationFrame(() => done(null)))
        return
      case 'clearCalls': {
        const mock = spyAt(String(step.spy)) as { mockClear?: () => void } | undefined
        mock?.mockClear?.()
        return
      }
      // As the play says it: the element's own answer, in place of the picture's.
      case 'natural': {
        const element = await one(target!)
        for (const [name, value] of [
          ['naturalWidth', step.width],
          ['naturalHeight', step.height],
        ] as const)
          if (value !== undefined) Object.defineProperty(element, name, { value, configurable: true })
        return
      }
      case 'selectWords': {
        const range = document.createRange()
        range.selectNodeContents(await one(target!))
        document.getSelection()?.removeAllRanges()
        document.getSelection()?.addRange(range)
        return
      }
      // user-event's own pointer, whose button stays down from one step to the next.
      case 'pointer':
        return pointing.pointer!(
          (step.actions as { keys?: string; target?: Target; coords?: Expr }[]).map((action) => ({
            ...(action.keys === undefined ? {} : { keys: action.keys }),
            ...(action.target === undefined ? {} : { target: findOne(action.target) }),
            ...(action.coords === undefined ? {} : { coords: work(action.coords, TOP) }),
          })),
        )
      case 'caretEnd': {
        const element = (await one(target!)) as HTMLElement
        if (element instanceof HTMLTextAreaElement || (element instanceof HTMLInputElement && element.selectionStart !== null))
          element.setSelectionRange(element.value.length, element.value.length)
        else if (element.isContentEditable) {
          const range = document.createRange()
          range.selectNodeContents(element)
          range.collapse(false)
          document.getSelection()?.removeAllRanges()
          document.getSelection()?.addRange(range)
        }
        return
      }
      case 'pasteEvent': {
        // A paste as user-event makes it: the event with its text, then the text put in where it wasn't taken.
        const into = document.activeElement ?? document.body
        const transfer = new DataTransfer()
        transfer.setData('text/plain', String(step.text))
        const event = new ClipboardEvent('paste', { clipboardData: transfer, bubbles: true, cancelable: true })
        return !into.dispatchEvent(event)
      }
      default:
        throw new Error(`there is nothing in the page to ${String(step.do)}`)
    }
  }

  /** An action as the play made it, through storybook/test's own user-event. */
  const asPlayed = async (step: Step) => {
    const user = t.uninstrumentedUserEvent
    const target = step.target as Target | undefined
    switch (step.do) {
      case 'click':
      case 'dblClick':
      case 'tripleClick':
      case 'hover':
      case 'unhover':
      case 'clear':
        // Where a control takes no press until its row is under the pointer, which user-event's never is, it is pressed
        // all the same.
        return user[String(step.do)]!(await one(target!), { pointerEventsCheck: 0 })
      case 'type':
        return user.type!(await one(target!), step.text, {
          ...(step.skipClick ? { skipClick: true } : {}),
          ...(step.initialSelectionStart !== undefined ? { initialSelectionStart: step.initialSelectionStart } : {}),
          ...(step.initialSelectionEnd !== undefined ? { initialSelectionEnd: step.initialSelectionEnd } : {}),
        })
      case 'keyboard':
        return user.keyboard!(step.keys)
      case 'tab':
        return user.tab!(step.shift ? { shift: true } : {})
      case 'paste':
        return user.paste!(step.text)
      case 'focus':
        return ((await one(target!)) as HTMLElement).focus()
      case 'blur':
        return ((await one(target!)) as HTMLElement).blur()
      case 'select':
      case 'deselect': {
        const options = await Promise.all(
          (step.options as unknown[]).map(async (option) => (typeof option === 'string' ? option : one(option as Target))),
        )
        return user[step.do === 'select' ? 'selectOptions' : 'deselectOptions']!(await one(target!), options)
      }
      case 'upload':
        return user.upload!(await one(target!), (step.files as unknown[]).map(valueOf))
      default:
        throw new Error(`user-event can't ${String(step.do)}`)
    }
  }

  /** The preview's afterEach, after a play (.storybook/preview.tsx): animations let finish, then focus put down. */
  const afterPlay = async () => {
    page.__played = true
    const running = document.getAnimations().filter((animation) => animation.effect?.getComputedTiming().endTime !== Infinity)
    await Promise.race([Promise.all(running.map((animation) => animation.finished.catch(() => null))), sleep(1000)])
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur()
  }

  /**
   * A whole script run in the page, as the play ran: each action through user-event (or in the page), nothing between
   * steps but what user-event waits itself, and every wait on the page's own clock, so that on the motion capture's
   * clock the script steps as the play did. Tallies as runScript's.
   */
  const IN_PAGE = ['pointer', 'natural', 'selectWords', 'fire', 'scroll', 'caret', 'frames', 'clearCalls', 'wait']
  const POINTER_EVENTS = [
    'pointerover',
    'pointerenter',
    'pointerout',
    'pointerleave',
    'pointermove',
    'mouseover',
    'mouseenter',
    'mouseout',
    'mouseleave',
    'mousemove',
  ]
  const unheard = (event: Event) => {
    if (event.isTrusted) event.stopImmediatePropagation()
  }
  const runSteps = async (steps: readonly Step[]) => {
    page.__scriptStarted = true
    const tally = { unread: 0, calls: 0, synthetic: 0 }
    /** A check, given up to a second to hold, every 50 ms, as runScript gives it. */
    const holds = async (ask: () => Promise<string | null | undefined> | string | null | undefined) => {
      const until = performance.now() + 1000
      for (;;) {
        const why = await ask()
        if (why === null || why === undefined || performance.now() >= until) return why
        await sleep(50)
      }
    }
    // Inside a waitFor a check is tried once, as the play's expect is there: the waitFor tries it again.
    const run = async (step: Step, patient = true): Promise<void> => {
      if ('find' in step) {
        const found = await find(step.find as Target, step.optional === true)
        if (typeof step.as === 'string') refs.set(step.as, found)
      } else if ('do' in step) await (IN_PAGE.includes(String(step.do)) ? inPage(step) : asPlayed(step))
      else if ('let' in step) TOP.own.set(String(step.let), work(step.js as Expr, TOP))
      else if ('loop' in step) {
        for (const one of work(step.of as Expr, TOP) as Iterable<unknown>) {
          TOP.own.set(String(step.loop), one)
          for (const inner of step.steps as Step[]) await run(inner, patient)
        }
      } else if ('assert' in step || 'expect' in step) {
        const why = patient ? await holds(() => check(step)) : await check(step)
        if (why) fail(`${JSON.stringify(step)}: ${why}`)
      } else if ('called' in step) {
        const why = patient ? await holds(() => called(step)) : called(step)
        if (why === undefined) tally.unread += 1
        else if (why !== null) fail(`${JSON.stringify(step)}: ${why}`)
        else tally.calls += 1
      } else if ('waitFor' in step) {
        const timeout = typeof step.timeout === 'number' ? step.timeout : 1000
        await waitFor(
          async () => {
            patience = 0
            try {
              for (const inner of step.waitFor as Step[]) await run(inner, false)
            } finally {
              patience = 1000
            }
          },
          { timeout, interval: 50 },
        )
      } else if ('step' in step) for (const inner of step.steps as Step[]) await run(inner, patient)
      else if ('if' in step) {
        const why = await check(step.if as Step)
        for (const inner of ((why === null ? step.steps : step.else) ?? []) as Step[]) await run(inner, patient)
      } else if ('each' in step) {
        const list = await find({ ...(step.each as Target), all: true })
        for (const element of Array.isArray(list) ? list : []) {
          refs.set(String(step.as), element)
          for (const inner of step.steps as Step[]) await run(inner, patient)
        }
      } else if ('measure' in step) await keepMeasure(step.measure, String(step.as))
      else if ('known' in step) {
        if (step.holds !== true) fail(`the play's own check fails: ${String(step.known)}`)
      } else if ('fail' in step) fail(`the play fails: ${String(step.fail)}`)
      else fail(`a step it can't run: ${JSON.stringify(step).slice(0, 200)}`)
    }
    for (const step of steps) await run(step)
    await afterPlay()
    return tally
  }

  page.__plays = {
    runSteps,
    /**
     * The page deaf to the pointer while it is taken off the page (`true`), and hearing it again (`false`): what the
     * page made of the pointer stays as it was (a card it opened on hover), while `:hover`, which user-event's never
     * set, goes.
     */
    deafToPointer: (deaf: boolean) => {
      for (const type of POINTER_EVENTS)
        if (deaf) window.addEventListener(type, unheard, true)
        else window.removeEventListener(type, unheard, true)
    },
    patience: (ms: number) => {
      patience = ms
    },
    find: async (target: Target, as: string | undefined, optional: boolean) => {
      const found = await find(target, optional)
      if (as !== undefined) refs.set(as, found)
      return true
    },
    /** How many a list kept holds; each in turn is kept under a name of its own (`keepAt`) for a step for each. */
    count: (as: string) => {
      const kept = refs.get(as)
      return Array.isArray(kept) ? kept.length : fail(`${as} isn't a list`)
    },
    keepAt: (from: string, index: number, as: string) => {
      refs.set(as, (refs.get(from) as Element[])[index] ?? null)
    },
    keepMeasure,
    keepValue: (step: Step) => {
      TOP.own.set(String(step.let), work(step.js as Expr, TOP))
    },
    /** A `loop` step's list, kept whole: how many it holds. */
    keepAll: (step: Step) => {
      const all = [...(work(step.of as Expr, TOP) as Iterable<unknown>)]
      TOP.own.set(`${String(step.loop)}[]`, all)
      return all.length
    },
    one,
    check,
    called,
    inPage,
    asPlayed,
    afterPlay,
  }
}

interface Plays {
  find: (target: Target, as: string | undefined, optional: boolean) => Promise<boolean>
  count: (as: string) => number
  keepAt: (from: string, index: number, as: string) => void
  keepMeasure: (said: unknown, as: string) => Promise<void>
  keepValue: (step: Step) => void
  keepAll: (step: Step) => number
  one: (target: Target) => Promise<Element>
  check: (step: Step) => Promise<string | null>
  called: (step: Step) => string | null | undefined
  inPage: (step: Step) => Promise<unknown>
  asPlayed: (step: Step) => Promise<unknown>
  afterPlay: () => Promise<void>
  runSteps: (steps: readonly Step[]) => Promise<Ran>
  patience: (ms: number) => void
  deafToPointer: (deaf: boolean) => void
}
// What install leaves on the window, which the functions below, run in the page, call by name.
declare global {
  interface Window {
    __plays: Plays
  }
}

/* ---- From Playwright ---------------------------------------------------------------------------------------------- */

/** What one script's run found along the way, beside whether it got to its end. */
export interface Ran {
  /** `called` steps on a mock the story makes for itself, which the page can't reach. */
  readonly unread: number
  /** `called` steps that were read and held. */
  readonly calls: number
  /** Presses a person couldn't make where the play made them (off the screen), made through user-event as it did. */
  readonly synthetic: number
  /** The step it stopped at, from 0, and why. */
  readonly failed?: { readonly step: number; readonly why: string }
}

/**
 * user-event's keys (`{Enter}`, `{Shift>}`, `{/Shift}`, `[KeyA]`, `{{` for a brace) as presses of Playwright's: each
 * `{Key}` is pressed and let go, `{Key>}` held until `{/Key}` (or the end), and any other character typed.
 */
const pressKeys = async (page: Page, text: string, held: string[]) => {
  const name = (key: string) => (key === ' ' ? 'Space' : key)
  for (let at = 0; at < text.length;) {
    const char = text[at]!
    if ((char === '{' || char === '[') && text[at + 1] === char) {
      await page.keyboard.type(char)
      at += 2
      continue
    }
    if (char === '{' || char === '[') {
      const close = text.indexOf(char === '{' ? '}' : ']', at + 1)
      if (close < 0) throw new Error(`keys with an open ${char}: ${text}`)
      let key = text.slice(at + 1, close)
      at = close + 1
      if (key.startsWith('/')) {
        const released = name(key.slice(1))
        await page.keyboard.up(released)
        if (held.includes(released)) held.splice(held.indexOf(released), 1)
        continue
      }
      const repeat = /^(.*?)>(\d*)(\/?)$/.exec(key)
      if (repeat) {
        key = name(repeat[1]!)
        const times = repeat[2] ? Number(repeat[2]) : 1
        for (let press = 0; press < times; press += 1) await page.keyboard.down(key)
        if (repeat[3]) await page.keyboard.up(key)
        else held.push(key)
        continue
      }
      await page.keyboard.press(name(key))
      continue
    }
    // Characters as typed, up to the next brace.
    let end = at
    while (end < text.length && text[end] !== '{' && text[end] !== '[') end += 1
    await page.keyboard.type(text.slice(at, end))
    at = end
  }
}

/**
 * Runs a story's script in its page, which has drawn the story with Storybook's own play left out (withoutPlay). It
 * stops at the first step that fails and says which and why (`failed`), or through user-event throws it; the preview's
 * afterEach is done after the last.
 */
export const runScript = async (page: Page, story: string, steps: readonly Step[], input: Input): Promise<Ran> => {
  await page.evaluate(install, story)
  // As the play did it: the whole script in the page, so nothing comes between its steps but what the play waited.
  if (input === 'testing-library') return page.evaluate((all) => window.__plays.runSteps(all), steps)
  const tally = { unread: 0, calls: 0, synthetic: 0 }
  // What the pointer last did, if anything: once it has moved, it is taken off the page at the end (below).
  let pointer: unknown = null
  // Keys held down (`{Shift>}`) stay down from one step to the next, as the play's do, until let go or the end.
  const held: string[] = []
  /** A check, given up to a second to hold, every 50 ms: an action's result may come a frame later than the play's did. */
  const holds = async (ask: () => Promise<string | null | undefined>) => {
    const until = Date.now() + 1000
    for (;;) {
      const why = await ask()
      if (why === null || why === undefined || Date.now() >= until) return why
      await page.waitForTimeout(50)
    }
  }
  const handle = async (target: unknown): Promise<ElementHandle> => {
    const found = (await page.evaluateHandle((one) => window.__plays.one(one as Target), target)).asElement()
    if (!found) throw new Error(`not an element: ${JSON.stringify(target)}`)
    return found as ElementHandle
  }
  /**
   * A press as a person makes it: on the element once it can take one, else, still moving or not yet enabled, where it
   * is all the same. One that takes a press only once the pointer is over what holds it (a row's own menu) is pressed
   * once it is there. Where no pointer can reach it (outside the viewport, clipped, under something else that would take
   * the press), it is made as the play made it, by user-event, and counted (`synthetic`): a person couldn't press there.
   */
  const press = async (step: Step, how: (element: ElementHandle, force: boolean) => Promise<void>) => {
    pointer = step.do
    const element = await handle(step.target)
    const asPlayed = async () => {
      tally.synthetic += 1
      await page.evaluate((one) => window.__plays.asPlayed(one), step)
    }
    try {
      await how(element, false)
    } catch (error) {
      if (/intercepts pointer events/.test(String(error))) {
        const under = await element.evaluate((one) => getComputedStyle(one as Element).pointerEvents === 'none')
        if (!under) return asPlayed()
        await element.hover({ force: true, timeout: 2000 }).catch(() => undefined)
        return how(element, false).catch(asPlayed)
      }
      if (/outside of the viewport|not visible/.test(String(error))) return asPlayed()
      await how(element, true).catch(asPlayed)
    }
  }
  /** A field a person sets by its parts (a date's, a time's) or by dragging (a range): set as Playwright's fill sets it. */
  const byParts = (element: ElementHandle) =>
    element.evaluate(
      (one) => one instanceof HTMLInputElement && ['date', 'time', 'datetime-local', 'month', 'week', 'color', 'range'].includes(one.type),
    )
  const act = async (step: Step) => {
    switch (step.do) {
      case 'click':
        return press(step, (element, force) => element.click({ timeout: 2000, force }))
      case 'dblClick':
        return press(step, (element, force) => element.dblclick({ timeout: 2000, force }))
      case 'tripleClick':
        return press(step, (element, force) => element.click({ clickCount: 3, timeout: 2000, force }))
      case 'hover':
        return press(step, (element, force) => element.hover({ timeout: 2000, force }))
      case 'unhover':
        pointer = step.do
        await handle(step.target)
        return page.mouse.move(0, 0)
      case 'focus':
        return (await handle(step.target)).focus()
      case 'blur':
        return (await handle(step.target)).evaluate((element) => (element as HTMLElement).blur())
      case 'type': {
        if (!step.skipClick) await press({ do: 'click', target: step.target }, (element, force) => element.click({ timeout: 2000, force }))
        const field = await handle(step.target)
        if ((await byParts(field)) && !/[{[]/.test(String(step.text))) return field.fill(String(step.text))
        // user-event types at the end of what the field holds, wherever the press put the caret.
        if (step.initialSelectionStart === undefined)
          await page.evaluate((one) => window.__plays.inPage(one), { do: 'caretEnd', target: step.target })
        return pressKeys(page, String(step.text), held)
      }
      case 'keyboard':
        return pressKeys(page, String(step.keys), held)
      case 'tab':
        return page.keyboard.press(step.shift ? 'Shift+Tab' : 'Tab')
      case 'clear': {
        const element = await handle(step.target)
        if (await byParts(element)) return element.fill('')
        await element.focus()
        await page.keyboard.press('ControlOrMeta+A')
        return page.keyboard.press('Backspace')
      }
      case 'paste': {
        const taken = await page.evaluate((one) => window.__plays.inPage(one), { do: 'pasteEvent', text: step.text })
        if (!taken) await page.keyboard.insertText(String(step.text))
        return
      }
      case 'select':
      case 'deselect': {
        const element = await handle(step.target)
        const options = step.options as unknown[]
        if (await element.evaluate((one) => one instanceof HTMLSelectElement)) {
          const values = options.filter((option): option is string => typeof option === 'string')
          await element.selectOption(step.do === 'select' ? values : [])
          return
        }
        for (const option of options) await (typeof option === 'string' ? element.click() : (await handle(option)).click())
        return
      }
      case 'upload': {
        const files = (step.files as { $file: string; type?: string; size?: number }[]).map((file) => ({
          name: file.$file,
          mimeType: file.type ?? '',
          buffer: Buffer.alloc(file.size ?? 0),
        }))
        return (await handle(step.target)).setInputFiles(files)
      }
      default:
        await page.evaluate((one) => window.__plays.inPage(one), step)
    }
  }
  // Inside a waitFor a check is tried once, as the play's expect is there: the waitFor tries it again.
  const run = async (step: Step, patient = true): Promise<void> => {
    if ('find' in step) {
      await page.evaluate(([target, as, optional]) => window.__plays.find(target as Target, as as string | undefined, optional === true), [
        step.find,
        step.as,
        step.optional,
      ] as const)
      return
    }
    if ('do' in step) {
      await act(step)
      // user-event waits a task after each action, so what the action set going (a focus moved back, a render) is done.
      await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => setTimeout(done, 0))))
      return
    }
    if ('let' in step) {
      await page.evaluate((one) => window.__plays.keepValue(one), step)
      return
    }
    if ('loop' in step) {
      const as = String(step.loop)
      const count = await page.evaluate((one) => window.__plays.keepAll(one), step)
      for (let index = 0; index < count; index += 1) {
        await page.evaluate(([name, at]) => window.__plays.keepValue({ let: name, js: { get: [{ n: `${name}[]` }, String(at)] } }), [
          as,
          index,
        ] as const)
        for (const inner of step.steps as Step[]) await run(inner)
      }
      return
    }
    if ('assert' in step || 'expect' in step) {
      const ask = () => page.evaluate((one) => window.__plays.check(one), step)
      const why = patient ? await holds(ask) : await ask()
      if (why) throw new Error(`${JSON.stringify(step)}: ${why}`)
      return
    }
    if ('called' in step) {
      const ask = () => page.evaluate((one) => window.__plays.called(one), step)
      const why = patient ? await holds(ask) : await ask()
      if (why === undefined) tally.unread += 1
      else if (why !== null) throw new Error(`${JSON.stringify(step)}: ${why}`)
      else tally.calls += 1
      return
    }
    if ('waitFor' in step) {
      // Testing Library's waitFor: the steps again every 50 ms until they all hold, for up to 1000 ms or the step's own.
      const until = Date.now() + (typeof step.timeout === 'number' ? step.timeout : 1000)
      for (;;) {
        try {
          await page.evaluate(() => window.__plays.patience(0))
          for (const inner of step.waitFor as Step[]) await run(inner, false)
          return
        } catch (error) {
          if (Date.now() >= until) throw error
          await page.waitForTimeout(50)
        } finally {
          await page.evaluate(() => window.__plays.patience(1000))
        }
      }
    }
    if ('step' in step) {
      for (const inner of step.steps as Step[]) await run(inner)
      return
    }
    if ('if' in step) {
      const why = await page.evaluate((one) => window.__plays.check(one), step.if as Step)
      for (const inner of ((why === null ? step.steps : step.else) ?? []) as Step[]) await run(inner)
      return
    }
    if ('each' in step) {
      // The steps for each element the query finds, in turn, each kept under the loop's name.
      const as = String(step.as)
      const list = `${as}[]`
      await page.evaluate(([target, name]) => window.__plays.find(target as Target, name as string, false), [step.each, list] as const)
      const count = await page.evaluate((name) => window.__plays.count(name), list)
      for (let index = 0; index < count; index += 1) {
        await page.evaluate(([from, at, name]) => window.__plays.keepAt(from as string, at as number, name as string), [
          list,
          index,
          as,
        ] as const)
        for (const inner of step.steps as Step[]) await run(inner)
      }
      return
    }
    if ('measure' in step) {
      await page.evaluate(([said, as]) => window.__plays.keepMeasure(said, as as string), [step.measure, step.as] as const)
      return
    }
    if ('known' in step) {
      // A check of what the play knew without the page: it holds or fails the same each time.
      if (step.holds !== true) throw new Error(`the play's own check fails: ${String(step.known)}`)
      return
    }
    if ('fail' in step) throw new Error(`the play fails: ${String(step.fail)}`)
    throw new Error(`a step it can't run: ${JSON.stringify(step).slice(0, 200)}`)
  }
  let failed: { step: number; why: string } | undefined
  for (const [at, step] of steps.entries()) {
    try {
      await run(step)
    } catch (error) {
      failed = { step: at, why: error instanceof Error ? error.message : String(error) }
      break
    }
  }
  for (const key of held.reverse()) await page.keyboard.up(key)
  // user-event's pointer never sets :hover, while what the page made of its moves (a card opened on hover) stays; a
  // person's pointer does both. So it is taken off the page with the page deaf to it: :hover goes, the rest stays.
  if (input === 'real' && pointer !== null) {
    await page.evaluate(() => window.__plays.deafToPointer(true))
    await page.mouse.move(-1, -1)
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => setTimeout(done, 0))))
    await page.evaluate(() => window.__plays.deafToPointer(false))
  }
  await page.evaluate(() => window.__plays.afterPlay())
  return { ...tally, ...(failed ? { failed } : {}) }
}
