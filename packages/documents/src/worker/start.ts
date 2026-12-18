/*
 * How the window starts a worker. The app's page is loaded from a file, and a worker started from one escapes the
 * page's Content-Security-Policy: it could reach the network. One started from a blob keeps the page's policy, so each
 * worker is a blob that only imports its code, from the address the host serves the app's own code at. A page served
 * over HTTP (Storybook, a test) has its code at the address the build gave it.
 */
let addressOf = (url: string): string => new URL(url, globalThis.location.href).href

/** Has each engine's code read from where the host serves it: called once, as the window starts. */
export const serveWorkersAt = (address: (url: string) => string) => {
  addressOf = address
}

/** Where one of the engines' own files is, for a worker to read it. */
export const addressed = (url: string) => addressOf(url)

export const startWorker = (url: string): Worker => {
  const code = URL.createObjectURL(new Blob([`import ${JSON.stringify(addressOf(url))}`], { type: 'text/javascript' }))
  const worker = new Worker(code, { type: 'module' })
  // Once it has said anything, its code has loaded, and the blob isn't needed.
  worker.addEventListener('message', () => URL.revokeObjectURL(code), { once: true })
  return worker
}
