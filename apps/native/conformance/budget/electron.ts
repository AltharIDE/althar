/*
 * The Electron app, the desktop's own build (apps/desktop/dist, as `bun run build` there makes it for the end-to-end
 * specs), launched and driven as the specs drive it: through Playwright's Electron driver and the specs' own helpers
 * (apps/desktop/e2e/support.ts), on the seeded profile, with the fake agents. Its main process says which of its
 * processes is which (`app.getAppMetrics()`, and each page's renderer by its address), and so which is the runtime:
 * the utility process it forks as `Althar runtime`.
 */

import { launch, showPanes, shown, sizeWindow, still, toConversation } from '../../../desktop/e2e/support'
import { cannotTake, type Driver } from './driver'
import { ended, type Proc, tree } from './memory'
import type { Step } from './scenarios'
import type { Facts } from './seed'

type Launched = Awaited<ReturnType<typeof launch>>
type Page = Launched['page']

/** The name main forks the runtime under (apps/desktop/src/main/runtimeProcess/runtimeProcess.ts). */
const RUNTIME = 'Althar runtime'

/** The thread on show: the window keeps the screens of places the person was on in the page, hidden. */
const shownThread = (page: Page) => page.locator('section[data-arrivals]').filter({ visible: true }).first()

/** Goes to a place in the window by its address, as a link to it, a notification or the edge does. */
export const go = (page: Page, address: string) =>
  page.evaluate((to) => {
    location.hash = to
  }, address)

/**
 * Back to the thread's first item, each earlier page read as the view nears the top, until `first`, the first item
 * written to it, is drawn; then down to its end 40 px a frame, as the spike scrolled it.
 */
const scrollThrough = async (page: Page, first: string) => {
  const thread = shownThread(page)
  await thread.evaluate(async (element, text) => {
    let box = element.parentElement!
    while (!/(auto|scroll)/.test(getComputedStyle(box).overflowY)) box = box.parentElement!
    const drawn = () => {
      const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT)
      for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) if (node.nodeValue?.trim() === text) return true
      return false
    }
    for (const end = performance.now() + 120_000; !drawn();) {
      if (performance.now() > end) throw new Error(`The thread never reached its first item, “${text.slice(0, 60)}”`)
      box.scrollTop = 0
      await new Promise((resolve) => setTimeout(resolve, 100))
    }
  }, first)
  await still(page)
  await thread.evaluate(
    (element) =>
      new Promise<void>((resolve) => {
        let box = element.parentElement!
        while (!/(auto|scroll)/.test(getComputedStyle(box).overflowY)) box = box.parentElement!
        box.scrollTop = 0
        const step = () => {
          if (box.scrollTop + box.clientHeight >= box.scrollHeight - 1) return resolve()
          box.scrollTop += 40
          requestAnimationFrame(step)
        }
        requestAnimationFrame(step)
      }),
  )
}

/** The Electron app's driver, whose page can be asked for too (feel.ts). */
export interface ElectronDriver extends Driver {
  readonly page: () => Page
  /** How often the display the window is on shows a frame, in ms. */
  readonly every: () => Promise<number>
  /** Sizes the window's page from one size to another over so many ms, every 16, as an edge is dragged. */
  readonly size: (from: readonly [number, number], to: readonly [number, number], ms: number) => Promise<void>
}

