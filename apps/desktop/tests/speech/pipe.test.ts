// @vitest-environment node
import { PassThrough } from 'node:stream'
import { describe, expect, it, vi } from 'vitest'

import { pipePort, requestOf } from '../../src/speech/pipe'

describe('the speech process on a pipe', () => {
  it('hears a line at a time, its samples as numbers, and nothing of a line that isn’t a message', async () => {
    const input = new PassThrough()
    const output = new PassThrough()
    const ended = vi.fn()
    const heard: Array<unknown> = []
    pipePort(input, output, ended).on('message', ({ data }) => heard.push(data))
    const samples = new Float32Array([0, 0.5, -1])
    input.write(`{"id":"1","type":"prepare"}\nnot json\n4\n{"id":"2","type":"transcribe","sampleRate":16000,`)
    input.end(`"samples":"${Buffer.from(samples.buffer).toString('base64')}"}\n`)
    await vi.waitFor(() => expect(ended).toHaveBeenCalledOnce())
    expect(heard).toEqual([
      { id: '1', type: 'prepare' },
      { id: '2', type: 'transcribe', sampleRate: 16_000, samples },
    ])
  })

  it('says a line of JSON for each message', () => {
    const output = new PassThrough()
    const port = pipePort(new PassThrough(), output, () => undefined)
    port.postMessage({ type: 'downloaded' })
    port.postMessage({ type: 'answer', id: '1', value: 'two\nlines' })
    expect(String(output.read())).toBe('{"type":"downloaded"}\n{"type":"answer","id":"1","value":"two\\nlines"}\n')
  })

  it('reads samples cut short up to their last whole one', () => {
    const cut = Buffer.from([0, 0, 0x80, 0x3f, 1, 2]).toString('base64')
    expect(requestOf(JSON.stringify({ samples: cut }))?.samples).toEqual(new Float32Array([1]))
  })
})
