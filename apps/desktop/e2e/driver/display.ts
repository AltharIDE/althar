import { spawn } from 'node:child_process'

/**
 * An X display of this spec's own, for one that goes by the pointer: on a shared one another spec's window may stand over it, and
 * take what is pressed or let go there. What is launched since is on it, until it is given back.
 */
export const ownDisplay = async (): Promise<() => void> => {
  const shared = process.env.DISPLAY
  const server = spawn('Xvfb', ['-displayfd', '1', '-screen', '0', '1600x1000x24', '-noreset', '-nolisten', 'tcp'], {
    stdio: ['ignore', 'pipe', 'ignore'],
  })
  const number = await new Promise<string>((done, fail) => {
    server.once('error', fail)
    server.once('exit', (code) => fail(new Error(`Xvfb ended with ${code}`)))
    server.stdout.once('data', (said: Buffer) => done(said.toString().trim()))
  })
  process.env.DISPLAY = `:${number}`
  return () => {
    if (shared === undefined) delete process.env.DISPLAY
    else process.env.DISPLAY = shared
    server.kill()
  }
}