/** The Electron app on `facts`' profile, its window `size` in CSS pixels. */
export const electronDriver = (facts: Facts, size: { readonly width: number; readonly height: number }): ElectronDriver => {
  let app: Launched | undefined
  let runtime = new Set<number>()
  /** The task whose conversation is on show, by the last step that opened one. */
  let current: Facts['tasks'][number] | undefined

  const launched = () => {
    if (app === undefined) throw new Error('The Electron app isn’t open')
    return app
  }

  const step = async (page: Page, one: Step) => {
    if (one.do === 'project') {
      // By its address too: the side folds quiet projects away, as the startup profile's all are.
      const project = facts.projects.find((each) => each.name === one.name)
      if (project === undefined) throw cannotTake(one, `No project named ${one.name} in the seeded profile`)
      await go(page, `#/projects/${project.id}`)
      await page.getByRole('radiogroup', { name: 'View' }).waitFor()
    } else if (one.do === 'panes') {
      await showPanes(page, { conversation: one.conversation, board: one.board })
    } else if (one.do === 'task') {
      // By its address: one step for each of ten tasks, wherever the last left the window.
      const task = facts.tasks.find((each) => each.title === one.title)
      if (task === undefined) throw cannotTake(one, `No task titled ${one.title} in the seeded profile`)
      await go(page, `#/threads/${task.threadId}`)
      // Its own screen, named in its header, rather than the last one's still on show while its address is read.
      await shown(page, task.title, { exact: true }).first().waitFor()
      // A finished task opens on what it made; its conversation is the header's other face.
      await toConversation(page)
      await shownThread(page).locator('[data-item]').first().waitFor()
      current = task
    } else if (one.do === 'changed file') {
      await page
        .getByRole('radiogroup', { name: 'Face' })
        .getByRole('radio', { name: /Outputs/ })
        .click()
      await page.getByRole('button', { name: `Open the diff of ${one.path}` }).click()
      const changes = page.getByRole('dialog', { name: 'Changes' })
      await changes.getByRole('radio', { name: /Rendered/ }).click()
      await changes.locator('img[src^="data:"]').first().waitFor()
    } else {
      if (current?.first === undefined) throw cannotTake(one, 'No thread on show whose first item the seed wrote')
      await scrollThrough(page, current.first)
    }
    await still(page)
  }

  return {
    page: () => launched().page,
    every: async () => {
      const window = await launched().electronApp.browserWindow(launched().page)
      const [x, y] = await window.evaluate((one) => one.getPosition())
      const hertz = await launched().electronApp.evaluate(({ screen }, at) => screen.getDisplayNearestPoint(at).displayFrequency, {
        x: x ?? 0,
        y: y ?? 0,
      })
      // What draws to no display says none.
      return 1000 / (hertz > 0 ? hertz : 60)
    },
    size: async (from, to, ms) => {
      const window = await launched().electronApp.browserWindow(launched().page)
      await window.evaluate(
        (one, { from: [w, h], to: [toW, toH], ms: lasts }) =>
          new Promise<void>((done) => {
            const began = performance.now()
            const step = () => {
              const along = Math.min(1, (performance.now() - began) / lasts)
              one.setContentSize(Math.round(w + (toW - w) * along), Math.round(h + (toH - h) * along))
              if (along < 1) setTimeout(step, 16)
              else done()
            }
            step()
          }),
        { from, to, ms },
      )
    },
    launch: async () => {
      const started = performance.now()
      app = await launch(facts.home)
      const window = performance.now() - started
      await sizeWindow(app.electronApp, app.page, size.width, size.height)
      // Once its launch has played over the first screen (`Launch` in the kit): drawn, and its veil gone. An address
      // given before then can leave the window behind the veil.
      await app.page.waitForFunction(
        () => document.querySelector('#root > *') !== null && document.querySelector('[class*="veil"]') === null,
      )
      await still(app.page)
      return { window, ready: performance.now() - started }
    },
    root: () => {
      const pid = launched().child.pid
      if (pid === undefined) throw new Error('The Electron app has no process')
      return pid
    },
    runtime: (one: Proc) => runtime.has(one.pid),
    engine: async () => {
      // The runtime is a utility process of the same executable: its Node and V8 are main's.
      const [node, v8, compressed, on] = await launched().electronApp.evaluate(() => [
        process.versions.node,
        process.versions.v8,
        Number((process.config.variables as Record<string, unknown>).v8_enable_pointer_compression ?? 0),
        process.execPath,
      ])
      return {
        on: `${on} (a utility process)`,
        node: String(node),
        v8: String(v8),
        pointerCompression: compressed === 1,
      }
    },
    roles: async () => {
      const said = await launched().electronApp.evaluate(({ app: electron, webContents }) => ({
        metrics: electron.getAppMetrics().map((one) => ({
          pid: one.pid,
          type: one.type,
          name: one.name ?? '',
          service: one.serviceName ?? '',
        })),
        pages: webContents.getAllWebContents().map((one) => ({ pid: one.getOSProcessId(), url: one.getURL() })),
      }))
      runtime = new Set(said.metrics.filter((one) => one.name === RUNTIME).map((one) => one.pid))
      if (runtime.size === 0) throw new Error(`No process named ${RUNTIME}: the runtime can't be left out`)
      const page = (pid: number) => {
        const url = said.pages.find((one) => one.pid === pid)?.url
        const file = url?.split(/[?#]/)[0]?.split('/').at(-1)
        return file === 'index.html' ? 'renderer (window)' : file === undefined ? 'renderer' : `renderer (${file})`
      }
      const role = (one: (typeof said.metrics)[number]) => {
        if (one.type === 'Browser') return 'main'
        if (one.type === 'GPU') return 'gpu'
        if (one.type === 'Tab') return page(one.pid)
        if (one.service === 'network.mojom.NetworkService') return 'network'
        if (one.type === 'Utility') return `utility (${one.name || one.service})`
        return one.type.toLowerCase()
      }
      return new Map(said.metrics.map((one) => [one.pid, role(one)]))
    },
    take: async (steps) => {
      const started = performance.now()
      for (const one of steps) await step(launched().page, one)
      return performance.now() - started
    },
    shot: async (path) => {
      await launched().page.screenshot({ path, scale: 'css' })
    },
    close: async () => {
      if (app === undefined) return
      const { electronApp, child } = app
      app = undefined
      const left = child.pid === undefined ? [] : tree(child.pid)
      await electronApp.close().catch(() => undefined)
      await ended(left)
    },
  }
}
