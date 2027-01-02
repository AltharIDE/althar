import { mkdtempSync, rmSync } from 'node:fs'
import { connect } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, beforeEach, describe, expect, it } from 'vite-plus/test'

import { script } from '../../src/testing/script'
import { scriptAt, scriptSocket, serveScript } from '../../src/testing/socketScript'

describe('a script served to agents in processes of their own', () => {
  let dir: string
  beforeEach(() => void (dir = mkdtempSync(join(tmpdir(), 'althar-script-'))))
  afterEach(() => rmSync(dir, { recursive: true, force: true }))

  it('gives each role its turns, has the test make an input of the prompt, and keeps what the agent received', async () => {
    const path = scriptSocket(dir)
    const played = script({ lead: [[{ say: 'On it.' }, { call: 'finish_step', input: (given) => ({ summary: given }) }]] })
    const served = await serveScript(played, path)
    const agent = await scriptAt(path)
    const turn = await agent.script.take('lead', 'Add notes')
    expect(turn?.[0]).toEqual({ say: 'On it.' })
    const act = turn?.[1]
    expect(act !== undefined && 'call' in act && typeof act.input === 'function' ? await act.input('Add notes') : act).toEqual({
      summary: 'Add notes',
    })
    expect(await agent.script.take('lead', 'And again')).toBeUndefined()
    await agent.promptAsked?.('Add notes')
    expect(served.received.prompts).toEqual(['Add notes'])
    await served.close()
  })

  it('holds a session as it starts until it is let go, and those after it no more', async () => {
    const path = scriptSocket(dir)
    const served = await serveScript(script({}), path)
    const agent = await scriptAt(path)
    await agent.beforeNewSession?.()
    served.holdStarts()
    let started = false
    const starting = agent.beforeNewSession?.().then(() => (started = true))
    await expect.poll(served.starting).toBe(1)
    await agent.promptAsked?.('Still held')
    expect(started).toBe(false)
    served.letStart()
    await starting
    await agent.beforeNewSession?.()
    expect(served.starting()).toBe(0)
    await served.close()
  })

  it('goes on serving once an agent is gone with an answer unread', async () => {
    const path = scriptSocket(dir)
    const served = await serveScript(script({}), path)
    const gone = connect(path)
    await new Promise<void>((resolve) => void gone.once('connect', resolve))
    gone.pause()
    gone.write(`${JSON.stringify({ id: 1, do: 'prompt', one: 'Hello' })}\n`)
    await expect.poll(() => served.received.prompts).toEqual(['Hello'])
    gone.write(`${JSON.stringify({ id: 2, do: 'prompt', one: 'Again' })}\n`, () => gone.destroy())
    const next = await scriptAt(path)
    await next.promptAsked?.('Still here')
    expect(served.received.prompts).toContain('Still here')
    await served.close()
  })
})
