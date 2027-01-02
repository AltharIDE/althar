import { createInterface } from 'node:readline'

/*
 * The speech process's port where Node runs it rather than Electron: the
 * native app starts it with pipes, and each message is a line of JSON, asked
 * on its input and said on its output. Samples, which JSON has no way to
 * carry, come as `samples` in base64, 32-bit floats, little-endian. The
 * process goes as its input ends, with the app.
 */

/** What the speech process hears and says through: Electron's `process.parentPort`, or a pipe made like it. */
export interface SpeechPort {
  readonly postMessage: (message: unknown) => void
  readonly on: (event: 'message', heard: (event: { readonly data: unknown }) => void) => unknown
}

/** A message with its samples as the speech process reads them. */
export const requestOf = (line: string): Record<string, unknown> | null => {
  let said: unknown
  try {
    said = JSON.parse(line)
  } catch {
    return null
  }
  if (typeof said !== 'object' || said === null) return null
  const request = said as Record<string, unknown>
  if (typeof request.samples !== 'string') return request
  const bytes = Buffer.from(request.samples, 'base64')
  const samples = new Float32Array(Math.floor(bytes.length / 4))
  for (let at = 0; at < samples.length; at++) samples[at] = bytes.readFloatLE(at * 4)
  return { ...request, samples }
}

/** A port over the process's own input and output. */
export const pipePort = (input: NodeJS.ReadableStream, output: NodeJS.WritableStream, ended: () => void): SpeechPort => ({
  postMessage: (message) => void output.write(`${JSON.stringify(message)}\n`),
  on: (_event, heard) => {
    const lines = createInterface({ input, crlfDelay: Number.POSITIVE_INFINITY })
    lines.on('line', (line) => {
      const request = requestOf(line)
      if (request !== null) heard({ data: request })
    })
    lines.on('close', ended)
    return lines
  },
})
