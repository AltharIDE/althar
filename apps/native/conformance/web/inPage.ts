/*
 * What the capture runs inside a story's page. Playwright sends each function as its source, so each stands alone:
 * no imports, nothing from the module around it, and only plain data in and out.
 */

/* oxlint-disable typescript/no-explicit-any -- Storybook's preview and the page's own globals have no types here */

interface Ltrb {
  left: number
  top: number
  right: number
  bottom: number
}

/** Where generated content paints its words, from its box's left and top. */
interface Ink {
  readonly left: number
  readonly top: number
  readonly width: number
  readonly height: number
}

/** A painted piece of a field (its value or placeholder) or of generated content, measured through DevTools. */
export interface ExtraPiece {
  readonly mark: number
  /** `before` or `after` for generated content; `field` for a field's own text. */
  readonly where: 'before' | 'after' | 'field'
  readonly text: string
  readonly rects: readonly Ltrb[]
  /** Generated content's ink as its style gives it; a field's is read from the field. */
  readonly color?: string
  /** A field's placeholder, painted in its own colour, rather than its value. */
  readonly placeholder?: boolean
}

export interface Line {
  readonly text: string
  readonly box: { x: number; y: number; width: number; height: number }
  readonly color?: string
}

/*
 * Has every picture load as one a person waits for does, before any of the page's scripts run, so a story whose
 * pictures ease in does in every capture. A picture is complete to the page once a load of it was heard, not as soon
 * as the browser has it: one in its memory cache may be complete as it mounts in one capture and not in the next.
 */
export const loadPictures = () => {
  const heard = new Set<string>()
  const complete = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, 'complete')!
  document.addEventListener(
    'load',
    ({ target }) => {
      if (target instanceof HTMLImageElement) heard.add(target.currentSrc)
    },
    true,
  )
  Object.defineProperty(HTMLImageElement.prototype, 'complete', {
    configurable: true,
    get(this: HTMLImageElement) {
      return (complete.get!.call(this) as boolean) && (this.naturalWidth === 0 || heard.has(this.currentSrc))
    },
  })
}

/*
 * Counts the frames the page asks for, before any of its scripts run: a page that keeps asking, frame after frame, is
 * animating from script, which settling Web Animations can't stop. The page's own frames are counted; the capture
 * waits on the browser's, which it keeps aside.
 */
export const watchFrames = () => {
  const frame = window.requestAnimationFrame.bind(window)
  const watch = { requested: 0, frame, animated: 0, looped: 0, threw: null as string | null }
  ;(window as any).__conformance = watch
  // What a play threw: Storybook says so on its channel alone, and goes on as if it had played.
  let channel: any
  Object.defineProperty(window, '__STORYBOOK_ADDONS_CHANNEL__', {
    configurable: true,
    get: () => channel,
    set: (made) => {
      channel = made
      made?.on?.('playFunctionThrewException', (error: any) => (watch.threw ??= String(error?.message ?? error)))
    },
  })
  /*
   * Whether the story moved, for the motion capture to know it has something to sample: an animation or a transition
   * of the story's own (in #storybook-root or what it put over the page, not Storybook's own), or, once it is drawn,
   * a frame asked for from inside a frame, as a loop that draws does.
   */
  let drawn = false
  const drawing = new MutationObserver(() => {
    drawn = (document.getElementById('storybook-root')?.childElementCount ?? 0) > 0
    if (!drawn) return
    performance.mark('conformance-drawn')
    drawing.disconnect()
  })
  drawing.observe(document, { childList: true, subtree: true })
  const ours = (target: unknown) => {
    if (!(target instanceof Element) || target === document.body || target === document.documentElement) return false
    let top = target
    while (top.parentElement && top.parentElement !== document.body) top = top.parentElement
    return top.parentElement === document.body && !top.matches('.sb-wrapper, #storybook-docs, [class^="sb-"], [class*=" sb-"]')
  }
  for (const type of ['animationstart', 'transitionrun']) {
    window.addEventListener(type, (event) => (watch.animated += ours(event.target) ? 1 : 0), true)
  }
  // oxlint-disable-next-line typescript/unbound-method -- called on its own element below
  const animate = Element.prototype.animate
  Element.prototype.animate = function (this: Element, keyframes, options) {
    if (ours(this)) watch.animated += 1
    return animate.call(this, keyframes, options)
  }
  let inFrame = false
  window.requestAnimationFrame = (callback) => {
    watch.requested += 1
    if (drawn && inFrame) watch.looped += 1
    return frame((time) => {
      inFrame = true
      try {
        callback(time)
      } finally {
        inFrame = false
      }
    })
  }
}

/**
 * Keeps, for the motion capture's page, the modules and styles that came once the story was drawn (`warm` in
 * motionInPage.ts): a view the app loads when it is first opened.
 */
export const keepLateModules = () => {
  const drawn = performance.getEntriesByName('conformance-drawn')[0]?.startTime ?? Infinity
  const late = (performance.getEntriesByType('resource') as PerformanceResourceTiming[])
    .filter(({ name, startTime }) => startTime >= drawn && /\.(js|css)$/.test(new URL(name).pathname) && !name.includes('worker'))
    .map(({ name }) => name)
  localStorage.setItem('conformance-late', JSON.stringify(late))
}

/** How many signs of motion the story gave (watchFrames): none means there is nothing for the motion capture to sample. */
export const movedSoFar = () => {
  const { animated, looped } = (window as any).__conformance as { animated: number; looped: number }
  // Two frames, each asked for in the last, are a story's own; one is as likely Storybook's.
  return animated + (looped >= 2 ? looped : 0)
}

/*
 * A window that isn't the one in front (the `inactive` variant): the page is told it hasn't focus, as a window
 * behind another is, and hears the blur that a window losing focus hears (readying it is `blurWindow`).
 */
export const windowBehind = () => {
  Document.prototype.hasFocus = () => false
}

export const blurWindow = () => {
  window.dispatchEvent(new FocusEvent('blur'))
}

/** Whether something in the page has focus, and whether it shows its ring. */
export const focusShown = () => {
  const active = document.activeElement
  const away = !active || active === document.body || active === document.documentElement
  return { away, visible: !away && active.matches(':focus-visible') }
}

