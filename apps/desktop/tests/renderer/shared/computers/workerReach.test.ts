import { describe, expect, it } from 'vitest'

import type { WorkerReach } from '../../../../src/workspaces/workers'
import {
  awayFactsOf,
  awayLineOf,
  awayViewOf,
  codeWaitedOf,
  joinedViewOf,
  reachViewOf,
  TAILSCALE,
  triedOf,
  unconnectedViewOf,
  viaOf,
} from '../../../../src/renderer/shared/computers/workerReach'

/*
 * A worker that can't reach its workspace, in words: what it found over SSH turned into why and the likelier fix first, and
 * what the workspace knows where it can't be asked.
 */

const words = { name: 'hermes-box', workspace: 'This Mac', addresses: ['192.168.1.24:6770', '100.88.12.7:6770', 'studio.local:6770'] }
const NOON = new Date(2026, 10, 27, 12, 0)
const found = (change: Partial<WorkerReach> = {}): WorkerReach => ({
  tried: [
    { address: '192.168.1.24:6770', result: 'no-answer' },
    { address: '100.88.12.7:6770', result: 'no-route' },
    { address: 'studio.local:6770', result: 'no-name' },
  ],
  own: { addresses: ['10.0.4.17'], tailscale: false },
  ...change,
})

describe('what each of the workspace’s addresses is, and what came back', () => {
  it('names an address by what it is, and says a Tailscale one is out of reach from a worker not on it', () => {
    expect(
      ['192.168.1.24', '10.2.0.1', '172.20.10.3', '100.88.12.7', 'studio.local', 'studio', 'mac.tail1.ts.net', 'fd7a::1', '8.8.8.8'].map(
        viaOf,
      ),
    ).toEqual(['Local network', 'Local network', 'Local network', 'Tailscale', 'Its name', 'Its name', 'Tailscale', 'IPv6', 'Internet'])
    expect(triedOf(found(), 'hermes-box').map((one) => one.said)).toEqual(['No answer', 'hermes-box isn’t on Tailscale', 'Name not found'])
    expect(triedOf(found({ own: { addresses: ['10.0.4.17', '100.70.1.2'], tailscale: true } }), 'hermes-box')[1]?.said).toBe('No way there')
  })
})

