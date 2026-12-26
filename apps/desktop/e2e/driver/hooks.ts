import { readFileSync } from 'node:fs'

import { budget } from '@althar/testing/budget'

import type { App, Loc } from './app'
import { expect } from './driver'
import { ELECTRON } from './electron'
import { ENV, NATIVE } from './native'
import type { Element as Part, Line, Tree } from './nativeTree'

/*
 * What a few specs read of an app over time, or set up in it, that no person could: what was put on the Dock, the
 * window's clock, what animates, the frames drawn, the words on any frame. Electron's through its main process and
 * page; the native app's through its test hooks (`test-hooks`, apps/native/crates/app/src/hooks).
 */

const electronOf = (app: App) => {
  const found = ELECTRON.get(app)
  if (found === undefined) throw new Error('Not an Electron app of the driver')
  return found
}

const nativeOf = (app: App) => {
  const ask = NATIVE.get(app)
  if (ask === undefined) throw new Error('Not a native app of the driver')
  return ask
}

/**
 * What the app puts on the Dock, as the picture it is given, and an icon's own picture as the app has it from `path`.
 * Electron's is what main sets from here on; the native app's the last it put there, a Mac's alone.
 */
export const watchDock = async (app: App) => {
  if (app.kind === 'native') {
    const ask = nativeOf(app)
    return {
      last: async () => {
        const { picture } = (await ask('dock')) as { readonly picture: ReadonlyArray<number> | null }
        return picture === null ? null : Buffer.from(picture).toString('base64')
      },
      // The native app gives AppKit the file's own bytes.
      pictureOf: async (path: string) => readFileSync(path).toString('base64'),
    }
  }
  const { electronApp } = electronOf(app)
  await electronApp.evaluate(({ app }) => {
    const dock = app.dock
    if (dock === undefined) throw new Error('No Dock')
    const shown: Array<string> = []
    Object.assign(globalThis, { dockShown: shown })
    const setIcon = dock.setIcon.bind(dock)
    dock.setIcon = (picture) => {
      shown.push(typeof picture === 'string' ? picture : picture.toPNG().toString('base64'))
      setIcon(picture)
    }
  })
  return {
    last: () => electronApp.evaluate(() => (globalThis as unknown as { dockShown: Array<string> }).dockShown.at(-1) ?? null),
    pictureOf: (path: string) =>
      electronApp.evaluate(({ nativeImage }, path) => nativeImage.createFromPath(path).toPNG().toString('base64'), path),
  }
}

/** Sets the window's clock to `time`, for what it reads after its next reload: the native app's by its next start. */
export const setClock = async (app: App, time: Date): Promise<void> => {
  if (app.kind === 'electron') return await electronOf(app).page.clock.install({ time })
  const env = ENV.get(app)
  if (env === undefined) throw new Error('Not a native app of the driver')
  env.ALTHAR_WINDOW_CLOCK = String(time.getTime())
}

/** How long a field's caret shows, and is hidden, as it blinks, in milliseconds; none where it doesn't. */
export const caretPhase = async (app: App) => (await nativeOf(app)('caret')).phase as number | null

/** How many frames the native window has drawn and presented. */
export const framesOf = async (app: App) => (await nativeOf(app)('frames')) as { readonly drawn: number; readonly presented: number }

/**
 * What keeps moving in `what` over `ms`: in Electron's page the animations running on it and in it, by name; in the
 * native window where its pixels change again and again, whatever moves them.
 */
export const moving = async (app: App, region: string, what: (within: Loc) => Loc, ms = 800): Promise<ReadonlyArray<string>> => {
  if (app.kind === 'electron') {
    const { page } = electronOf(app)
    return page
      .getByRole('region', { name: region })
      .getByRole('status')
      .filter({ hasText: 'Thinking' })
      .evaluate((element) =>
        element
          .getAnimations({ subtree: true })
          .filter((animation) => animation.playState === 'running')
          .map((animation) => (animation instanceof CSSAnimation ? animation.animationName : 'animation')),
      )
  }
  const box = await what(app.window.getByRole('region', { name: region })).boundingBox()
  if (box === null) throw new Error('Nothing to watch')
  const said = (await nativeOf(app)(`moving ${box.x} ${box.y} ${box.width} ${box.height} ${ms}`)) as {
    readonly captures: number
    readonly animations: ReadonlyArray<string>
  }
  // Too few looks would miss what moves.
  if (said.captures < ms / 150) throw new Error(`The window was looked at only ${said.captures} times`)
  return said.animations
}