/** How Storybook's render of the story ended (`finished`, `errored` or `aborted`), or null while it hasn't. */
export const renderPhase = (storyId: string) => {
  const showing = document.body.classList
  if (showing.contains('sb-show-errordisplay') || showing.contains('sb-show-nopreview')) return 'errored'
  const render = (window as any).__STORYBOOK_PREVIEW__?.currentRender
  if (!render || render.id !== storyId) return null
  const phase = String(render.phase ?? '')
  return ['finished', 'errored', 'aborted'].includes(phase) ? phase : null
}

/*
 * What both captures need of a page from its start: its pictures' styles as they come, and what a worker was asked and hasn't answered (the syntax colours): by the id asked under, until an answer that isn't
 * said to be one of several (`done: false`), or it is told to drop it.
 */
export const watchPage = () => {
  const page = window as any
  // A picture takes longer than a frame to load for a person, and none at all here, where it is part of the page: its
  // style is read as it was put there, so what its load eases (`[data-state='loading']`) always eases.
  new MutationObserver((records) => {
    for (const { addedNodes } of records)
      for (const node of addedNodes)
        if (node instanceof Element)
          for (const image of node.matches('img') ? [node] : node.querySelectorAll('img')) void getComputedStyle(image).opacity
  }).observe(document, { childList: true, subtree: true })
  const asked: Set<string> = (page.__askedOfWorkers = new Set<string>())
  let workers = 0
  page.Worker = class extends Worker {
    readonly #name = (workers += 1)
    constructor(url: string | URL, given?: WorkerOptions) {
      super(url, given)
      this.addEventListener('message', ({ data }) => {
        if (data?.done !== false) asked.delete(`${this.#name} ${data?.id}`)
      })
      this.addEventListener('error', () => {
        for (const one of asked) if (one.startsWith(`${this.#name} `)) asked.delete(one)
      })
    }
    override postMessage(message: any, ...rest: any[]) {
      const id = `${this.#name} ${message?.id}`
      if (message?.type === 'drop') asked.delete(id)
      else asked.add(id)
      super.postMessage(message, ...(rest as []))
    }
  }
}

/** What the story's play threw, where it did (watchFrames). */
export const playThrew = () => (window as any).__conformance.threw as string | null

/** Storybook's own words for a story that threw, as its error display shows them. */
export const shownError = () => {
  const message = document.querySelector('#error-message')?.textContent ?? ''
  const stack = document.querySelector('#error-stack')?.textContent ?? ''
  const shown = document.body.classList.contains('sb-show-errordisplay')
  const missing = document.body.classList.contains('sb-show-nopreview')
  return { shown, missing, text: [message, stack].filter(Boolean).join('\n\n') }
}

/** Waits for the story's fonts, pictures and workers, so nothing is measured or shot in a fallback face or half drawn. */
export const loaded = async (timeout: number) => {
  const pictures = [...document.images].map((image) => (image.complete ? null : image.decode().catch(() => null)))
  // Code is coloured by a worker, whose answer eases in once it comes.
  const answered = async () => {
    const asked = (window as any).__askedOfWorkers as ReadonlySet<string>
    while (asked.size > 0) await new Promise((resolve) => setTimeout(resolve, 10))
  }
  // A recording's poster is made of its first frame, and drawn once it is; one still on its way for good is left at that.
  const posters = async () => {
    for (let waited = 0; waited < 500 && document.querySelector('span[data-state="loading"]') !== null; waited += 10)
      await new Promise((resolve) => setTimeout(resolve, 10))
  }
  // A diagram is drawn in the page by a module fetched for it, and takes the place of its source once it is.
  const drawn = async () => {
    while (document.querySelector('[data-drawing]') !== null) await new Promise((resolve) => setTimeout(resolve, 10))
  }
  await Promise.race([
    Promise.all([document.fonts.ready, answered(), drawn(), posters(), ...pictures]),
    new Promise((resolve) => setTimeout(resolve, timeout)),
  ])
  return document.fonts.status === 'loaded' && [...document.images].every((image) => image.complete)
}

/*
 * Brings every animation to where it rests: a finite one is finished (a transition, an entrance, the page's own
 * background fading in), an infinite one paused at its start. Finishing one can start another (an entrance that ends
 * and hands over to the next), so it goes round until nothing runs. Then a page still asking for frames from script
 * is given a moment to stop; one that doesn't is animating on its own and isn't settled.
 */