describe('what a worker found of its way back, as the strip says it', () => {
  it('on another network without Tailscale, where the workspace has it: Tailscale on it first, then the workspace’s network', () => {
    const view = reachViewOf(found(), words, true)
    expect(view.title).toBe('hermes-box has never reached This Mac')
    expect(view.line).toBe('It’s on another network, 10.0.4.x, without Tailscale.')
    expect(view.ways[0]).toEqual({
      title: 'Install Tailscale on hermes-box',
      body: 'Signed in to the same tailnet as This Mac, which is on it already, at 100.88.12.7.',
      command: TAILSCALE,
    })
    expect(view.ways[1]).toEqual({ title: 'Or put it on This Mac’s network', body: '192.168.1.x, where This Mac is at 192.168.1.24.' })
    expect(view.tried).toHaveLength(3)
    expect(reachViewOf(found(), words).title).toBe('hermes-box can’t reach This Mac')
  })

  it('where neither is on Tailscale, Tailscale on both', () => {
    const view = reachViewOf(found({ tried: [{ address: '192.168.1.24:6770', result: 'no-answer' }] }), {
      ...words,
      addresses: ['192.168.1.24:6770'],
    })
    expect(view.ways[0]?.title).toBe('Run Tailscale on both')
  })

  it('where both are on Tailscale and it still can’t, the tailnet and its rules', () => {
    const view = reachViewOf(found({ own: { addresses: ['10.0.4.17', '100.70.1.2'], tailscale: true } }), words)
    expect(view.line).toBe('It’s on another network, 10.0.4.x, on Tailscale.')
    expect(view.ways[0]?.title).toBe('Check both are in the same tailnet')
  })

  it('where only the worker is on Tailscale, Tailscale on the workspace too', () => {
    const view = reachViewOf(
      found({ tried: [{ address: '192.168.1.24:6770', result: 'no-answer' }], own: { addresses: ['100.70.1.2'], tailscale: true } }),
      { ...words, addresses: ['192.168.1.24:6770'] },
    )
    expect(view.line).toBe('It’s on Tailscale, and on no local network.')
    expect(view.ways[0]?.title).toBe('Run Tailscale on This Mac too')
  })

  it('on the workspace’s own network yet unanswered: the workspace’s firewall first', () => {
    const view = reachViewOf(found({ own: { addresses: ['192.168.1.40'], tailscale: false } }), words)
    expect(view.line).toBe('It’s on This Mac’s network, 192.168.1.x, but This Mac doesn’t answer it.')
    expect(view.ways.map((one) => one.title)).toEqual(['Let Althar through This Mac’s firewall', 'Install Tailscale on hermes-box'])
  })

  it('where the workspace has moved off the network it gave the worker, says so', () => {
    const view = reachViewOf(found(), { ...words, addresses: ['172.20.10.3:6770', '100.88.12.7:6770'] })
    expect(view.line).toBe('This Mac isn’t at 192.168.1.24 any more: it’s at 172.20.10.3 now, on another network.')
    expect(view.ways[1]?.title).toBe('Or bring This Mac back to 192.168.1.x')
  })

  it('where the workspace refused, that Althar there isn’t taking workers', () => {
    const view = reachViewOf(found({ tried: [{ address: '192.168.1.24:6770', result: 'refused' }] }), words)
    expect(view.line).toBe('This Mac is there, but Althar there isn’t taking workers.')
  })

  it('where its workspace refused this worker, to add it again for a new certificate', () => {
    const view = reachViewOf(
      found({ tried: [{ address: '192.168.1.24:6770', result: 'rejected', detail: 'ERR_SSL_TLSV13_ALERT_CERTIFICATE_REQUIRED' }] }),
      words,
    )
    expect(view.line).toBe('This Mac answered at 192.168.1.24, but didn’t take hermes-box (ERR_SSL_TLSV13_ALERT_CERTIFICATE_REQUIRED).')
    expect(view.ways.map((one) => one.title)).toEqual(['Remove hermes-box, then add it again'])
    expect(view.tried?.[0]?.said).toBe('Refused hermes-box')
  })

  it('where something other than its workspace answers at its address, that it is another computer there', () => {
    const view = reachViewOf(
      found({
        tried: [
          { address: '192.168.1.24:6770', result: 'not-home' },
          { address: '100.88.12.7:6770', result: 'no-route' },
        ],
      }),
      words,
    )
    expect(view.line).toBe(
      'Something other than This Mac answers at 192.168.1.24: another computer at that address, on hermes-box’s network.',
    )
    expect(view.ways[0]?.title).toBe('Install Tailscale on hermes-box')
    expect(view.tried?.[0]?.said).toBe('Something else answers')
  })

  it('where an address answered, that it connects in a moment, quietly', () => {
    const view = reachViewOf(found({ tried: [{ address: '100.88.12.7:6770', result: 'answered' }] }), words)
    expect(view).toMatchObject({ title: 'hermes-box reaches This Mac', tone: 'waiting', ways: [] })
  })
})

describe('why a worker isn’t connected, where it can’t be asked', () => {
  it('reads never connected and since when from the workspace', () => {
    expect(awayFactsOf({ seen: null })).toEqual({ never: true })
    expect(awayFactsOf({ seen: { connectedAt: '2026-11-27T08:00:00Z', leftAt: '2026-11-27T09:41:00Z' } })).toEqual({
      never: false,
      since: '2026-11-27T09:41:00Z',
    })
    expect(awayFactsOf({})).toEqual({ never: false })
  })

  it('says one whose computer was added to another workspace since belongs to it now, and to remove it here', () => {
    const view = awayViewOf(words, { never: false, found: { kind: 'elsewhere' } }, NOON)
    expect(view.title).toBe('hermes-box belongs to another workspace now')
    expect(view.ways.map((one) => one.title)).toEqual(['Remove hermes-box here'])
    expect(awayLineOf('This Mac', { never: false, found: { kind: 'elsewhere' } }, NOON)).toBe('Added to another workspace')
  })

  it('says one SSH can’t reach either may be off, with the ways back', () => {
    const view = awayViewOf(words, { never: true, found: { kind: 'off' } }, NOON)
    expect(view.title).toBe('hermes-box doesn’t answer over SSH either')
    expect(view.ways.map((one) => one.title)).toEqual(['Run Tailscale on both', 'Or put hermes-box on This Mac’s network'])
  })

  it('says one gone offline has been since when, quietly, and that an older release can’t say what it tried', () => {
    const since = new Date(2026, 10, 27, 9, 41).toISOString()
    const view = awayViewOf(words, { never: false, since, found: { kind: 'unknown' } }, NOON)
    expect(view.title).toMatch(/^hermes-box has been offline since 9:41/u)
    expect(view.tone).toBe('waiting')
    expect(view.line).toContain('Its release can’t say what it tried')
  })

  it('says which of it and its workspace to update where the workspace turns it away for its release, whatever SSH found', () => {
    expect(awayFactsOf({ seen: null, behind: 'workspace' })).toEqual({ never: true, behind: 'workspace' })
    // One a newer workspace names that this window doesn't: nothing said of it.
    expect(awayFactsOf({ seen: null, behind: 'unknown' })).toEqual({ never: true })
    const old = awayViewOf(words, { never: false, behind: 'worker', found: { kind: 'reach', reach: found() } }, NOON)
    expect(old).toMatchObject({ title: 'hermes-box needs updating', tone: 'failed' })
    expect(old.line).toBe('It runs an older Althar than This Mac can talk to.')
    expect(old.ways.map((one) => one.title)).toEqual(['Update hermes-box'])
    const ahead = awayViewOf(words, { never: true, behind: 'workspace' }, NOON)
    expect(ahead).toMatchObject({
      title: 'Althar on This Mac needs updating',
      line: 'hermes-box runs a newer Althar than This Mac can talk to.',
    })
    expect(ahead.ways.map((one) => one.title)).toEqual(['Update Althar on This Mac'])
    // Added to another workspace since, that says more.
    expect(awayViewOf(words, { never: false, behind: 'worker', found: { kind: 'elsewhere' } }, NOON).title).toBe(
      'hermes-box belongs to another workspace now',
    )
  })

  it('carries what it found, when it was asked, and that it is being asked again', () => {
    const view = awayViewOf(
      words,
      { never: true, found: { kind: 'reach', reach: found() }, checking: true, checkedAt: NOON.toISOString() },
      NOON,
    )
    expect(view).toMatchObject({ title: 'hermes-box has never reached This Mac', checking: true })
    expect(view.note).toMatch(/^Checked at 12:00/u)
  })
})