/** From now on, frame by frame, whatever the window shows saying `word`; what it gives back says what did. */
export const watchWords = async (app: App, word: string): Promise<() => Promise<ReadonlyArray<string>>> => {
  if (app.kind === 'native') {
    const ask = nativeOf(app)
    await ask(`words watch ${word}`)
    return async () => ((await ask('words seen')) as { readonly seen: ReadonlyArray<string> }).seen
  }
  const { page } = electronOf(app)
  await page.evaluate((word) => {
    const seen = window as unknown as { wordsSeen: Array<string>; wordsWatch?: number }
    if (seen.wordsWatch !== undefined) cancelAnimationFrame(seen.wordsWatch)
    seen.wordsSeen = []
    const from = performance.now()
    const shown = (element: Element | null) => {
      for (let at = element; at !== null; at = at.parentElement) if (Number(getComputedStyle(at).opacity) === 0) return false
      return element !== null && element.getClientRects().length > 0
    }
    const look = () => {
      const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
      for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
        if (node.textContent?.includes(word) !== true || !shown(node.parentElement)) continue
        const where = node.parentElement?.closest('[aria-label]')?.getAttribute('aria-label') ?? ''
        seen.wordsSeen.push(`${Math.round(performance.now() - from)}ms ${where}: ${node.textContent}`)
      }
      seen.wordsWatch = requestAnimationFrame(look)
    }
    look()
  }, word)
  return () => page.evaluate(() => (window as unknown as { wordsSeen: Array<string> }).wordsSeen)
}

const within = (path: ReadonlyArray<string>, of: ReadonlyArray<string>) =>
  path.length > of.length && of.every((part, at) => path[at] === part)

/**
 * Where the reply's name and the first thing under it stand in the conversation named `region`, to the pixel, from the
 * top of the person's message above them: read at once, as the thread scrolling to follow what is written moves all three
 * alike. The native app's are its lines of text: the reply's first, and the next one down.
 */
export const placeOf = async (app: App, region: string): Promise<{ readonly name: number; readonly first: number }> => {
  if (app.kind === 'electron')
    return electronOf(app)
      .page.getByRole('region', { name: region })
      .evaluate((found) => {
        const articles = [...found.querySelectorAll('article')]
        const from = articles.findLast((article) => article.getAttribute('aria-label')?.startsWith('You') === true)
        const name = articles.at(-1)?.querySelector('header')
        const first = name?.nextElementSibling
        if (from === undefined || name == null || first == null) throw new Error('No reply to place')
        const top = from.getBoundingClientRect().top
        return { name: Math.round(name.getBoundingClientRect().top - top), first: Math.round(first.getBoundingClientRect().top - top) }
      })
  const tree = (await nativeOf(app)('tree')) as unknown as Tree
  const found = tree.elements.find((one: Part) => one.visible && one.role === 'region' && one.label === region)
  if (found === undefined) throw new Error(`No ${region} shows`)
  const articles = tree.elements.filter((one) => one.role === 'article' && within(one.path, found.path))
  const from = articles.findLast((one) => one.label?.startsWith('You') === true)
  const reply = articles.at(-1)
  if (from === undefined || reply === undefined || reply.from === undefined) throw new Error('No reply to place')
  const name = tree.texts
    .slice(reply.from, reply.to)
    .map((line: Line) => line.bounds.y)
    .toSorted((one, other) => one - other)[0]
  // The box of what stands under the name: the status while it thinks, a thought or a call, or its words.
  const tops = [
    ...tree.elements.filter((one) => one.role === 'status' && within(one.path, reply.path)).map((one) => one.bounds),
    ...(tree.marks ?? [])
      .filter((mark) => mark.attrs['data-rhythm'] !== undefined || mark.attrs['data-thread-preview'] !== undefined)
      .map((mark) => mark.bounds),
  ]
    .filter((box) => box.y > (name ?? 0) + 8 && box.y < reply.bounds.y + reply.bounds.height)
    .map((box) => box.y)
  const first = Math.min(...tops)
  if (name === undefined || !Number.isFinite(first)) throw new Error('No reply to place')
  return { name: Math.round(name - from.bounds.y), first: Math.round(first - from.bounds.y) }
}

/** How many of the window's parts are marked as messages still being sent (`data-item` starting `sending:`). */
export const beingSent = async (app: App): Promise<number> => {
  if (app.kind === 'electron') return electronOf(app).page.locator('[data-item^="sending:"]').count()
  const { marks = [] } = (await nativeOf(app)('tree')) as unknown as Tree
  return marks.filter((mark) => mark.attrs['data-item']?.startsWith('sending:') === true).length
}

/**
 * The motion identity (`data-move`) of the last message queued, or of the person's last message in the conversation
 * named `region`; none where it has none.
 */
export const moveOf = async (app: App, what: 'queued' | { readonly said: string }): Promise<string | null> => {
  if (app.kind === 'electron') {
    const { page } = electronOf(app)
    return what === 'queued'
      ? page
          .getByRole('region', { name: /queued/i })
          .locator('li[data-move]')
          .last()
          .getAttribute('data-move')
      : page.getByRole('region', { name: what.said }).getByRole('article', { name: /^You/ }).last().getAttribute('data-move')
  }
  const tree = (await nativeOf(app)('tree')) as unknown as Tree
  const region = tree.elements.find(
    (one) => one.visible && one.role === 'region' && (what === 'queued' ? /queued/i.test(one.label ?? '') : one.label === what.said),
  )
  if (region === undefined) return null
  const parts = tree.elements.filter((one) => within(one.path, region.path) && one.role === (what === 'queued' ? 'listitem' : 'article'))
  const part = what === 'queued' ? parts.at(-1) : parts.findLast((one) => one.label?.startsWith('You') === true)
  return part?.attrs?.['data-move'] ?? null
}

