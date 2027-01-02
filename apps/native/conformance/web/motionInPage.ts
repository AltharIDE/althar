/*
 * What the motion capture runs inside a story's page (README, `motion.json`): a clock of its own in place of the
 * page's, so that timers, frames, `performance.now()`, `Date` and every CSS transition, CSS animation and Web
 * Animation step together on one virtual time, and what samples everything that moves on it. Playwright sends each
 * function as its source, so each stands alone, as in inPage.ts: no imports, nothing from the module around it, and
 * only plain data in and out.
 *
 * The capture freezes the document's timeline through DevTools first (Animation.setPlaybackRate 0), so no animation
 * moves on its own; this clock moves each one, frame by frame, to where virtual time has it. Virtual time moves only
 * when the page has nothing left to do at the time it is: it runs every timer due, waits for the page to go idle
 * (and for its fonts, pictures and fetches), then goes on to the next frame or timer, whichever comes first. A frame
 * is drawn every 1/60 s while something moves or a frame was asked for, each in a frame of the browser's own, so
 * events an animation sends (`animationend`, `transitionend`) come as they would. Nothing depends on how fast the
 * machine is, so two runs sample the same values.
 */

/* oxlint-disable typescript/no-explicit-any -- the page's own globals, replaced here, and Storybook's, have no types here */

export interface MotionPlan {
  /** When to sample, in ms after the trigger. */
  readonly times: readonly number[]
  /** After the last of `times`, a sample this often until nothing moves… */
  readonly every: number
  /** …and none after this. */
  readonly cap: number
  /** How often the page draws while something moves, in ms. */
  readonly frame: number
  /** How long, in real ms, the clock waits for a fetch, a font or a picture before it goes on without it. */
  readonly patience: number
  /** Where the clock stops for good, at a sample's time (held.json): the page is read as it is then, and nothing settles. */
  readonly hold?: number
}

/** One sampled thing at one sample: its painted box in the frame and what is drawn of it. */
export interface MotionRow {
  /** The painted box, in the frame (CSS px); null for a pseudo-element, which has none to read. */
  readonly box: { readonly x: number; readonly y: number; readonly width: number; readonly height: number } | null
  /** The box as laid out, its own transform undone where that is a scale and a move; else the painted box. */
  readonly laidOut: { readonly x: number; readonly y: number; readonly width: number; readonly height: number } | null
  /** Its effective opacity: its own times its ancestors'. */
  readonly opacity: number
  /** Its own transform's turn, in degrees. */
  readonly rotate: number
  /** Its own transform's translation and scale, for a pseudo-element, which has no box to read them from. */
  readonly matrix: readonly [number, number, number, number, number, number]
  readonly color: string
  readonly background: string
}

/** Something that moved: an element (or a pseudo-element) whose own drawn values changed while the clock ran. */
export interface MotionItem {
  /** Its mark (`data-conformance-motion`) while it is still in the page, for DevTools to find. */
  readonly mark: number
  /** What it is called where it isn't a node of the accessibility tree: its `data-part`, its test id, or its class. */
  readonly part: string
  /** Its `role` attribute, or its tag, and its label or text: for the words. */
  readonly what: string
  /** Whether it is still in the page once everything has settled. */
  readonly stays: boolean
  /** One row a sample, null where it wasn't drawn. */
  readonly rows: readonly (MotionRow | null)[]
  /** Where it settles: its row once everything has, or, gone by then, its last row with its own transform undone. */
  readonly rest: MotionRow
}

export interface MotionInteraction {
  readonly t: number
  readonly kind: 'hover' | 'press' | 'release' | 'key'
  readonly key?: string
  readonly target: string
}

export interface MotionOutcome {
  /** Whether the story was drawn at all, and so the window opened. */
  readonly started: boolean
  /** `play` where the story has a play, which runs on the clock from the trigger on; `mount` where it hasn't. */
  readonly trigger: 'mount' | 'play'
  /** Every sample's time after the trigger. */
  readonly times: readonly number[]
  /** Nothing was moving at the last sample (else the window ended at its cap). */
  readonly settled: boolean
  /** Infinite animations, sampled while the window ran and then left at their start. */
  readonly infinite: number
  /** Where the clock went on without waiting for something that didn't come: a capture that may not repeat. */
  readonly impatient: readonly string[]
  readonly interactions: readonly MotionInteraction[]
  /** What the story's play threw on the clock, where it did: it stopped there, however the story ended. */
  readonly threw: string | null
  readonly error: string | null
}

/*
 * The clock, installed before any of the page's scripts run (an init script), and the recorder on it. Virtual time
 * starts at 0 when the page does; the window opens on the first frame after the story is first drawn into
 * #storybook-root (t = 0, the trigger), samples at plan.times, then every plan.every ms until nothing moves, then lets
 * everything settle as the still capture does (finite animations finished, infinite ones paused at their start) and
 * measures where each thing rests.
 */