describe('the line on its row', () => {
  it('says why in a few words, or since when', () => {
    const since = new Date(2026, 10, 27, 9, 41).toISOString()
    expect(awayLineOf('This Mac', { never: true, found: { kind: 'reach', reach: found() } }, NOON)).toBe('Can’t reach This Mac')
    expect(awayLineOf('This Mac', { never: true }, NOON)).toBe('Hasn’t connected to This Mac')
    expect(awayLineOf('This Mac', { never: false, since }, NOON)).toMatch(/^Since 9:41/u)
    expect(awayLineOf('This Mac', { never: false, since, found: { kind: 'reach', reach: found() } }, NOON)).toMatch(
      /· Can’t reach This Mac$/u,
    )
    expect(awayLineOf('This Mac', { never: false }, NOON)).toBeUndefined()
  })

  it('says which side to update where its workspace turns it away for its release', () => {
    const since = new Date(2026, 10, 27, 9, 41).toISOString()
    expect(awayLineOf('This Mac', { never: true, behind: 'worker' }, NOON)).toBe('Update it to connect')
    expect(awayLineOf('This Mac', { never: false, since, behind: 'workspace' }, NOON)).toMatch(
      /^Since 9:41.* · Update Althar on This Mac to connect$/u,
    )
  })
})

describe('the code’s way, once nothing has used it', () => {
  it('says the ways a machine reaches its workspace, by what the workspace is on', () => {
    const view = codeWaitedOf('This Mac', words.addresses)
    expect(view).toMatchObject({ title: 'Nothing has used the code yet', tone: 'waiting' })
    expect(view.ways[0]?.body).toBe('Signed in to the same tailnet as This Mac, which is on it already, at 100.88.12.7.')
    expect(codeWaitedOf('This Mac', []).ways[0]?.body).toBe(
      'On This Mac and on the machine, signed in to the same tailnet. On the machine:',
    )
  })
})

describe('one that reaches its workspace and still hasn’t connected, or joined and hasn’t', () => {
  it('says to look at its service, with the lines that do', () => {
    const view = unconnectedViewOf(words)
    expect(view.title).toBe('hermes-box reaches This Mac, but hasn’t connected')
    expect(view.ways.map((one) => one.command)).toEqual([
      'journalctl --user -u althar-worker.service -n 30 --no-pager',
      'systemctl --user restart althar-worker.service',
    ])
  })

  it('says one a code added is blocked at the worker port, by its number', () => {
    const view = joinedViewOf({ ...words, name: 'spare-box' })
    expect(view.title).toBe('spare-box joined This Mac, but hasn’t connected')
    expect(view.ways[0]?.body).toContain('workers connect on port 6770')
    expect(joinedViewOf({ name: 'x', workspace: 'This Mac' }).ways[0]?.body).not.toContain('port')
  })
})
