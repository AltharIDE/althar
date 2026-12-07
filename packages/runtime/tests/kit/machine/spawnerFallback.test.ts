import { afterEach, describe, expect, it, vi } from 'vitest'

/*
 * Where the runner thread can't be had (spawner.ts), commands start on the
 * runtime's own thread and come back the same. Each test loads the module
 * afresh, as whether it has a runner is the process's.
 */

const command = {
  command: process.execPath,
  args: ['-e', "process.stdout.write('ran')"],
  env: process.env,
  detached: false,
  max: 1024,
}

/** The spawner over a `Worker` the test gives in place of Node's. */
const spawnerOver = async (worker: new () => unknown) => {
  vi.resetModules()
  vi.doMock('node:worker_threads', () => ({ Worker: worker }))
  return await import('../../../src/kit/machine/spawner')
}

/** A worker that does only what the test says, keeping each one made. */
const fakeWorkers = (answers: (id: number) => boolean = () => false) => {
  const made: Array<FakeWorker> = []
  class FakeWorker {
    private readonly heard = new Map<string, (value?: unknown) => void>()
    constructor() {
      made.push(this)
    }
    on(event: string, listener: (value?: unknown) => void) {
      this.heard.set(event, listener)
    }
    emit(event: string, value?: unknown) {
      this.heard.get(event)?.(value)
    }
    ref() {}
    unref() {}
    postMessage(message: { readonly job?: { readonly id: number } }) {
      const id = message.job?.id
      if (id === undefined || !answers(id)) return
      const ended = { code: 0, signal: null, error: null, stdout: '', stderr: '', over: false }
      queueMicrotask(() => this.emit('message', { kind: 'ended', id, ended }))
    }
  }
  return { made, FakeWorker }
}

describe('without a runner thread', () => {
  afterEach(() => {
    vi.doUnmock('node:worker_threads')
    vi.restoreAllMocks()
  })

  for (const thrown of [new Error('Workers are off'), 'Workers are off'])
    it(`starts commands here, and says why once, where making one throws ${typeof thrown === 'string' ? 'words' : 'an error'}`, async () => {
      const warned = vi.spyOn(console, 'warn').mockImplementation(() => undefined)
      const spawner = await spawnerOver(
        class {
          constructor() {
            throw thrown
          }
        },
      )
      for (const _ of [1, 2]) expect(await spawner.startApart(command).result).toMatchObject({ code: 0, stdout: 'ran' })
      expect(warned.mock.calls).toEqual([["Commands start on the runtime's thread: Workers are off"]])
      expect(spawner.runnersMade()).toBe(0)
    })

  it('tells what waited on a runner that stopped before it answered, then starts commands here', async () => {
    const warned = vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    const { made, FakeWorker } = fakeWorkers()
    const spawner = await spawnerOver(FakeWorker)
    const waiting = spawner.startApart(command)
    // As Node says a worker's end: its error, then its exit.
    made[0]!.emit('error', new Error('out of memory'))
    made[0]!.emit('exit')
    expect(await waiting.result).toMatchObject({
      code: null,
      error: { message: 'Althar’s command runner stopped: out of memory' },
    })
    expect(await spawner.startApart({ ...command, cwd: process.cwd() }).result).toMatchObject({ code: 0, stdout: 'ran' })
    expect(made).toHaveLength(1)
    expect(warned).toHaveBeenCalledTimes(1)
  })

  it('makes another runner where one that had answered stops', async () => {
    const warned = vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    const { made, FakeWorker } = fakeWorkers((id) => id === 1)
    const spawner = await spawnerOver(FakeWorker)
    expect((await spawner.startApart(command).result).code).toBe(0)
    const waiting = spawner.startApart(command)
    made[0]!.emit('exit')
    expect((await waiting.result).error?.message).toBe('Althar’s command runner stopped.')
    spawner.startApart(command)
    expect(made).toHaveLength(2)
    expect(warned).not.toHaveBeenCalled()
  })
})
