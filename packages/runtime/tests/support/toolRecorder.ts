import { connect, createServer, type AddressInfo, type Socket } from 'node:net'

import { bodyOf } from './toolTestServer'

/*
 * What passes between a client and the tool server, as it is on the wire: a stand-in on a port of its own passes each byte
 * on both ways and keeps it. Two servers' answers to one client are then held to each other raw, not as the client reads
 * them (tests/agents/tools/toolClients.test.ts).
 */

/** A request as its client sent it, and what came back. */
export interface Passed {
  /** Its method, and what it says of the protocol in its headers. */
  readonly asked: ReadonlyArray<string>
  /** What it said; of a long one, how it began, since one refused for its length may stop being sent at any part of it. */
  readonly body: string
  /** The status and the headers but those of when and in how many pieces; none where nothing came. */
  readonly head: ReadonlyArray<string>
  readonly answer: string
  /** The answer was cut before its end, or never had one. */
  readonly cut?: true
}

/** The most kept of a request, in characters. */
const LONG = 100_000

interface Read {
  readonly head: ReadonlyArray<string>
  readonly body: string
  readonly whole: boolean
}

/** What was sent one way on a connection, message by message. */
const messages = (heard: Buffer, lengthless: boolean): ReadonlyArray<Read> => {
  const read: Array<Read> = []
  for (let at = 0; ;) {
    const end = heard.indexOf('\r\n\r\n', at)
    if (end < 0) return read
    const head = heard.subarray(at, end).toString().split('\r\n')
    const said = head.some((line) => /^(?:content-length|transfer-encoding):/i.test(line))
    if (lengthless && !said) {
      read.push({ head, body: '', whole: true })
      at = end + 4
      continue
    }
    const { body, whole, length } = bodyOf(head, heard.subarray(end + 4))
    read.push({ head, body: body.toString(), whole })
    if (!whole) return read
    at = end + 4 + length
  }
}

const headers = (head: ReadonlyArray<string>) => head.slice(1).map((line) => line.replace(/^[^:]+/, (name) => name.toLowerCase()))

/** Stands in for the server on `port`, until it is closed. */
export const recorder = (port: number) =>
  new Promise<{
    readonly port: number
    /** Everything asked so far, by what it was: connections are the client's to share out, so their order says nothing. */
    readonly passed: () => ReadonlyArray<Passed>
    readonly close: () => Promise<void>
  }>((resolve) => {
    const kept: Array<{ sent: Buffer; heard: Buffer }> = []
    const open = new Set<Socket>()
    const server = createServer((client) => {
      const one = { sent: Buffer.alloc(0), heard: Buffer.alloc(0) }
      kept.push(one)
      const behind = connect(port, '127.0.0.1')
      for (const [from, to, way] of [
        [client, behind, 'sent'],
        [behind, client, 'heard'],
      ] as const) {
        open.add(from)
        from.on('data', (data: Buffer) => {
          one[way] = Buffer.concat([one[way], data])
          to.write(data)
        })
        from.on('error', () => to.destroy())
        from.on('close', () => {
          open.delete(from)
          to.destroy()
        })
      }
    })
    server.listen(0, '127.0.0.1', () =>
      resolve({
        port: (server.address() as AddressInfo).port,
        passed: () =>
          kept
            .flatMap(({ sent, heard }) => {
              const answers = messages(heard, false)
              return messages(sent, true).map(({ head, body }, index): Passed => {
                const answer = answers[index]
                return {
                  asked: [head[0] ?? '', ...headers(head).filter((line) => /^(?:accept|content-type|mcp-)/.test(line))].sort(),
                  body: body.length > LONG ? `${body.slice(0, 100)}…` : body,
                  head: [
                    answer?.head[0] ?? 'nothing',
                    ...headers(answer?.head ?? [])
                      .filter((line) => !/^(?:date|content-length|transfer-encoding):/.test(line))
                      .sort(),
                  ],
                  answer: answer?.body ?? '',
                  ...(answer?.whole === true ? {} : { cut: true }),
                }
              })
            })
            .map((passed) => [JSON.stringify(passed), passed] as const)
            .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
            .map(([, passed]) => passed),
        close: () =>
          new Promise((closed) => {
            server.close(() => closed())
            for (const socket of open) socket.destroy()
          }),
      }),
    )
  })