export const virtualClock = (plan: MotionPlan) => {
  const real = {
    setTimeout: window.setTimeout.bind(window),
    frame: window.requestAnimationFrame.bind(window),
    idle: window.requestIdleCallback.bind(window),
    now: performance.now.bind(performance),
    Date: window.Date,
    fetch: window.fetch.bind(window),
  }
  const channel = new MessageChannel()
  const posted: (() => void)[] = []
  channel.port1.onmessage = () => posted.shift()?.()
  /** A task of its own, after whatever the page has queued: what a timer runs in. */
  const task = () =>
    new Promise<void>((resolve) => {
      posted.push(resolve)
      channel.port2.postMessage(null)
    })
  const realFrame = () => new Promise<void>((resolve) => real.frame(() => resolve()))
  const realIdle = () => new Promise<void>((resolve) => real.idle(() => resolve(), { timeout: 500 }))
  const realSleep = (ms: number) => new Promise<void>((resolve) => real.setTimeout(resolve, ms))

  /* ---- Virtual time: timers, frames, performance.now() and Date ---- */

  let now = 0
  const dateBase = real.Date.now()
  interface Timer {
    readonly id: number
    due: number
    order: number
    level: number
    readonly run: () => void
    readonly repeat: number | null
  }
  const timers = new Map<number, Timer>()
  const frames = new Map<number, FrameRequestCallback>()
  let ids = 0
  let order = 0
  // The timer nesting level of the task running now (HTML's timer initialisation steps): deep nests wait 4 ms at least.
  let level = 0
  const addTimer = (handler: unknown, timeout: unknown, args: unknown[], repeat: boolean) => {
    const id = ++ids
    let delay = Math.max(0, Number(timeout) || 0)
    if (level > 5) delay = Math.max(delay, 4)
    const run = typeof handler === 'function' ? () => void handler(...args) : () => undefined
    timers.set(id, { id, due: now + delay, order: ++order, level: level + 1, run, repeat: repeat ? delay : null })
    return id
  }
  const nextTimer = () => {
    let first: Timer | null = null
    for (const timer of timers.values()) {
      if (!first || timer.due < first.due || (timer.due === first.due && timer.order < first.order)) first = timer
    }
    return first
  }
  const report = (error: unknown) => {
    try {
      reportError(error)
    } catch {
      // Nowhere to say it; the story's own handlers will have seen it.
    }
  }
  const fire = (timer: Timer) => {
    if (timer.repeat === null) timers.delete(timer.id)
    else {
      timer.due = now + (timer.level > 5 ? Math.max(timer.repeat, 4) : timer.repeat)
      timer.order = ++order
    }
    level = timer.level
    try {
      timer.run()
    } catch (error) {
      report(error)
    } finally {
      if (timer.repeat !== null) timer.level += 1
      level = 0
    }
  }
  const page = window as any
  /*
   * What the story's still capture loaded once it was drawn (`keepLateModules` in inPage.ts), here before it is drawn: a
   * person opens such a view from an app that has it. React still puts up what stands in for it, and then holds that
   * 300 ms, however soon the view is there, one that came with the page too: that wait, which is the network's, is none
   * here. It is the one timer React sets on a function it bound (`commitRootWhenReady`).
   */
  const late = JSON.parse(localStorage.getItem('conformance-late') ?? '[]') as string[]
  const throttled = (handler: unknown, timeout: unknown) =>
    typeof handler === 'function' && handler.name.startsWith('bound ') && Number(timeout) > 10 && Number(timeout) <= 300
  const held = new Set<number>()
  page.setTimeout = (handler: unknown, timeout?: unknown, ...args: unknown[]) => {
    const now = throttled(handler, timeout)
    const id = addTimer(handler, now ? 0 : timeout, args, false)
    if (now) held.add(id)
    return id
  }
  page.setInterval = (handler: unknown, timeout?: unknown, ...args: unknown[]) => addTimer(handler, timeout, args, true)
  page.clearTimeout = (id: unknown) => void timers.delete(Number(id))
  page.clearInterval = page.clearTimeout
  page.requestIdleCallback = (callback: IdleRequestCallback) =>
    addTimer(() => callback({ didTimeout: false, timeRemaining: () => 50 }), 0, [], false)
  page.cancelIdleCallback = page.clearTimeout
  page.requestAnimationFrame = (callback: FrameRequestCallback) => {
    const id = ++ids
    frames.set(id, callback)
    return id
  }
  page.cancelAnimationFrame = (id: unknown) => void frames.delete(Number(id))
  Object.defineProperty(performance, 'now', { value: () => now, configurable: true, writable: true })
  const dateNow = () => Math.floor(dateBase + now)
  function VirtualDate(this: unknown, ...args: unknown[]) {
    if (!new.target) return new real.Date(dateNow()).toString()
    return args.length === 0 ? new real.Date(dateNow()) : new (real.Date as any)(...args)
  }
  VirtualDate.prototype = real.Date.prototype
  VirtualDate.now = dateNow
  VirtualDate.parse = real.Date.parse
  VirtualDate.UTC = real.Date.UTC
  page.Date = VirtualDate

  // A smooth scroll runs on the browser's own clock: here every scroll is instant.
  const instant = (options: unknown) =>
    options && typeof options === 'object' && (options as ScrollToOptions).behavior === 'smooth'
      ? { ...options, behavior: 'instant' }
      : options
  for (const owner of [Element.prototype, window] as any[]) {
    for (const name of ['scrollTo', 'scrollBy', 'scrollIntoView']) {
      const own = owner[name]
      if (typeof own !== 'function') continue
      owner[name] = function (this: unknown, first: unknown, ...rest: unknown[]) {
        return own.call(this, instant(first), ...rest)
      }
    }
  }

  /* ---- What the page waits for in real time: fetches, stylesheets and scripts, fonts, pictures ---- */

  let fetching = 0
  page.fetch = (...args: Parameters<typeof fetch>) => {
    fetching += 1
    return real.fetch(...args).finally(() => {
      fetching -= 1
    })
  }
  // oxlint-disable-next-line typescript/unbound-method -- called on its own request below
  const send = XMLHttpRequest.prototype.send
  XMLHttpRequest.prototype.send = function (this: XMLHttpRequest, body?: Document | XMLHttpRequestBodyInit | null) {
    fetching += 1
    this.addEventListener('loadend', () => (fetching -= 1), { once: true })
    return send.call(this, body)
  }
  // What a worker was asked and hasn't answered (watchPage in inPage.ts).
  const asked: ReadonlySet<string> = page.__askedOfWorkers
  let warming = 0
  for (const url of late) {
    warming += 1
    const done = () => (warming -= 1)
    if (!url.endsWith('.css')) {
      import(/* @vite-ignore */ url).then(done, done)
      continue
    }
    const link = document.createElement('link')
    link.rel = 'stylesheet'
    link.href = url
    link.addEventListener('load', done, { once: true })
    link.addEventListener('error', done, { once: true })
    // Its own place is in the head, once there is one.
    document.addEventListener('DOMContentLoaded', () => document.head.append(link), { once: true })
  }
  const loading = new Set<Element>()
  const loads = new MutationObserver((records) => {
    for (const record of records) {
      for (const node of record.addedNodes) {
        if (!(node instanceof HTMLLinkElement || node instanceof HTMLScriptElement)) continue
        if (node instanceof HTMLScriptElement && !node.src) continue
        if (node instanceof HTMLLinkElement && !['stylesheet', 'modulepreload', 'preload'].includes(node.rel)) continue
        loading.add(node)
        const done = () => loading.delete(node)
        node.addEventListener('load', done, { once: true })
        node.addEventListener('error', done, { once: true })
      }
    }
  })
  loads.observe(document, { childList: true, subtree: true })
  /** What the page is still waiting on, in real time; nothing when it can go on. */
  /* a lazy one in the window is on its way too */
  const seen = (image: HTMLImageElement) => {
    const box = image.getBoundingClientRect()
    return box.bottom > 0 && box.right > 0 && box.top < innerHeight && box.left < innerWidth && box.width > 0
  }
  const pictures = () => [...document.images].some((image) => !image.complete && (image.loading !== 'lazy' || seen(image)))
  const waitingOn = () => {
    const why: string[] = []
    if (fetching > 0) why.push('a fetch')
    if (warming > 0) why.push('a module')
    if (asked.size > 0) why.push('a worker')
    for (const element of loading) if (!element.isConnected) loading.delete(element)
    if (loading.size > 0) why.push('a stylesheet or script')
    if (document.fonts.status === 'loading') why.push('a font')
    if (pictures()) why.push('a picture')
    return why
  }

  /* ---- Animations, moved to virtual time ---- */

  interface Track {
    base: number
    at: number
    rate: number
    last: number | null
  }
  const tracks = new Map<Animation, Track>()
  const onDocument = () => document.getAnimations().filter((animation) => animation.timeline === document.timeline)
  const finite = (animation: Animation) => animation.effect?.getComputedTiming().endTime !== Infinity
  const running = () => onDocument().filter((animation) => animation.playState === 'running')
  const timeOf = (animation: Animation) => {
    const time = animation.currentTime
    return typeof time === 'number' ? time : null
  }
  /*
   * Each running animation to where virtual time has it: from where it was when first seen (or last changed by the
   * page), at its rate. A new one is first seen on the frame it starts on, at 0, as a browser starts it.
   */
  // Whether an animation ended in the last frame: the browser says so (`animationend`) as it draws the next, which it
  // draws at 1/60 s whatever else moves, so what hears it (an overlay that goes once it has shut) does so then.
  let ended = false
  const pseudoTargets = new Map<string, { host: Element; pseudo: string }>()
  // What an animation or a transition moved, and what a script set the style of: what can be said to move in place.
  // A script moves a thing's colours where it set a colour, and its size and offsets where it set anything else: a
  // field a script sizes to its words (its `height`) whose words turn another colour at once was painted anew.
  const animated = new Set<string>()
  const coloured = new Set<string>()
  const declared = (style: string | null) => {
    const found = new Map<string, string>()
    for (const declaration of (style ?? '').split(';')) {
      const colon = declaration.indexOf(':')
      if (colon > 0) found.set(declaration.slice(0, colon).trim().toLowerCase(), declaration.slice(colon + 1).trim())
    }
    return found
  }
  const easesColour = (effect: KeyframeEffect) =>
    effect.getKeyframes().some((keyframe) => 'color' in keyframe || 'backgroundColor' in keyframe)
  // Whether a rule sizes or places the element by a custom property a script sets on it: a countdown that is drawn by one
  // (`--left`), in a button whose words change with it, doesn't move the button. One no rule names is taken to.
  const SIZES =
    /^(?:(?:min-|max-)?(?:width|height|inline-size|block-size)|inset.*|top|right|bottom|left|margin.*|padding.*|flex.*|grid.*|gap|(?:row|column)-gap|border.*width|font.*|line-height|zoom)$/
  const namedBy = new Map<string, { selector: string; sizes: boolean }[]>()
  const rulesNaming = (property: string) => {
    const known = namedBy.get(property)
    if (known) return known
    const naming: { selector: string; sizes: boolean }[] = []
    const read = (rules: CSSRuleList) => {
      for (const rule of rules) {
        if (rule instanceof CSSStyleRule && rule.cssText.includes(`var(${property}`)) {
          const uses = [...rule.style].filter((name) => rule.style.getPropertyValue(name).includes(`var(${property}`))
          // A shorthand with a variable in it says nothing of its longhands, and a property made of it may size by that one.
          const sizes =
            uses.length === 0 || uses.some((name) => SIZES.test(name) || name.startsWith('--') || rule.style.getPropertyValue(name) === '')
          naming.push({ selector: rule.selectorText, sizes })
        }
        if ('cssRules' in rule) read(rule.cssRules as CSSRuleList)
      }
    }
    for (const sheet of document.styleSheets) read(sheet.cssRules)
    namedBy.set(property, naming)
    return naming
  }
  const sizedBy = (element: Element, property: string) => {
    if (!property.startsWith('--')) return true
    const naming = rulesNaming(property)
    // Of the element's own, or of what it holds, which it is sized by.
    const own = naming.filter(({ selector }) => {
      const plain = selector.replaceAll(/::[\w-]+/g, '')
      return selector === plain && (element.matches(plain) || element.querySelector(plain) !== null)
    })
    return naming.length === 0 || own.some(({ sizes }) => sizes)
  }
  const seek = () => {
    // Those of what has left the page too, which the document lists no more: they run on to their end, which Storybook
    // waits for once a play is done.
    const left = [...tracks.keys()].filter((animation) => animation.playState === 'running')
    for (const animation of new Set([...onDocument(), ...left])) {
      const effect = animation.effect as KeyframeEffect | null
      if (effect?.target && effect.pseudoElement) {
        const id = `${idOf(effect.target)}${effect.pseudoElement}`
        pseudoTargets.set(id, { host: effect.target, pseudo: effect.pseudoElement })
        animated.add(id)
        coloured.add(id)
      } else if (effect?.target) {
        animated.add(idOf(effect.target))
        // Its colours move where it eases one: words that turn another at once, as a line round them eases, are painted anew.
        if (easesColour(effect)) coloured.add(idOf(effect.target))
      }
      if (animation.playState !== 'running') continue
      const current = timeOf(animation)
      let track = tracks.get(animation)
      if (!track || track.last !== current || track.rate !== animation.playbackRate) {
        track = { base: current ?? 0, at: now, rate: animation.playbackRate, last: null }
        tracks.set(animation, track)
      }
      try {
        animation.currentTime = track.base + (now - track.at) * track.rate
      } catch {
        // One that can't be sought stays where it is.
      }
      track.last = timeOf(animation)
      // Read again: the seek may have ended it.
      if ((animation.playState as AnimationPlayState) === 'finished') ended = true
    }
  }

  /* ---- The story: when it is drawn, what its play does ---- */

  const ofPreview = () => (window as any).__STORYBOOK_PREVIEW__?.currentRender
  // Storybook says what a play threw on its channel alone, and goes on as if it had played (inPage.ts, watchFrames).
  let threw: string | null = null
  let storybookChannel: any
  Object.defineProperty(window, '__STORYBOOK_ADDONS_CHANNEL__', {
    configurable: true,
    get: () => storybookChannel,
    set: (made) => {
      storybookChannel = made
      made?.on?.('playFunctionThrewException', (thrown: any) => (threw ??= String(thrown?.message ?? thrown)))
    },
  })
  // Under capture.ts --plays a story is drawn without its play and its script runs instead (plays.ts): the script is
  // its play, done once it has played, and time holds at the trigger until it has started.
  const scripted = () => (window as any).__playsScripted === true
  const scriptWaits = () => scripted() && (window as any).__scriptStarted !== true
  const playDone = () =>
    scripted() ? (window as any).__played === true : ['finished', 'errored', 'aborted'].includes(String(ofPreview()?.phase ?? ''))
  // Its steps are over once Storybook has gone past playing, though what a script moves for ever keeps it from calling the
  // story finished (`completing`, which waits for that).
  const playOver = () =>
    playDone() || (!scripted() && ['played', 'completing', 'completed', 'afterEach'].includes(String(ofPreview()?.phase ?? '')))
  let drawn = false
  const mounting = new MutationObserver(() => {
    if (drawn || (document.getElementById('storybook-root')?.childElementCount ?? 0) === 0) return
    drawn = true
    mounting.disconnect()
  })
  mounting.observe(document, { childList: true, subtree: true })
  let changes = 0
  // What a script moves these by is read of itself (drawnOf): a row dragged by its transform has no size of its own moved
  // by it, though the layout gives it another margin where it lands.
  const drawnBy = new Set(['transform', 'translate', 'scale', 'rotate', 'opacity', 'visibility', 'z-index'])
  // What Storybook's addons put on the page once a play is done isn't the story's changing: the accessibility addon's
  // filters for how a page is seen, on the body and in it, and the classes the pseudo-states addon stands states in with.
  const plainClasses = (classes: string | null) =>
    (classes ?? '')
      .split(/\s+/)
      .filter((name) => name && !name.startsWith('pseudo-'))
      .join(' ')
  const plainStyle = (style: string | null) => [...declared(style)].filter(([property]) => property !== 'filter').join(';')
  const addons = (node: Node) => node instanceof Element && node.id.startsWith('storybook-') && node.id !== 'storybook-root'
  const ofTheStory = ({ type, target, attributeName, oldValue, addedNodes, removedNodes }: MutationRecord) => {
    if (type === 'attributes' && attributeName === 'class' && target instanceof Element) {
      return plainClasses(oldValue) !== plainClasses(target.getAttribute('class'))
    }
    if (target !== document.body) return true
    if (type === 'attributes' && attributeName === 'style') return plainStyle(oldValue) !== plainStyle(document.body.getAttribute('style'))
    return type !== 'childList' || ![...addedNodes, ...removedNodes].every(addons)
  }
  const changing = new MutationObserver((records) => {
    changes += records.filter(ofTheStory).length
    // What a script sets on an element as it puts it on the page is how it comes, and moves nothing: Radix holds what is
    // mounted open still while it measures it, and says its size.
    const come = records.flatMap(({ addedNodes }) => [...addedNodes])
    for (const record of records) {
      if (record.attributeName !== 'style' || !(record.target instanceof Element)) continue
      if (come.some((node) => node.contains(record.target))) continue
      const [before, after] = [declared(record.oldValue), declared(record.target.getAttribute('style'))]
      for (const property of new Set([...before.keys(), ...after.keys()])) {
        if (before.get(property) === after.get(property)) continue
        if (property === 'color' || property === 'background' || property === 'background-color') coloured.add(idOf(record.target))
        else if (!drawnBy.has(property) && sizedBy(record.target, property)) animated.add(idOf(record.target))
      }
    }
  })
  const interactions: MotionInteraction[] = []
  let hovered: EventTarget | null = null
  const describe = (target: EventTarget | null) => {
    if (!(target instanceof Element) || target === document.body || target === document.documentElement) return 'the page'
    const role = target.getAttribute('role') ?? target.localName
    const text = (target.getAttribute('aria-label') ?? target.textContent ?? '').replace(/\s+/g, ' ').trim()
    return text && text.length <= 60 ? `${role} "${text}"` : role
  }
  // The play's own steps, which Testing Library dispatches; not the browser's, as the mouse move it makes up after a layout.
  const heard = (kind: MotionInteraction['kind']) => (event: Event) => {
    if (start === null || event.isTrusted) return
    if (kind === 'hover') {
      if (event.target === hovered) return
      hovered = event.target
    }
    const key = event instanceof KeyboardEvent ? { key: event.key } : {}
    interactions.push({ t: Math.round((now - start) * 100) / 100, kind, ...key, target: describe(event.target) })
  }
  window.addEventListener('pointerover', heard('hover'), true)
  window.addEventListener('pointerdown', heard('press'), true)
  window.addEventListener('pointerup', heard('release'), true)
  window.addEventListener('keydown', heard('key'), true)

  /* ---- Measuring: every element the story drew, each sample ---- */

  const skip = '.sb-wrapper, #storybook-docs, script, style, noscript, template, link, meta'
  const elementIds = new WeakMap<Element, string>()
  const known = new Map<string, Element>()
  function idOf(element: Element) {
    let id = elementIds.get(element)
    if (!id) {
      id = `e${known.size}`
      elementIds.set(element, id)
      known.set(id, element)
    }
    return id
  }
  const roots = () => {
    const storyRoot = document.getElementById('storybook-root')
    const overlays = [...document.body.children].filter(
      (child) => child !== storyRoot && !child.matches(skip) && ![...child.classList].some((name) => name.startsWith('sb-')),
    )
    return storyRoot ? [storyRoot, ...overlays] : overlays
  }
  interface Raw extends MotionRow {
    /** Its own opacity and transforms, joined: what tells that it moved, rather than something around it. */
    readonly drawn: string
    /** Its own size and offsets: a move too where an animation or a script moved them, not a change of content. */
    readonly laid: string
    /** Its own colours: a move where an animation ran on it or a script set them. */
    readonly colours: string
  }
  const matrixOf = (transform: string): [number, number, number, number, number, number] => {
    if (transform === 'none' || transform === '') return [1, 0, 0, 1, 0, 0]
    const values = transform
      .slice(transform.indexOf('(') + 1, -1)
      .split(',')
      .map(Number)
    if (transform.startsWith('matrix3d')) {
      const at = (index: number) => values[index] ?? 0
      return [at(0), at(1), at(4), at(5), at(12), at(13)]
    }
    const [a = 1, b = 0, c = 0, d = 1, e = 0, f = 0] = values
    return [a, b, c, d, e, f]
  }
  const turnOf = (style: CSSStyleDeclaration, matrix: readonly number[]) => {
    const own = style.rotate === 'none' || style.rotate === '' ? 0 : Number.parseFloat(style.rotate.split(' ').at(-1) ?? '0')
    return (Math.atan2(matrix[1] ?? 0, matrix[0] ?? 1) * 180) / Math.PI + (Number.isFinite(own) ? own : 0)
  }
  // How much its own transform scales it, across and down, where that only scales and moves it.
  const scaledBy = (style: CSSStyleDeclaration, [a = 1, b = 0, c = 0, d = 1]: readonly number[]) => {
    const [sx = 1, sy = sx] = style.scale === 'none' || style.scale === '' ? [] : style.scale.split(' ').map(Number)
    const turned = b !== 0 || c !== 0 || !(style.rotate === 'none' || style.rotate === '')
    return !turned && sx * a > 0 && sy * d > 0 ? { wide: sx * a, tall: sy * d } : null
  }
  /*
   * The box under a transform that only scales and moves, about its origin: painted = origin + scale × (box − origin) +
   * move, all of it in what holds it, which is itself drawn at `around` of its size (a knob in a menu that shrinks away).
   */
  const laidOutOf = (rect: DOMRect, style: CSSStyleDeclaration, matrix: readonly number[], around: { wide: number; tall: number }) => {
    const box = { x: rect.x, y: rect.y, width: rect.width, height: rect.height }
    const [, , , , e = 0, f = 0] = matrix
    const plain = (value: string) => value === 'none' || value === ''
    // Its `translate` and its `scale` of their own, as a list's items have them, apply around its transform.
    const [tx = 0, ty = 0] = plain(style.translate)
      ? []
      : style.translate.split(' ').map((one) => (one.endsWith('px') ? Number.parseFloat(one) : Number.NaN))
    const [sx = 1, sy = sx] = plain(style.scale) ? [] : style.scale.split(' ').map(Number)
    const scaled = scaledBy(style, matrix)
    if (!scaled || Number.isNaN(tx) || Number.isNaN(ty)) return box
    const { wide, tall } = scaled
    const [ox = 0, oy = 0] = style.transformOrigin.split(' ').map((one) => Number.parseFloat(one))
    return {
      x: rect.x - around.wide * (ox * (1 - wide) + tx + sx * e),
      y: rect.y - around.tall * (oy * (1 - tall) + ty + sy * f),
      width: rect.width / wide,
      height: rect.height / tall,
    }
  }
  const drawnOf = (style: CSSStyleDeclaration) => [style.opacity, style.transform, style.translate, style.scale, style.rotate].join('|')
  const laidOf = (style: CSSStyleDeclaration) =>
    [style.width, style.height, style.marginLeft, style.marginTop, style.left, style.top].join('|')
  const coloursOf = (style: CSSStyleDeclaration) => [style.color, style.backgroundColor].join('|')
  const measure = () => {
    const out = new Map<string, Raw>()
    const visit = (element: Element, opacity: number, around: { wide: number; tall: number }) => {
      if (element.matches(skip)) return
      const style = getComputedStyle(element)
      if (style.display === 'none') return
      // What a long list leaves out until it nears the screen (`content-visibility: auto`) isn't drawn.
      if (style.display !== 'contents' && !element.checkVisibility({ contentVisibilityAuto: true })) return
      const own = Number.parseFloat(style.opacity)
      const effective = opacity * (Number.isFinite(own) ? own : 1)
      let within = around
      if (style.display !== 'contents') {
        const rect = element.getBoundingClientRect()
        const matrix = matrixOf(style.transform)
        out.set(idOf(element), {
          box: { x: rect.x, y: rect.y, width: rect.width, height: rect.height },
          laidOut: laidOutOf(rect, style, matrix, around),
          opacity: effective,
          rotate: turnOf(style, matrix),
          matrix,
          color: style.color,
          background: style.backgroundColor,
          drawn: drawnOf(style),
          laid: laidOf(style),
          colours: coloursOf(style),
        })
        const scaled = scaledBy(style, matrix)
        if (scaled) within = { wide: around.wide * scaled.wide, tall: around.tall * scaled.tall }
      }
      for (const child of element.children) visit(child, effective, within)
      for (const child of element.shadowRoot?.children ?? []) visit(child, effective, within)
    }
    for (const root of roots()) visit(root, 1, { wide: 1, tall: 1 })
    for (const [id, { host, pseudo }] of pseudoTargets) {
      const hostRow = elementIds.has(host) ? out.get(idOf(host)) : undefined
      if (!hostRow) continue
      const style = getComputedStyle(host, pseudo)
      if (style.content === 'none' || style.display === 'none') continue
      const own = Number.parseFloat(style.opacity)
      const matrix = matrixOf(style.transform)
      out.set(id, {
        box: null,
        laidOut: null,
        opacity: hostRow.opacity * (Number.isFinite(own) ? own : 1),
        rotate: turnOf(style, matrix),
        matrix,
        color: style.color,
        background: style.backgroundColor,
        drawn: drawnOf(style),
        laid: laidOf(style),
        colours: coloursOf(style),
      })
    }
    return out
  }

  /* ---- The pump: virtual time, moved on only when the page has nothing to do now ---- */

  let start: number | null = null
  let sampleTimes: number[] = []
  const samples: Map<string, Raw>[] = []
  let rest: Map<string, Raw> | null = null
  let phase: 'before' | 'window' | 'settling' | 'held' | 'done' = 'before'
  let settled = false
  let settleUntil = 0
  let infinite = 0
  let error: string | null = null
  const impatient = new Set<string>()
  let finish: () => void = () => undefined
  const finished = new Promise<void>((resolve) => (finish = resolve))

  const nextSample = () => {
    if (start === null || phase !== 'window') return null
    const index = samples.length
    if (index < plan.times.length) return start + (plan.times[index] ?? 0)
    const last = plan.times.at(-1) ?? 0
    return start + last + (index - plan.times.length + 1) * plan.every
  }
  // Done: the play has finished and no finite animation runs. Still: done, and no frame is asked for and nothing
  // changed since the last look. The window waits for still; settling only for done, as a loop that draws may never end.
  // The body's own easing is Storybook's: its background fades to the story's once the play is done.
  const ofTheBody = ({ effect }: Animation) =>
    effect instanceof KeyframeEffect && (effect.target === document.body || effect.target === document.documentElement)
  const done = () => playDone() && !running().some((animation) => finite(animation) && !ofTheBody(animation))
  // Storybook calls a play of its own done once nothing runs but a stylesheet's endless animations
  // (`waitForAnimations`), so a story whose component starts one itself (the light's drift) is never still. Nor is it
  // where its script is what plays.
  const drifts = () => scripted() && running().some((animation) => !finite(animation) && !(animation instanceof CSSAnimation))
  const still = () => done() && !drifts() && frames.size === 0 && changes === 0
  const frame = (time: number) => {
    now = time
    ended = false
    seek()
    const callbacks = [...frames.values()]
    frames.clear()
    for (const callback of callbacks) {
      try {
        callback(now)
      } catch (thrown) {
        report(thrown)
      }
    }
    seek()
    if (phase === 'window' && now === nextSample()) {
      samples.push(measure())
      sampleTimes.push(Math.round((now - start!) * 100) / 100)
      if (plan.hold !== undefined && now - start! >= plan.hold - 0.001) {
        phase = 'held'
        return
      }
      const past = samples.length >= plan.times.length
      if (past && still()) {
        settled = true
        phase = 'settling'
      } else if ((nextSample() ?? Infinity) > start! + plan.cap) phase = 'settling'
      changes = 0
      if (phase === 'settling') settleUntil = now + plan.cap
    }
  }
  /** The next time something happens: a frame (when one is needed, or a sample is due) or a timer. */
  const next = (): { time: number; frame: boolean } | null => {
    const timer = nextTimer()
    const animating = phase === 'window' ? running().length > 0 : running().some(finite)
    const sample = nextSample()
    let frameAt: number | null = null
    if (frames.size > 0 || animating || ended) {
      frameAt = start !== null && phase === 'window' ? start + Math.floor((now - start) / plan.frame + 1) * plan.frame : now + plan.frame
      // Floating point: a frame a hair after `now` is the one after it.
      if (frameAt - now < 0.001) frameAt += plan.frame
    }
    if (sample !== null && (frameAt === null || sample <= frameAt)) frameAt = sample
    if (timer && (frameAt === null || timer.due < frameAt)) return { time: timer.due, frame: false }
    return frameAt === null ? null : { time: frameAt, frame: true }
  }

  const settle = async () => {
    for (let round = 0; round < 8; round += 1) {
      const left = running()
      if (left.length === 0) break
      for (const animation of left) {
        if (finite(animation)) {
          try {
            animation.finish()
          } catch {
            // One that can't finish stays where it is.
          }
        } else {
          infinite += 1
          animation.pause()
          animation.currentTime = 0
        }
      }
      await realFrame()
      await realFrame()
    }
    await realFrame()
    rest = measure()
  }

  const pump = async () => {
    let waitedSince: number | null = null
    const began = real.now()
    for (;;) {
      if (phase === 'held') {
        changing.disconnect()
        await realFrame()
        rest = measure()
        finish()
        return
      }
      if (phase === 'before' && drawn && start === null) {
        // The trigger: the first frame after the story is drawn, at the time it was drawn, its pictures loaded and its
        // code coloured, however long they take.
        for (const since = real.now(); (pictures() || asked.size > 0) && real.now() - since < plan.patience;) await realSleep(10)
        // What stands in for a view gives way to it: its module is there, and React asks for it again. No other timer
        // runs before the trigger: what the play waits on is after it.
        if (late.length > 0 || held.size > 0) {
          for (const since = real.now(); real.now() - since < 200;) {
            for (const id of held) {
              held.delete(id)
              const timer = timers.get(id)
              if (timer) fire(timer)
            }
            await task()
          }
        }
        await realIdle()
        start = now
        phase = 'window'
        changing.observe(document.body, { attributes: true, attributeOldValue: true, childList: true, subtree: true, characterData: true })
        await new Promise<void>((resolve) =>
          real.frame(() => {
            frame(now)
            resolve()
          }),
        )
        continue
      }
      const timer = nextTimer()
      if (timer && timer.due <= now) {
        await task()
        fire(timer)
        continue
      }
      const why = waitingOn()
      if (why.length > 0) {
        waitedSince ??= real.now()
        if (real.now() - waitedSince < plan.patience) {
          await realSleep(10)
          continue
        }
        for (const one of why) impatient.add(one)
      }
      waitedSince = null
      await realIdle()
      if ((nextTimer()?.due ?? Infinity) <= now) continue
      if (phase === 'window' && scriptWaits()) {
        await realFrame()
        continue
      }
      if (phase === 'settling' && (done() || now >= settleUntil)) {
        changing.disconnect()
        await settle()
        phase = 'done'
        finish()
        return
      }
      if (phase === 'before') {
        /*
         * Until the story is drawn, time holds at 0, so what the page set going while it loaded (a timer, an
         * animation) is as far from the trigger however long loading took. Frames are drawn, at 0, for what asks for
         * them; a page that waits on a timer to draw at all gets it, late and said so, once patience runs out.
         */
        const timer = nextTimer()
        if (frames.size === 0 && timer && real.now() - began > plan.patience) {
          impatient.add('a timer before the story was drawn')
          now = timer.due
          continue
        }
        await new Promise<void>((resolve) =>
          real.frame(() => {
            if (frames.size > 0) frame(now)
            resolve()
          }),
        )
        continue
      }
      const upcoming = next()
      if (!upcoming) {
        await realFrame()
        continue
      }
      if (upcoming.frame) {
        await new Promise<void>((resolve) =>
          real.frame(() => {
            frame(upcoming.time)
            resolve()
          }),
        )
      } else {
        // Nothing to draw between: time goes straight on to the timer, but no faster than the browser draws.
        await realFrame()
        now = upcoming.time
      }
    }
  }
  pump().catch((thrown: unknown) => {
    error = thrown instanceof Error ? (thrown.stack ?? thrown.message) : String(thrown)
    phase = 'done'
    finish()
  })

  /* ---- What the capture asks of it ---- */

  // Its own name: its data-part, its test id, or its CSS module class as the kit wrote it (`indicator` of `indicator_Lxjj4`).
  const nameOf = (element: Element) => {
    const named = element.getAttribute('data-part') ?? element.getAttribute('data-testid')
    if (named) return named
    for (const name of element.classList) {
      const local = name.match(/^(.+)_[\w-]{5}$/)
      if (local) return local[1]!
    }
    return null
  }
  // A part: its own name, or, with none, its role or tag under the nearest named ancestor's (`card div`).
  const partOf = (element: Element) => {
    const own = nameOf(element)
    if (own) return own
    const what = element.getAttribute('role') ?? element.localName
    for (let at = element.parentElement; at; at = at.parentElement) {
      const above = nameOf(at)
      if (above) return `${above} ${what}`
    }
    return what
  }
  // A colour as #rrggbb (#rrggbbaa when not opaque), whatever space its style wrote it in: painted, then read back.
  const ink = document.createElement('canvas')
  ink.width = 1
  ink.height = 1
  const inkContext = ink.getContext('2d', { willReadFrequently: true })!
  const hexes = new Map<string, string>()
  const hexOf = (color: string) => {
    const known = hexes.get(color)
    if (known) return known
    inkContext.clearRect(0, 0, 1, 1)
    inkContext.fillStyle = '#000'
    inkContext.fillStyle = color
    inkContext.fillRect(0, 0, 1, 1)
    const [r = 0, g = 0, b = 0, a = 0] = inkContext.getImageData(0, 0, 1, 1).data
    const two = (value: number) => value.toString(16).padStart(2, '0')
    const hex = `#${two(r)}${two(g)}${two(b)}${a < 255 ? two(a) : ''}`
    hexes.set(color, hex)
    return hex
  }
  const plain = (raw: Raw): MotionRow => ({
    box: raw.box,
    laidOut: raw.laidOut,
    opacity: raw.opacity,
    rotate: raw.rotate,
    matrix: raw.matrix,
    color: hexOf(raw.color),
    background: hexOf(raw.background),
  })
  page.__conformanceMotion = {
    played: playOver,
    finished: async (): Promise<MotionOutcome> => {
      await finished
      return {
        started: start !== null,
        trigger: ofPreview()?.story?.playFunction ? 'play' : 'mount',
        times: sampleTimes,
        settled,
        infinite,
        impatient: [...impatient],
        interactions,
        threw,
        error,
      }
    },
    /*
     * What moved: each element or pseudo-element whose own opacity or transforms changed between two samples, or
     * between a sample and where it rests, or whose size, offsets or colours did as an animation, a transition or a
     * script moved them (a label that grows because its words changed hasn't moved). What only moves with something
     * around it (a menu's items as the menu grows) doesn't, so only what moves is named. Each still in the page is
     * marked for DevTools to find its node.
     */
    items: (): MotionItem[] => {
      const restRows = rest ?? new Map<string, Raw>()
      const ids = new Set<string>()
      for (const sample of samples) for (const id of sample.keys()) ids.add(id)
      const moved = [...ids].filter((id) => {
        const drawn = new Set<string>()
        const laid = new Set<string>()
        const colours = new Set<string>()
        for (const sample of [...samples, restRows]) {
          const row = sample.get(id)
          if (row) {
            drawn.add(row.drawn)
            laid.add(row.laid)
            // As painted: a colour written another way (`color(srgb …)` before a transition, `oklab(…)` after it) hasn't moved.
            colours.add(row.colours.split('|').map(hexOf).join('|'))
          }
        }
        return drawn.size > 1 || (laid.size > 1 && animated.has(id)) || (colours.size > 1 && coloured.has(id))
      })
      const counted = new Map<string, number>()
      const items: MotionItem[] = []
      for (const id of moved) {
        const [elementId = id, pseudo = ''] = id.split(/(?=::)/)
        const element = known.get(elementId)!
        const rows = samples.map((sample) => {
          const row = sample.get(id)
          return row ? plain(row) : null
        })
        const resting = restRows.get(id)
        const last = rows.findLast((row) => row !== null)
        if (!last) continue
        // Nothing to see move: out of sight the whole while (a radio's own input under the switch drawn for it), or
        // the box Radix places what floats with, which has no counterpart and follows where what it holds is put.
        if (rows.every((row) => row === null || row.opacity === 0)) continue
        if (element.hasAttribute('data-radix-popper-content-wrapper')) continue
        let part = `${partOf(element)}${pseudo}`
        const seen = (counted.get(part) ?? 0) + 1
        counted.set(part, seen)
        if (seen > 1) part = `${part}#${seen}`
        const mark = items.length
        const stays = resting !== undefined && element.isConnected
        if (stays && !pseudo) element.setAttribute('data-conformance-motion', String(mark))
        const gone = { ...last, box: last.laidOut, opacity: 1, rotate: 0, matrix: [1, 0, 0, 1, 0, 0] as const }
        items.push({ mark, part, what: `${describe(element)}${pseudo}`, stays, rows, rest: resting ? plain(resting) : gone })
      }
      return items
    },
    unmark: () => {
      for (const marked of document.querySelectorAll('[data-conformance-motion]')) marked.removeAttribute('data-conformance-motion')
    },
  }
}

/** Waits for the clock's window to end and everything to settle (virtualClock), and says how it went. */
export const motionFinished = () => (window as any).__conformanceMotion.finished() as Promise<MotionOutcome>

/** What moved while the clock ran, each still in the page marked for DevTools. */
export const motionItems = () => (window as any).__conformanceMotion.items() as MotionItem[]

/** Whether the story's play is done, where it has one. */
export const motionPlayed = () => (window as any).__conformanceMotion.played() as boolean

export const unmarkMotion = () => {
  ;(window as any).__conformanceMotion.unmark()
}