/** A panic in the native app that nothing catches, on a thread of its own, as a bug in it would be one. */
export const panicNative = async (app: App, message: string): Promise<void> => void (await nativeOf(app)(`panic ${message}`))

/** Breaks the native app's window as a bug in it would: `press`, `task`, `draw <times>`, a task's conversation that many times, or `window <times>`, the whole of it (hooks.rs). */
export const breakNative = async (app: App, what: 'press' | 'task' | `draw ${number}` | `window ${number}`): Promise<void> =>
  void (await nativeOf(app)(`break ${what}`))

/**
 * The native app's side of stillWatch.ts: the coordinator's thread, heard by the app itself. Its thread draws only what
 * is near the view, so a card far above it is scrolled to before it is read; while it is listened to, nothing is
 * scrolled, and its task finishing is read off the board, and its card once the listening is over.
 */
export const stillNative = (app: App) => {
  const ask = nativeOf(app)
  const { window } = app
  const card = (slug: string) => window.marked('data-task', slug)
  const read = async () => (await ask('tree')) as unknown as Tree
  const partOf = async (slug: string) => {
    const tree = await read()
    return { tree, part: tree.elements.find((one) => one.attrs?.['data-task'] === slug) }
  }
  /** Scrolls up from the end until the card is drawn, and gives its title. */
  const reveal = async (slug: string) => {
    await ask('conversation end')
    for (let step = 0; step < 100; step += 1) {
      const { part } = await partOf(slug)
      if (part !== undefined) return part.label ?? ''
      await ask('conversation by -300')
    }
    throw new Error(`No card of ${slug} is in the thread`)
  }
  const titles = new Map<string, string>()
  let listened = { at: 0, slug: '' }
  return {
    card,
    reveal: async (slug: string) => void titles.set(slug, await reveal(slug)),
    growFinishedCards: async () => void (await ask('grow cards')),
    atWork: async (slug: string) => {
      const title = await reveal(slug)
      titles.set(slug, title)
      await expect(window.marked('data-at-work', slug)).toHaveCount(1)
      // By which `finished` is told: that it goes from there.
      await expect(window.getByRole('region', { name: 'Running' }).getByText(title).first()).toBeVisible()
    },
    finished: (slug: string) => expect(window.getByRole('region', { name: 'Running' }).getByText(titles.get(slug) ?? slug)).toHaveCount(0),
    scrollToEnd: async (text: string) => {
      await ask('conversation end')
      await expect(window.getByRole('article', { name: 'Coordinator' }).filter({ hasText: text }).last()).toBeVisible()
    },
    above: async (slug: string) => {
      const { tree, part } = await partOf(slug)
      const conversation = tree.elements.find((one) => one.visible && one.role === 'region' && one.label === 'Conversation')
      if (conversation === undefined) throw new Error('No conversation on show')
      // At the thread's end, what isn't drawn is further above than what is.
      const top = Math.max(0, conversation.clip?.y ?? 0, conversation.bounds.y)
      return part === undefined || part.bounds.y + part.bounds.height <= top
    },
    listen: async (changing: string) => {
      const title = titles.get(changing)
      if (title === undefined) throw new Error(`No card of ${changing} was seen`)
      await ask(`listen ${title}`)
      listened = { at: Date.now(), slug: changing }
    },
    // Nothing is awaited but time itself: the span is what the spec watches for.
    watchFor: async (span: number) => {
      const end = Date.now() + span
      await expect.poll(() => Date.now() >= end, { timeout: budget.large }).toBe(true)
    },
    heard: async () => {
      const span = Date.now() - listened.at
      const said = (await ask('heard')) as {
        readonly animations: ReadonlyArray<string>
        readonly moves: ReadonlyArray<string>
        readonly captures: number
        readonly frames: number
        readonly blocks: number
      }
      // Nothing heard is worth nothing unless it listened: the pixels and the frames were looked at all the while.
      if (said.captures < span / 200 || said.frames < span / 200 || said.blocks === 0)
        throw new Error(`It didn’t listen: ${JSON.stringify({ ...said, span })}`)
      // The thread's card did finish, above the view all the while.
      await reveal(listened.slug)
      await expect(window.marked('data-at-work', listened.slug)).toHaveCount(0)
      return { animations: said.animations, moves: said.moves }
    },
  }
}

/** Opens a page beside the conversation on show, whatever the setting. */
export const openBeside = async (app: App, url: string): Promise<void> => void (await nativeOf(app)(`page open ${url}`))

/** What the window's words, and what is behind them, are drawn in, each as `#rrggbb`. */
export const coloursOf = async (app: App) => (await nativeOf(app)('colours')) as { readonly text: string; readonly behind: string }

/** Puts a contrast theme on, by its six colours: the window, words, a link, what is disabled, what is chosen, and words on that; or takes it off. */
export const contrastOf = async (app: App, colours?: ReadonlyArray<string>): Promise<void> =>
  void (await nativeOf(app)(`contrast ${colours?.join(' ') ?? 'off'}`))
