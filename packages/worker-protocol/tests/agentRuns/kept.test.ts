import { PassThrough } from 'node:stream'

import { create } from '@bufbuild/protobuf'
import { describe, expect, it } from 'vitest'

import { AWAY, keptProcessOf, makeKeptHelper, makeKeptRun, RESENDABLE_INPUT, type HelperStream } from '../../src/agentRuns/agentKept.ts'
import type { WorkerAgentProcess } from '../../src/agentRuns/agentRuns.ts'
import { AgentManagedExitSchema, AgentRunOutcome } from '../../src/index.ts'
import { projectId, workerId, workspaceId } from './worker.ts'

/*
 * What the home keeps of a task's folder its worker keeps through a dropped connection: the process it gave the runtime,
 * which reaches whichever stream has the run now and says it is away while none does; and each helper's conversation,
 * what it was sent kept to send again to the next stream. keptHelpers.test.ts takes them through the pool.
 */

const runId = `war_${'1'.repeat(32)}`
const helperId = `proc_${'7'.repeat(32)}`

/** A run's process on one stream, each call saying it was made there. */
const processOn = (calls: string[]): WorkerAgentProcess => {
  const call = (name: string) => async () => void calls.push(name) as never
  return {
    runId,
    copiesStaging: true,
    workspacePath: '/w',
    toolPort: 4_100,
    setup: {} as never,
    skillsPath: '/w/.skills',
    localMcp: [],
    startCommand: call('startCommand'),
    startHelper: call('startHelper'),
    startTerminal: call('startTerminal'),
    listFiles: call('listFiles'),
    readFile: call('readFile'),
    writeFile: call('writeFile'),
    bringRefs: call('bringRefs'),
    readPatch: call('readPatch'),
    output: new PassThrough(),
    exit: new Promise(() => undefined),
    write: call('write'),
    stop: call('stop'),
    ownsRun: () => true,
  }
}

describe('a kept run’s process', () => {
  it('reaches the stream that has the run now, and says it is away while none does', async () => {
    const calls: string[] = []
    const run = makeKeptRun(workerId, { projectId, providerId: '', workspaceId, runId }, 4_100, [])
    const first = processOn(calls)
    const kept = keptProcessOf(run, first, async () => ({}) as never)
    expect(kept).toMatchObject({ runId, copiesStaging: true, workspacePath: '/w', toolPort: 4_100, skillsPath: '/w/.skills', localMcp: [] })
    const each = [
      () => kept.startCommand({} as never),
      () => kept.startHelper!({} as never),
      () => kept.startTerminal!({} as never),
      () => kept.listFiles!('a'),
      () => kept.readFile!('a'),
      () => kept.writeFile!('a', new Uint8Array()),
      () => kept.bringRefs!([], {} as never),
      () => kept.readPatch('a', 'b'),
    ]
    for (const call of each) await expect(call()).rejects.toThrow(AWAY)
    await kept.write(new Uint8Array(1))
    expect([kept.away!(), kept.ownsRun(), calls]).toEqual([true, false, []])
    run.process = first
    for (const call of each) await call()
    await kept.write(new Uint8Array(1))
    expect([kept.away!(), kept.ownsRun()]).toEqual([false, true])
    expect(calls).toEqual([
      'startCommand',
      'startHelper',
      'startTerminal',
      'listFiles',
      'readFile',
      'writeFile',
      'bringRefs',
      'readPatch',
      'write',
    ])
  })

  it('has only what its first stream’s process had', () => {
    const run = makeKeptRun(workerId, { projectId, providerId: '', workspaceId, runId }, undefined, [])
    const { runId: id, workspacePath, startCommand, readPatch, output, exit, write, stop, ownsRun } = processOn([])
    const first = { runId: id, workspacePath, startCommand, readPatch, output, exit, write, stop, ownsRun }
    const kept = keptProcessOf(run, first, async () => ({}) as never)
    expect(Object.keys(kept).sort()).toEqual([
      'away',
      'exit',
      'output',
      'ownsRun',
      'readPatch',
      'release',
      'runId',
      'startCommand',
      'stop',
      'workspacePath',
      'write',
    ])
  })
})

describe('a kept helper', () => {
  const streamOf = (sent: Uint8Array[], failing = false): HelperStream & { stopped: number } => {
    const stream = {
      stopped: 0,
      send: async (data: Uint8Array) => {
        if (failing) throw new Error('The stream ended.')
        sent.push(data)
      },
      stop: () => void stream.stopped++,
    }
    return stream
  }

  it('sends what it is written on its stream, and again on the next what the worker didn’t take', async () => {
    const helper = makeKeptHelper(helperId, false, () => undefined)
    const sent: Uint8Array[] = []
    // Written while no stream has it: kept for the one that takes it up.
    await helper.write(Buffer.from('abc'))
    await helper.write(new Uint8Array())
    expect(helper.bind(streamOf(sent), 0)).toBe(true)
    await helper.write(Buffer.from('def'))
    expect(Buffer.concat(sent).toString()).toBe('abcdef')
    helper.unbind()
    const again: Uint8Array[] = []
    expect(helper.bind(streamOf(again), 4)).toBe(true)
    await helper.write(new Uint8Array())
    await helper.write(Buffer.from('g'))
    expect(Buffer.concat(again).toString()).toBe('efg')
    // The worker says it took more than it was sent: nothing of it can be trusted.
    expect(helper.bind(streamOf([]), 8)).toBe(false)
  })

  it('keeps what a failed send didn’t carry for the next stream', async () => {
    const helper = makeKeptHelper(helperId, false, () => undefined)
    helper.bind(streamOf([], true), 0)
    await helper.write(Buffer.from('abc'))
    const sent: Uint8Array[] = []
    helper.bind(streamOf(sent), 0)
    await helper.write(Buffer.from('d'))
    expect(Buffer.concat(sent).toString()).toBe('abcd')
  })

  it('keeps no more than it may send again', async () => {
    const helper = makeKeptHelper(helperId, false, () => undefined)
    for (let at = 0; at < 3; at++) await helper.write(new Uint8Array(RESENDABLE_INPUT / 2))
    expect(helper.bind(streamOf([]), 0)).toBe(false)
    expect(helper.bind(streamOf([]), RESENDABLE_INPUT / 2)).toBe(true)
  })

  it('is stopped on its stream, or let go where none has it, and takes nothing after', async () => {
    const helper = makeKeptHelper(helperId, true, () => undefined)
    const stream = streamOf([])
    helper.bind(stream, 0)
    const stopping = helper.stop()
    void helper.stop()
    expect(stream.stopped).toBe(1)
    await expect(helper.write(new Uint8Array(1))).rejects.toThrow('The worker helper has stopped.')
    helper.end(create(AgentManagedExitSchema, { outcome: AgentRunOutcome.STOPPED }))
    await stopping
    const away = makeKeptHelper(helperId, false, () => undefined)
    await expect(away.stop()).rejects.toThrow('The worker could not confirm that the command stopped.')
    expect(away.settled()).toBe(true)
    expect(away.bind(streamOf([]), 0)).toBe(false)
    // Let go already: losing its stream after changes nothing.
    away.lose(new Error('lost'))
    await expect(away.exit).resolves.toMatchObject({ outcome: AgentRunOutcome.UNCONFIRMED })
  })
})
