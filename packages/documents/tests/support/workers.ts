import { AsyncLocalStorage } from 'node:async_hooks'

/*
 * Workers in this process: each has a scope of its own, which its code finds as `self` whatever else runs, and its
 * messages are copied on the way as a browser copies them, so what a test sees cross is what really crosses.
 */

const scopes = new AsyncLocalStorage<WorkerScope>()

/** A message as the other side gets it: copied, with what it hands over handed over. */
const crossed = (data: unknown, transfer: ReadonlyArray<Transferable>): unknown => {
  const bitmaps = transfer.filter((one) => one instanceof ImageBitmap)
  const swap = (value: unknown, change: (one: unknown) => unknown): unknown => {
    const changed = change(value)
    if (changed !== value) return changed
    if (Array.isArray(value)) return value.map((one) => swap(one, change))
    if (typeof value !== 'object' || value === null || Object.getPrototypeOf(value) !== Object.prototype) return value
    return Object.fromEntries(Object.entries(value).map(([key, one]) => [key, swap(one, change)]))
  }
  // Node copies no picture, so each is taken out, and put back on the other side.
  const marked = swap(data, (one) => (bitmaps.includes(one as ImageBitmap) ? `bitmap ${bitmaps.indexOf(one as ImageBitmap)}` : one))
  const copy: unknown = structuredClone(marked, { transfer: transfer.filter((one) => !(one instanceof ImageBitmap)) as Array<ArrayBuffer> })
  return swap(copy, (one) => (typeof one === 'string' && /^bitmap \d+$/.test(one) ? bitmaps[Number(one.slice(7))] : one))
}

/** One end of a worker's messages. */
export class End extends EventTarget {
  other: End | undefined
  stopped = false
  postMessage(data: unknown, options?: ReadonlyArray<Transferable> | StructuredSerializeOptions | null) {
    const { other } = this
    if (this.stopped || other === undefined) return
    const transfer = options === null || options === undefined ? [] : 'length' in options ? options : (options.transfer ?? [])
    const message = crossed(data, transfer)
    setImmediate(() => {
      if (!other.stopped) other.deliver(new MessageEvent('message', { data: message }))
    })
  }
  deliver(event: Event) {
    this.dispatchEvent(event)
  }
}

/** What a worker's code sees as `self`. */
export class WorkerScope extends End {
  readonly fonts = new Set<FontFace>()
  #waiting: Array<Event> | undefined = []
  override deliver(event: Event) {
    if (this.#waiting === undefined) scopes.run(this, () => this.dispatchEvent(event))
    else this.#waiting.push(event)
  }
  /** Runs its code, then gives it what was posted before it loaded. */
  async start(code: (scope: WorkerScope) => unknown) {
    await scopes.run(this, async () => code(this))
    const waiting = this.#waiting ?? []
    this.#waiting = undefined
    for (const event of waiting) this.deliver(event)
  }
}

/** A worker as the window has it, running the code given. */
export class InProcessWorker extends End {
  readonly scope = new WorkerScope()
  constructor(code: (scope: WorkerScope) => unknown) {
    super()
    this.other = this.scope
    this.scope.other = this
    this.scope.start(code).catch((error: unknown) => {
      this.deliver(Object.assign(new Event('error'), { message: String(error) }))
    })
  }
  terminate() {
    this.stopped = true
    this.scope.stopped = true
  }
}

/** A worker running this code, as what the window's end of it takes. */
export const workerOf = (code: (scope: WorkerScope) => unknown) => {
  const worker = new InProcessWorker(code)
  return { worker: worker as unknown as Worker, end: worker }
}

// The window's own `self`, where a test has a window. Kept as it is otherwise: PDF.js' build for Node would put its own in.
const own: unknown = (globalThis as { self?: unknown }).self ?? globalThis
Object.defineProperty(globalThis, 'self', { configurable: 'window' in globalThis, get: () => scopes.getStore() ?? own })