export const settle = async ({ rounds, scriptWait }: { rounds: number; scriptWait: number }) => {
  const watch = (window as any).__conformance as { requested: number; frame: (callback: () => void) => number }
  const frame = () => new Promise<void>((resolve) => watch.frame(() => resolve()))
  const paused = new Set<Animation>()
  const running = () => document.getAnimations().filter((animation) => animation.playState === 'running')
  const step = () => {
    for (const animation of running()) {
      const end = animation.effect?.getComputedTiming().endTime
      if (end === Infinity) {
        animation.pause()
        animation.currentTime = 0
        // Held there: the light sets its drift going again as its window takes the focus, which it does as it is read.
        animation.play = () => undefined
        paused.add(animation)
        continue
      }
      try {
        animation.finish()
      } catch {
        // One on a scroll timeline, or at a rate of 0, has no end to go to; it stays where it is.
      }
    }
  }
  let still = false
  for (let round = 0; round < rounds && !still; round += 1) {
    step()
    await frame()
    await frame()
    still = running().length === 0
  }
  const asking = async () => {
    const before = watch.requested
    await frame()
    await frame()
    await frame()
    return watch.requested - before >= 3
  }
  let looping = await asking()
  const until = performance.now() + scriptWait
  while (looping && performance.now() < until) {
    step()
    looping = await asking()
  }
  step()
  // Held as styles: a paused animation is painted by the compositor, now and then from before its pause.
  const rules: string[] = []
  for (const animation of paused) {
    const effect = animation.effect
    if (animation.playState !== 'paused' || !(effect instanceof KeyframeEffect) || effect.target === null) continue
    const { target, pseudoElement } = effect
    if (pseudoElement === null) {
      try {
        animation.commitStyles()
        animation.cancel()
      } catch {
        // Of an element that isn't drawn.
      }
      continue
    }
    // A pseudo-element has no style of its own to write to: a rule has all its animations' properties.
    const now = getComputedStyle(target, pseudoElement)
    const moved = target
      .getAnimations({ subtree: true })
      .map((one) => one.effect)
      .filter((one): one is KeyframeEffect => one instanceof KeyframeEffect && one.target === target && one.pseudoElement === pseudoElement)
      .flatMap((one) => one.getKeyframes().flatMap((keyframe) => Object.keys(keyframe)))
      .filter((name) => !['offset', 'computedOffset', 'easing', 'composite'].includes(name))
      .map((name) => name.replaceAll(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`))
    const held = [...new Set(moved)].map((name) => `${name}: ${now.getPropertyValue(name)} !important;`)
    target.setAttribute(`data-held-${rules.length}`, '')
    rules.push(`[data-held-${rules.length}]${pseudoElement} { animation: none !important; ${held.join(' ')} }`)
  }
  if (rules.length > 0) document.head.append(Object.assign(document.createElement('style'), { textContent: rules.join('\n') }))
  await frame()
  await frame()
  return { settled: still && !looping && running().length === 0, infinite: paused.size, looping }
}

/*
 * The story's layout, and the box of what it drew: the union of its top-level elements' border boxes. The preview
 * wraps every story in a `.ch-root` (the kit's type, .storybook/preview.tsx), which is the frame and not the story,
 * so it is looked through, as is anything laid out as `display: contents`.
 */
export const describeStory = () => {
  const render = (window as any).__STORYBOOK_PREVIEW__?.currentRender
  const fromBody = ['padded', 'centered', 'fullscreen'].find((one) => document.body.classList.contains(`sb-main-${one}`))
  const layout = String(render?.story?.parameters?.layout ?? fromBody ?? 'padded')
  const storyRoot = document.getElementById('storybook-root')!
  const tops = (element: Element): Element[] =>
    [...element.children].flatMap((child) =>
      (child.classList.contains('ch-root') && element === storyRoot) || getComputedStyle(child).display === 'contents'
        ? tops(child)
        : [child],
    )
  const boxes = tops(storyRoot)
    .filter((element) => element.checkVisibility())
    .map((element) => element.getBoundingClientRect())
    .filter((box) => box.width > 0 || box.height > 0)
  let root = { x: 0, y: 0, width: 0, height: 0 }
  if (boxes.length > 0) {
    const left = Math.min(...boxes.map((box) => box.left))
    const top = Math.min(...boxes.map((box) => box.top))
    const right = Math.max(...boxes.map((box) => box.right))
    const bottom = Math.max(...boxes.map((box) => box.bottom))
    root = { x: left, y: top, width: right - left, height: bottom - top }
  } else {
    const box = storyRoot.getBoundingClientRect()
    root = { x: box.left, y: box.top, width: 0, height: 0 }
  }
  return { layout, root }
}

/*
 * Marks what DevTools must find in the page's tree: what paints text that isn't a text node of the page (generated
 * content, such as a `·` between two words, and a field's value or placeholder, which live in the browser's own
 * shadow tree), marked `data-conformance` with an index; and each overlay, marked `data-conformance-layer` with its
 * number. readTexts takes the marks off.
 *
 * An overlay is what floats over the page: what's portalled to the end of <body> (Radix's dialogs, menus, popovers
 * and tooltips), anything Radix positions over the page (its popper's wrapper), an open <dialog> or popover, and a
 * dialog, menu, listbox or tooltip laid out absolutely or fixed where it is. They're numbered in the order they come
 * in the document, which is the order they opened.
 */
export const markForDevTools = () => {
  const skip = '.sb-wrapper, #storybook-docs, script, style, noscript, template'
  const generated: { mark: number; where: 'before' | 'after'; text: string; color: string; ink?: Ink }[] = []
  /*
   * Where generated content laid out as a box of its own (a flex row's item, a badge) paints its words in that box:
   * DevTools gives only the box, its padding, its line's height and the spaces it keeps in it, and a Text is its
   * words. From the box's left and its middle, as its font measures them; none where they may wrap or be scaled.
   */
  const pen = document.createElement('canvas').getContext('2d')!
  const inkOf = (style: CSSStyleDeclaration, text: string): Ink | undefined => {
    if (style.display === 'inline' || style.transform !== 'none' || style.lineHeight === 'normal') return undefined
    const px = (value: string) => Number.parseFloat(value) || 0
    const line =
      px(style.height) -
      (style.boxSizing === 'border-box'
        ? px(style.paddingTop) + px(style.paddingBottom) + px(style.borderTopWidth) + px(style.borderBottomWidth)
        : 0)
    if (line > px(style.lineHeight) * 1.5) return undefined
    pen.font = `${style.fontStyle} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`
    pen.letterSpacing = style.letterSpacing === 'normal' ? '0px' : style.letterSpacing
    const kept = style.whiteSpace.startsWith('pre') || style.whiteSpace === 'break-spaces' ? text : text.trim()
    const spaces = kept.length - kept.trimStart().length
    const measured = pen.measureText(kept.trim())
    const lead = spaces === 0 ? 0 : pen.measureText(kept.slice(0, spaces)).width
    const inner =
      px(style.width) -
      (style.boxSizing === 'border-box'
        ? px(style.paddingLeft) + px(style.paddingRight) + px(style.borderLeftWidth) + px(style.borderRightWidth)
        : 0)
    const room = Math.max(0, inner - pen.measureText(kept).width)
    const aligned = style.textAlign === 'center' ? room / 2 : ['right', 'end'].includes(style.textAlign) ? room : 0
    return {
      left: px(style.borderLeftWidth) + px(style.paddingLeft) + aligned + lead,
      top:
        px(style.borderTopWidth) + px(style.paddingTop) + line / 2 - (measured.fontBoundingBoxAscent + measured.fontBoundingBoxDescent) / 2,
      width: measured.width,
      height: measured.fontBoundingBoxAscent + measured.fontBoundingBoxDescent,
    }
  }
  const fields: { mark: number; password: boolean }[] = []
  const unpainted = new Set(['hidden', 'checkbox', 'radio', 'range', 'color', 'file', 'image'])
  const alphaOf = (color: string) => {
    if (color === 'transparent') return 0
    const slash = color.match(/\/\s*([\d.]+)(%?)\s*\)$/)
    if (slash) return Number.parseFloat(slash[1]!) / (slash[2] ? 100 : 1)
    const rgba = color.match(/^rgba\([^,]+,[^,]+,[^,]+,\s*([\d.]+)\)$/)
    return rgba ? Number.parseFloat(rgba[1]!) : 1
  }
  // A content value as the text it paints, where it is only strings and attributes; a counter or a picture is not text.
  const contentText = (content: string, host: Element) => {
    let text = ''
    let rest = content.trim()
    while (rest.length > 0) {
      const quoted = rest.match(/^"((?:[^"\\]|\\.)*)"\s*/)
      const attribute = rest.match(/^attr\(\s*([\w-]+)\s*\)\s*/)
      if (quoted) {
        text += quoted[1]!.replace(/\\(.)/g, '$1')
        rest = rest.slice(quoted[0].length)
      } else if (attribute) {
        text += host.getAttribute(attribute[1]!) ?? ''
        rest = rest.slice(attribute[0].length)
      } else return null
    }
    return text
  }
  const transform = (text: string, how: string) =>
    how === 'uppercase' ? text.toUpperCase() : how === 'lowercase' ? text.toLowerCase() : text
  let mark = 0
  const visit = (element: Element) => {
    if (element.matches(skip)) return
    const own = getComputedStyle(element)
    if (own.display !== 'contents' && !element.checkVisibility({ opacityProperty: true })) return
    let marked = false
    const markIt = () => {
      if (!marked) element.setAttribute('data-conformance', String(mark))
      marked = true
    }
    for (const where of ['before', 'after'] as const) {
      const style = getComputedStyle(element, `::${where}`)
      if (style.content === 'none' || style.content === 'normal' || style.display === 'none') continue
      const text = contentText(style.content, element)
      if (text === null || !/\S/.test(text)) continue
      if (style.visibility !== 'visible' || style.opacity === '0' || alphaOf(style.webkitTextFillColor) === 0) continue
      markIt()
      const said = transform(text, style.textTransform)
      const ink = inkOf(style, said)
      generated.push({ mark, where, text: said, color: style.webkitTextFillColor, ...(ink ? { ink } : {}) })
    }
    const tag = element.localName
    if (
      own.visibility === 'visible' &&
      (tag === 'textarea' || tag === 'select' || (tag === 'input' && !unpainted.has((element as HTMLInputElement).type)))
    ) {
      markIt()
      fields.push({ mark, password: tag === 'input' && (element as HTMLInputElement).type === 'password' })
    }
    if (marked) mark += 1
    for (const child of element.children) visit(child)
  }
  visit(document.body)

  // The page's own part: a story's, or the app's window.
  const storyRoot = document.getElementById('storybook-root') ?? document.getElementById('root')
  const floating = (element: Element) => {
    const position = getComputedStyle(element).position
    return position === 'absolute' || position === 'fixed'
  }
  const overlays = new Set<Element>()
  for (const child of document.body.children) {
    if (child !== storyRoot && !child.matches(skip) && child.checkVisibility()) overlays.add(child)
  }
  const roles = '[role=dialog], [role=alertdialog], [role=menu], [role=listbox], [role=tooltip]'
  for (const element of document.body.querySelectorAll(`[data-radix-popper-content-wrapper], dialog[open], [popover], ${roles}`)) {
    if (element.closest(skip)) continue
    if (element.matches('[popover]') && !element.matches(':popover-open')) continue
    if (element.matches(roles) && !floating(element) && !(element.parentElement && floating(element.parentElement))) continue
    overlays.add(element)
  }
  const layers = [...overlays].toSorted((a, b) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1))
  layers.forEach((element, at) => element.setAttribute('data-conformance-layer', String(at + 1)))
  return { generated, fields, layers: layers.length }
}

/*
 * Every painted line of text, as the README's Text: the text nodes of the page, with the generated content and the
 * fields' text measured through DevTools (`extras`) in their places among them.
 *
 * A line is a line of one block: the inline text of the nearest ancestor laid out as a block (a paragraph with a bold
 * word and a link in it is one line; a chip, a field, a flex item or anything inline-block is a block of its own). It
 * is the text as painted: transformed by `text-transform`, cut with `…` where `text-overflow` or a line clamp cuts it,
 * and left out where it is hidden: not displayed, transparent, at opacity 0, or clipped away entirely, by an ancestor
 * or by the frame. A box is the line's laid-out box, from its first printed character to its last (to its `…` where
 * it is cut), not clipped.
 */
export const readTexts = (extras: readonly ExtraPiece[]): Line[] => {
  const skip = '.sb-wrapper, #storybook-docs, script, style, noscript, template'
  const viewport: Ltrb = { left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight }
  const styles = new Map<Element, CSSStyleDeclaration>()
  const style = (element: Element) => {
    let found = styles.get(element)
    if (!found) {
      found = getComputedStyle(element)
      styles.set(element, found)
    }
    return found
  }
  const alphaOf = (color: string) => {
    if (color === 'transparent') return 0
    const slash = color.match(/\/\s*([\d.]+)(%?)\s*\)$/)
    if (slash) return Number.parseFloat(slash[1]!) / (slash[2] ? 100 : 1)
    const rgba = color.match(/^rgba\([^,]+,[^,]+,[^,]+,\s*([\d.]+)\)$/)
    return rgba ? Number.parseFloat(rgba[1]!) : 1
  }
  const intersect = (a: Ltrb, b: Ltrb): Ltrb => ({
    left: Math.max(a.left, b.left),
    top: Math.max(a.top, b.top),
    right: Math.min(a.right, b.right),
    bottom: Math.min(a.bottom, b.bottom),
  })
  const unite = (a: Ltrb, b: Ltrb): Ltrb => ({
    left: Math.min(a.left, b.left),
    top: Math.min(a.top, b.top),
    right: Math.max(a.right, b.right),
    bottom: Math.max(a.bottom, b.bottom),
  })
  // Clipped away: what's left of it is a pixel or less across (a screen reader's 1×1 text is never seen).
  const gone = (box: Ltrb) => box.right - box.left <= 1 || box.bottom - box.top <= 1
  const ltrb = (box: DOMRect): Ltrb => ({ left: box.left, top: box.top, right: box.right, bottom: box.bottom })

  /* Which ancestor's clipping reaches an element's box: a fixed one escapes them all, an absolute one those below its containing block. */
  const clipParent = (element: Element): Element | null => {
    const position = style(element).position
    if (position === 'fixed') return null
    if (position !== 'absolute') return element.parentElement
    let at = element.parentElement
    while (at && at !== document.body && style(at).position === 'static' && style(at).transform === 'none') {
      at = at.parentElement
    }
    return at
  }
  const clips = new Map<Element, Ltrb>()
  // The part of the frame an element's content can paint in.
  const clipOf = (element: Element | null): Ltrb => {
    if (!element || element === document.documentElement) return viewport
    const known = clips.get(element)
    if (known) return known
    const parent = clipParent(element)
    let rect = parent ? clipOf(parent) : viewport
    const own = style(element)
    const clipX = own.overflowX !== 'visible'
    const clipY = own.overflowY !== 'visible'
    const contained = /\b(paint|content|strict)\b/.test(own.contain)
    if ((clipX || clipY || contained) && own.display !== 'inline') {
      const box = element.getBoundingClientRect()
      // Its own sizes are said before its `zoom`, and its box after it.
      const zoom = element.currentCSSZoom ?? 1
      // `clientWidth` and `clientHeight` are whole: where they are the box's own, rounded, it clips at its own edge.
      const across = box.width - (Number.parseFloat(own.borderLeftWidth) + Number.parseFloat(own.borderRightWidth)) * zoom
      const down = box.height - (Number.parseFloat(own.borderTopWidth) + Number.parseFloat(own.borderBottomWidth)) * zoom
      const wide = Math.abs(across - element.clientWidth * zoom) < 1 ? across : element.clientWidth * zoom
      const tall = Math.abs(down - element.clientHeight * zoom) < 1 ? down : element.clientHeight * zoom
      const inner =
        own.transform === 'none'
          ? {
              left: box.left + element.clientLeft * zoom,
              top: box.top + element.clientTop * zoom,
              right: box.left + element.clientLeft * zoom + wide,
              bottom: box.top + element.clientTop * zoom + tall,
            }
          : ltrb(box)
      rect = {
        left: clipX || contained ? Math.max(rect.left, inner.left) : rect.left,
        top: clipY || contained ? Math.max(rect.top, inner.top) : rect.top,
        right: clipX || contained ? Math.min(rect.right, inner.right) : rect.right,
        bottom: clipY || contained ? Math.min(rect.bottom, inner.bottom) : rect.bottom,
      }
    }
    if ((own.position === 'absolute' || own.position === 'fixed') && own.clip.startsWith('rect(')) {
      const sides = own.clip
        .slice(5, -1)
        .split(/[\s,]+/)
        .map((side) => Number.parseFloat(side))
      const box = element.getBoundingClientRect()
      const [top, right, bottom, left] = sides
      rect = intersect(rect, {
        left: Number.isNaN(left!) ? box.left : box.left + left!,
        top: Number.isNaN(top!) ? box.top : box.top + top!,
        right: Number.isNaN(right!) ? box.right : box.left + right!,
        bottom: Number.isNaN(bottom!) ? box.bottom : box.top + bottom!,
      })
    }
    if (/^inset\(\s*(50|100)%/.test(own.clipPath)) rect = { left: 0, top: 0, right: 0, bottom: 0 }
    clips.set(element, rect)
    return rect
  }

  // The block an element's inline text is laid out in. Text in SVG is its own: each <text> sits where it's put.
  const blockOf = (element: Element): Element => {
    for (let at: Element | null = element; at && at !== document.body; at = at.parentElement) {
      if (at instanceof SVGElement) return at.closest('text') ?? at
      const display = style(at).display
      if (display !== 'inline' && display !== 'contents') return at
    }
    return document.body
  }
  // Words straight in a flex or grid container are an item of their own, apart from the words past the element between
  // them: one for each run of text between two elements.
  const items = new Map<Element, Map<Element | null, object>>()
  const itemOf = (node: Text, block: Element): object | undefined => {
    if (node.parentElement !== block || !/flex|grid/.test(style(block).display)) return undefined
    const runs = items.get(block) ?? new Map<Element | null, object>()
    items.set(block, runs)
    const run = runs.get(node.previousElementSibling) ?? {}
    runs.set(node.previousElementSibling, run)
    return run
  }
  const boxed = (element: Element) => {
    let at: Element | null = element
    while (at && style(at).display === 'contents') at = at.parentElement
    return at
  }
  const shown = (element: Element) =>
    style(element).visibility === 'visible' && (boxed(element)?.checkVisibility({ opacityProperty: true }) ?? false)
  // Painted in a colour that shows: transparent text counts only where a background is clipped to it.
  const clippedToText = (element: Element) => {
    for (let at: Element | null = element; at && at !== document.body; at = at.parentElement) {
      const own = style(at)
      if (own.backgroundClip === 'text' || (own as any).webkitBackgroundClip === 'text') return true
    }
    return false
  }
  // What an element's words are painted in: the text's fill, and in SVG the shape's (`fill`), which `color` doesn't
  // say; a paint server (a gradient) is some ink with no one colour.
  const fillOf = (element: Element) => {
    if (!(element instanceof SVGElement) || element instanceof SVGSVGElement) return style(element).webkitTextFillColor
    const fill = style(element).fill
    return fill === 'none' ? 'transparent' : fill
  }
  const inked = (element: Element) => alphaOf(fillOf(element)) > 0 || clippedToText(element)
  const transform = (text: string, element: Element) => {
    switch (style(element).textTransform) {
      case 'uppercase':
        return text.toUpperCase()
      case 'lowercase':
        return text.toLowerCase()
      case 'capitalize':
        return text.replace(/(^|\s)(\S)/g, (_, space: string, letter: string) => space + letter.toUpperCase())
      default:
        return text
    }
  }

  interface Piece {
    readonly block: Element | object
    /** The item of a flex or grid container it is straight in, whose lines are apart from the next item's. */
    readonly item?: object | undefined
    readonly text: string
    /** Null for space between words, which joins what's around it on a line but has no box of its own. */
    readonly rect: Ltrb | null
    /** Where the piece is in its text node, so a cut line can be measured character by character. */
    readonly node?: Text
    readonly start?: number
    readonly end?: number
    readonly element?: Element
    readonly color?: string | null
    /** Whether it is all past its side of what clips it. */
    readonly past?: boolean
  }
  const pieces: Piece[] = []
  // The blocks with lines clipped away under them, which a line clamp's own count of lines misses.
  const hiddenBelow = new Set<Element | object>()
  const range = document.createRange()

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
    const [r, g, b, a] = inkContext.getImageData(0, 0, 1, 1).data
    const two = (value: number) => value.toString(16).padStart(2, '0')
    const hex = `#${two(r!)}${two(g!)}${two(b!)}${a! < 255 ? two(a!) : ''}`
    hexes.set(color, hex)
    return hex
  }
  // A text's ink: its fill colour, or none to give where a background clipped to the text paints it.
  const inkOf = (element: Element) => {
    const fill = fillOf(element)
    return alphaOf(fill) > 0 && !fill.startsWith('url(') ? hexOf(fill) : null
  }
  const printedRects = () => [...range.getClientRects()].filter((rect) => rect.width > 0 && rect.height > 0)

  // A text node's lines: where the next printed character sits on another line than the last, a new line starts.
  const splitLines = (node: Text): [number, number][] => {
    const data = node.data
    const segments: [number, number][] = []
    let start = 0
    let band: { top: number; bottom: number } | null = null
    for (let index = 0; index < data.length;) {
      const step = data.codePointAt(index)! > 0xffff ? 2 : 1
      if (/\S/.test(data.slice(index, index + step))) {
        range.setStart(node, index)
        range.setEnd(node, index + step)
        const rect = range.getBoundingClientRect()
        if (rect.width > 0 || rect.height > 0) {
          const middle = (rect.top + rect.bottom) / 2
          if (!band) band = { top: rect.top, bottom: rect.bottom }
          else if (middle < band.top || middle > band.bottom) {
            segments.push([start, index])
            start = index
            band = { top: rect.top, bottom: rect.bottom }
          }
        }
      }
      index += step
    }
    segments.push([start, data.length])
    return segments
  }

  // A block's first words, its `::first-letter` as it is painted: no element's style says it.
  const startsBlock = (block: Element) => !pieces.some((piece) => piece.block === block && piece.rect !== null)
  const firstLetter = (block: Element, text: string) =>
    getComputedStyle(block, '::first-letter').textTransform === 'uppercase'
      ? text.replace(/\p{L}/u, (letter) => letter.toUpperCase())
      : text

  const readNode = (node: Text) => {
    const element = node.parentElement
    if (!element || node.data.length === 0 || !shown(element) || !inked(element)) return
    const block = blockOf(element)
    const item = itemOf(node, block)
    const data = node.data
    if (!/\S/.test(data)) {
      pieces.push({ block, item, text: ' ', rect: null })
      return
    }
    range.selectNodeContents(node)
    const rects = printedRects()
    if (rects.length === 0) return
    const bands: { top: number; bottom: number }[] = []
    for (const rect of rects) {
      const middle = (rect.top + rect.bottom) / 2
      if (!bands.some((band) => middle >= band.top && middle <= band.bottom)) bands.push({ top: rect.top, bottom: rect.bottom })
    }
    const segments: [number, number][] = bands.length === 1 ? [[0, data.length]] : splitLines(node)
    const clip = clipOf(element)
    for (const [start, end] of segments) {
      const text = data.slice(start, end)
      const first = text.search(/\S/)
      if (first < 0) {
        pieces.push({ block, text: ' ', rect: null })
        continue
      }
      const last = text.trimEnd().length
      range.setStart(node, start + first)
      range.setEnd(node, start + last)
      const printed = printedRects().map(ltrb)
      if (printed.length === 0) continue
      const rect = printed.reduce(unite)
      if (gone(intersect(rect, clip))) {
        // A line under its block's clip: where a clamp hid it, the line before it is the one cut with "…".
        if (rect.top >= clip.bottom - 0.5) hiddenBelow.add(block)
        // One past its side is still of its line, which is left out only where all of it is past.
        if (Math.min(rect.bottom, clip.bottom) - Math.max(rect.top, clip.top) < 0.5 || clip.right - clip.left < 0.5) continue
      }
      const said = transform(text, element)
      pieces.push({
        block,
        item,
        text: startsBlock(block) ? firstLetter(block, said) : said,
        rect,
        node,
        start,
        end,
        element,
        color: inkOf(element),
        past: gone(intersect(rect, clip)),
      })
    }
  }

  const extrasOf = new Map<string, ExtraPiece[]>()
  for (const extra of extras) {
    const key = `${extra.mark}:${extra.where}`
    extrasOf.set(key, [...(extrasOf.get(key) ?? []), extra])
  }
  // A field's words as painted: cut with "…" where its `text-overflow` says so, as Chromium does while it isn't typed in.
  const fieldLine = (field: Element, text: string, rect: Ltrb) => {
    const own = style(field)
    const right = field.getBoundingClientRect().right - Number.parseFloat(own.paddingRight) - Number.parseFloat(own.borderRightWidth)
    if (own.textOverflow !== 'ellipsis' || field === document.activeElement || rect.right <= right + 0.05) return { text, rect }
    inkContext.font = `${own.fontWeight} ${own.fontSize} ${own.fontFamily}`
    inkContext.letterSpacing = own.letterSpacing === 'normal' ? '0px' : own.letterSpacing
    const width = (words: string) => inkContext.measureText(words).width
    let kept = [...text]
    while (kept.length > 1 && rect.left + width(`${kept.join('')}…`) > right) kept = kept.slice(0, -1)
    const shown = `${kept.join('')}…`
    return { text: shown, rect: { ...rect, right: rect.left + width(shown) } }
  }
  // Generated content that is a block is measured as its line; its words are as tall as their font, within it.
  const wordsOf = (host: Element, pseudo: string, line: Ltrb): Ltrb => {
    const own = getComputedStyle(host, pseudo)
    const height = line.bottom - line.top
    if (Math.abs(height - Number.parseFloat(own.lineHeight)) > 0.05) return line
    inkContext.font = `${own.fontStyle} ${own.fontWeight} ${own.fontSize} ${own.fontFamily}`
    const { fontBoundingBoxAscent: over, fontBoundingBoxDescent: under } = inkContext.measureText('x')
    // To the screen's own pixels, as Chromium has a font's height and what its line leaves over it.
    const whole = (px: number, to: (one: number) => number) => to(px * devicePixelRatio) / devicePixelRatio
    const words = whole(over, Math.round) + whole(under, Math.round)
    if (words >= height) return line
    const top = line.top + whole((height - words) / 2, Math.floor)
    return { ...line, top, bottom: top + words }
  }
  // Generated content sits in its host's block when it's inline; laid out any other way, it's a block of its own.
  const readExtras = (host: Element, where: ExtraPiece['where']) => {
    const mark = host.getAttribute('data-conformance')
    if (mark === null) return
    const found = extrasOf.get(`${mark}:${where}`)
    if (!found || !shown(host)) return
    const inline = where !== 'field' && getComputedStyle(host, `::${where}`).display === 'inline'
    const hostDisplay = style(host).display
    const block = inline ? (hostDisplay === 'inline' || hostDisplay === 'contents' ? blockOf(host) : host) : {}
    const clip = where === 'field' ? intersect(clipOf(host), ltrb(host.getBoundingClientRect())) : clipOf(host)
    for (const extra of found) {
      const fill = extra.placeholder
        ? getComputedStyle(host, '::placeholder').webkitTextFillColor
        : (extra.color ?? style(host).webkitTextFillColor)
      const color = alphaOf(fill) > 0 ? hexOf(fill) : null
      // A field's words in a transparent colour aren't seen (a composer paints its own copy under them): left out
      // as transparent text is, unless a background is clipped to them.
      if (where === 'field' && color === null && !clippedToText(host)) continue
      for (const measured of extra.rects) {
        const rect = where === 'field' || inline ? measured : wordsOf(host, `::${where}`, measured)
        if (gone(intersect(rect, clip))) continue
        if (where === 'field') pieces.push({ block: {}, ...fieldLine(host, extra.text, rect), color })
        else pieces.push({ block, text: extra.text, rect, color })
      }
    }
  }

  const visit = (node: Node) => {
    if (node.nodeType === Node.TEXT_NODE) {
      readNode(node as Text)
      return
    }
    if (node.nodeType !== Node.ELEMENT_NODE) return
    const element = node as Element
    if (element.matches(skip)) return
    if (style(element).display !== 'contents' && !element.checkVisibility({ opacityProperty: true })) return
    readExtras(element, 'before')
    for (const child of element.childNodes) visit(child)
    readExtras(element, 'after')
    readExtras(element, 'field')
  }
  visit(document.body)
  for (const marked of document.querySelectorAll('[data-conformance]')) marked.removeAttribute('data-conformance')
  for (const marked of document.querySelectorAll('[data-conformance-layer]')) marked.removeAttribute('data-conformance-layer')

  // Pieces into lines, block by block, in the order they were read.
  interface Building {
    pieces: Piece[]
    box: Ltrb
  }
  const blocks = new Map<Element | object, Building[]>()
  const sameLine = (a: Ltrb, b: Ltrb) => {
    const overlap = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top)
    return overlap > 0.5 * Math.min(a.bottom - a.top, b.bottom - b.top)
  }
  for (const piece of pieces) {
    const lines = blocks.get(piece.item ?? piece.block) ?? []
    blocks.set(piece.item ?? piece.block, lines)
    const line = lines.at(-1)
    if (!piece.rect) {
      line?.pieces.push(piece)
      continue
    }
    if (line && sameLine(line.box, piece.rect)) {
      line.pieces.push(piece)
      line.box = unite(line.box, piece.rect)
    } else lines.push({ pieces: [piece], box: piece.rect })
  }

  // A line none of which is seen is left out; one partly past what clips it is whole, as it is painted.
  for (const [key, lines] of blocks) {
    const seen = lines.filter((line) => line.pieces.some((piece) => piece.rect && !piece.past))
    blocks.set(key, seen)
  }

  // How much a block is scaled by the transforms on it and above it: its laid-out width against its painted one.
  const scaleOf = (block: Element) => {
    const laidOut = block instanceof HTMLElement ? block.offsetWidth : 0
    const painted = block.getBoundingClientRect().width
    // `offsetWidth` is whole: one that rounds to it isn't scaled.
    return laidOut > 0 && Math.abs(painted - laidOut) > 0.5 ? painted / laidOut : 1
  }
  /*
   * The width of the "…" a block paints, in its own face: measured in a span outside the story with the block's font
   * (canvas can't take it, since the font shorthand is empty where the kit sets font features), times its scale.
   */
  const ellipsisWidth = (block: Element) => {
    const own = style(block)
    const span = document.createElement('span')
    span.textContent = '…'
    for (const name of [
      'font-family',
      'font-size',
      'font-weight',
      'font-style',
      'font-stretch',
      'font-feature-settings',
      'font-variation-settings',
      'font-kerning',
      'font-optical-sizing',
      'letter-spacing',
    ]) {
      span.style.setProperty(name, own.getPropertyValue(name))
    }
    span.style.setProperty('position', 'fixed')
    span.style.setProperty('visibility', 'hidden')
    span.style.setProperty('white-space', 'pre')
    document.documentElement.append(span)
    const width = span.getBoundingClientRect().width
    span.remove()
    return width * scaleOf(block)
  }
  // A cut line: its characters up to the last that ends before the ellipsis, then the ellipsis.
  const cut = (line: Building, limit: number, ellipsis: number): Line => {
    let text = ''
    let right = line.box.left
    let full = true
    for (const piece of line.pieces) {
      if (!full) break
      if (!piece.rect) {
        text += piece.text
        continue
      }
      if (!piece.node) {
        if (piece.rect.right > limit + 0.01) full = false
        else {
          text += piece.text
          right = Math.max(right, piece.rect.right)
        }
        continue
      }
      for (let index = piece.start!; index < piece.end!;) {
        const step = piece.node.data.codePointAt(index)! > 0xffff ? 2 : 1
        const character = piece.node.data.slice(index, index + step)
        index += step
        range.setStart(piece.node, index - step)
        range.setEnd(piece.node, index)
        const rect = range.getBoundingClientRect()
        if (!/\S/.test(character)) {
          // A space the line keeps is before the "…" as a letter is: Chromium cuts between characters, whatever
          // they are, and sets the "…" after the last it kept. A collapsed space has no width, and no say.
          if (rect.width > 0 && rect.right > limit + 0.01) {
            full = false
            break
          }
          text += ' '
          if (rect.width > 0) right = Math.max(right, rect.right)
          continue
        }
        if (rect.right > limit + 0.01) {
          full = false
          // The line's first character is never hidden: Chromium sets the "…" after it, past the block's edge
          // where there is no room for both, and the block clips them.
          if (text.trim() === '') {
            text += transform(character, piece.element!)
            right = Math.max(right, rect.right)
          }
          break
        }
        text += transform(character, piece.element!)
        right = Math.max(right, rect.right)
      }
    }
    return {
      text: `${text.replace(/\s+/g, ' ').trim()}…`,
      box: { x: line.box.left, y: line.box.top, width: right + ellipsis - line.box.left, height: line.box.bottom - line.box.top },
      ...colourOf(line),
    }
  }
  // A line's ink is its first printed piece's.
  const colourOf = (line: Building) => {
    const color = line.pieces.find((piece) => piece.rect)?.color
    return color ? { color } : {}
  }
  // Where a block's lines end, as painted: the right of its content box, scaled as the block is.
  const contentRight = (block: Element) => {
    const box = block.getBoundingClientRect()
    const own = style(block)
    /* measured whole: `clientWidth` is rounded, and a line cut by less than half a pixel is cut all the same */
    return box.right - (Number.parseFloat(own.borderRightWidth) + Number.parseFloat(own.paddingRight)) * scaleOf(block)
  }

  const clampOf = (block: Element) => {
    const clamp = Number.parseInt((style(block) as any).webkitLineClamp, 10)
    return clamp > 0 ? clamp : 0
  }
  // A clamp counts the lines of the blocks in it too: where it is on one round them, the last it keeps, and those past it.
  const around = new Map<Element, { readonly lines: Building[]; hidden: boolean }>()
  for (const block of new Set([...blocks.keys(), ...hiddenBelow])) {
    if (!(block instanceof Element) || clampOf(block) > 0) continue
    let holder = block.parentElement
    while (holder && (clampOf(holder) === 0 || style(holder).overflowY === 'visible')) holder = holder.parentElement
    if (holder === null) continue
    const held = around.get(holder) ?? { lines: [], hidden: false }
    held.lines.push(...(blocks.get(block) ?? []))
    held.hidden ||= hiddenBelow.has(block)
    around.set(holder, held)
  }
  const cutByHolder = new Set<Building>()
  const pastHolder = new Set<Building>()
  for (const [holder, { lines, hidden }] of around) {
    const clamp = clampOf(holder)
    if (lines.length < clamp || (lines.length === clamp && !hidden)) continue
    cutByHolder.add(lines[clamp - 1]!)
    for (const line of lines.slice(clamp)) pastHolder.add(line)
  }

  const out: Line[] = []
  for (const [block, lines] of blocks) {
    const own = block instanceof Element ? style(block) : null
    const clamp = block instanceof Element ? clampOf(block) : 0
    const clamped = clamp > 0 && (lines.length > clamp || (lines.length === clamp && hiddenBelow.has(block)))
    const overflowing = own?.textOverflow === 'ellipsis' && own.overflowX !== 'visible'
    const kept = (clamped ? lines.slice(0, clamp) : lines).filter((line) => !pastHolder.has(line))
    kept.forEach((line, index) => {
      const text = line.pieces
        .map((piece) => piece.text)
        .join('')
        .replace(/\s+/g, ' ')
        .trim()
      if (text === '') return
      const lastClamped = (clamped && index === kept.length - 1) || cutByHolder.has(line)
      const right = own && (clamped || overflowing || lastClamped) ? contentRight(block as Element) : Infinity
      // Cut for the least it runs over by: a 64th of a pixel, as Chromium lays out.
      if (own && ((overflowing && line.box.right > right + 0.02) || lastClamped)) {
        const ellipsis = ellipsisWidth(block as Element)
        out.push(cut(line, right - ellipsis, ellipsis))
        return
      }
      const box = line.box
      out.push({ text, box: { x: box.left, y: box.top, width: box.right - box.left, height: box.bottom - box.top }, ...colourOf(line) })
    })
  }
  return out
}

/**
 * An init script: a field of squares drawn on a canvas by chance (Issue's Pixels) is the same in every capture, and the
 * one native draws. It rolls for all its squares as it measures its canvas, so from there to the end of that task
 * `Math.random` is Mulberry32 from the seed native's field has (kit-coordinator's issue_pixels.rs); anything else rolls
 * as ever.
 */
export const seedFields = () => {
  const random = Math.random
  const measure = Object.getOwnPropertyDescriptor(Element.prototype, 'getBoundingClientRect')!.value as (this: Element) => DOMRect
  HTMLCanvasElement.prototype.getBoundingClientRect = function (this: HTMLCanvasElement) {
    let state = 0x9e3779b9 | 0
    Math.random = () => {
      state = (state + 0x6d2b79f5) | 0
      let t = Math.imul(state ^ (state >>> 15), state | 1)
      t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296
    }
    queueMicrotask(() => {
      Math.random = random
    })
    return measure.call(this)
  }
}
