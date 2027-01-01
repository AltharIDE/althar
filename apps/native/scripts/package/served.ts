import { createHash } from 'node:crypto'
import { createReadStream, existsSync, readFileSync, statSync } from 'node:fs'
import { createServer } from 'node:http'
import { basename } from 'node:path'

const mac = process.platform === 'darwin'
const windows = process.platform === 'win32'

/** A version newer than any. */
export const NEWER = '99.0.0'

const digest = (path: string) => createHash('sha512').update(readFileSync(path)).digest('base64')

/** Serves `file` as the newest version, as a release's feed does, on this computer. */
export const served = async (file: string, arch: string) => {
  const feed = windows ? 'althar.yml' : mac ? 'althar-mac.yml' : 'althar-linux.yml'
  const name = `Althar-${NEWER}-${arch}${basename(file).slice(basename(file).lastIndexOf(windows ? '-setup' : mac ? '-mac' : '.'))}`
  const said = `version: ${NEWER}\nfiles:\n  - url: ${name}\n    sha512: ${digest(file)}\n    size: ${statSync(file).size}\n`
  const server = createServer((asked, answer) => {
    if (asked.url?.endsWith('.yml') === true) return void answer.writeHead(asked.url.endsWith(feed) ? 200 : 404).end(said)
    // The installer's map, electron-builder's own: the same for the version before, as it is the same installer.
    if (asked.url?.endsWith('.blockmap') === true && existsSync(`${file}.blockmap`))
      return void answer.writeHead(200).end(readFileSync(`${file}.blockmap`))
    if (asked.url?.endsWith(name) !== true) return void answer.writeHead(404).end()
    const { size } = statSync(file)
    // A range where one is asked for, as GitHub's releases give: what the updater tells an update's difference by.
    const [, from, to] = /^bytes=(\d+)-(\d+)$/.exec(asked.headers.range ?? '') ?? []
    if (from === undefined || to === undefined) {
      answer.writeHead(200, { 'content-length': size })
      return void createReadStream(file).pipe(answer)
    }
    answer.writeHead(206, { 'content-range': `bytes ${from}-${to}/${size}`, 'content-length': Number(to) - Number(from) + 1 })
    createReadStream(file, { start: Number(from), end: Number(to) }).pipe(answer)
  })
  await new Promise<void>((listening) => server.listen(0, '127.0.0.1', listening))
  const address = server.address()
  if (address === null || typeof address === 'string') throw new Error('The feed has no port.')
  return { url: `http://127.0.0.1:${address.port}/feed/`, name, close: () => server.close() }
}
