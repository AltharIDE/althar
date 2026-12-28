/*
 * An agent that keeps to ACP until it is prompted, then does what its first argument says (`Rude`, `heardCases.ts`):
 * written by hand, as nothing made with ACP's SDK would. Run it with Bun.
 */
import { spawn } from 'node:child_process'
import { createInterface } from 'node:readline'

import type { Rude } from './heardCases'

const rude = process.argv[2] as Rude

const line = (text: string) => process.stdout.write(`${text}\n`)
const say = (message: object) => line(JSON.stringify({ jsonrpc: '2.0', ...message }))
const update = (words: string) =>
  say({
    method: 'session/update',
    params: { sessionId: 'rude-1', update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: words } } },
  })

/** A program that outlives a signal to it alone, and doesn't hold this one's stdout. */
const left = () => spawn('sh', ['-c', 'trap "" TERM; sleep 600 & wait'], { stdio: 'ignore' }).pid

const prompted = (id: number) => {
  const ends = () => say({ id, result: { stopReason: 'end_turn' } })
  switch (rude) {
    case 'rubbish':
      // Without a batch: ACP has none, and the TypeScript's SDK closes the connection on one.
      update('Before')
      for (const said of ['', '  ', 'Loading model…', '{"half":', '42', '"words"', 'null', '{}', '\u0000\u0001']) line(said)
      say({ id: 99, result: {} })
      say({ id: 'mine', method: 'no/such_request', params: { a: 1 } })
      say({ id: 'bad', method: 'session/request_permission', params: { sessionId: 'rude-1' } })
      say({ method: 'no/such_notification' })
      say({ method: 'session/update', params: { sessionId: 'another', update: { sessionUpdate: 'agent_message_chunk' } } })
      update('After')
      return ends()
    case 'endless':
      update('Before')
      // Past the longest a line may be, 32 MiB, and never whole.
      for (let i = 0; i < 40; i++) process.stdout.write('x'.repeat(1024 * 1024))
      return
    case 'child':
      update(`left ${left()}`)
      return ends()
    case 'childAndExit':
      process.stdout.write('', () => {
        update(`left ${left()}`)
        setTimeout(() => process.exit(4), 50)
      })
  }
}

for await (const said of createInterface({ input: process.stdin })) {
  const { id, method } = JSON.parse(said) as { readonly id?: number; readonly method?: string }
  if (id === undefined) continue
  if (method === 'initialize') say({ id, result: { protocolVersion: 1 } })
  else if (method === 'session/new')
    say({ id, result: { sessionId: 'rude-1', modes: { currentModeId: 'ask', availableModes: [{ id: 'ask', name: 'Ask' }] } } })
  else if (method === 'session/prompt') prompted(id)
  else if (method !== undefined) say({ id, result: {} })
}
