import { EventEmitter } from 'node:events'

import { describe, expect, it, vi } from 'vitest'

import { holdLinks, type LinkLaunch, linkAmong } from '../../../src/main/windows/appLinks'

/* Links that open Althar (althar://), as main is handed them: read there, and held until there is a window to draft in. */

/** Electron's app as links reach it, on a launch; `open` and `forward`, the window as it comes forward on what they ask. */
const started = (launch: Partial<LinkLaunch> & { packaged?: boolean; claimed?: boolean } = {}) => {
  const app = Object.assign(new EventEmitter(), {
    isPackaged: launch.packaged ?? false,
    isDefaultProtocolClient: vi.fn(() => launch.claimed ?? false),
    setAsDefaultProtocolClient: vi.fn(() => true),
  })
  const open = vi.fn()
  const forward = vi.fn()
  const links = holdLinks(app, { argv: launch.argv ?? ['/opt/Althar/althar'], platform: launch.platform ?? 'linux' }, open, forward)
  /** macOS handing Althar a link: whether its default, the browser's, was prevented. */
  const handed = (url: string) => {
    const event = { preventDefault: vi.fn() }
    app.emit('open-url', event, url)
    return event.preventDefault.mock.calls.length > 0
  }
  /** A second launch, on Windows or Linux, on these arguments. */
  const again = (...argv: Array<string>) => app.emit('second-instance', {}, ['/opt/Althar/althar', ...argv], '')
  return { app, open, forward, links, handed, again }
}

describe('a link among a launch’s arguments', () => {
  it('is the one in Althar’s scheme, as Windows and Linux start it', () => {
    expect(linkAmong(['/opt/Althar/althar', '--no-sandbox', 'althar://new?project=acme/api&text=Hi'])).toBe(
      'althar://new?project=acme/api&text=Hi',
    )
    expect(linkAmong(['C:\\Althar\\Althar.exe', 'ALTHAR://new?project=acme/api'])).toBe('ALTHAR://new?project=acme/api')
  })

  it('is none where Althar was started as it always is', () => {
    expect(linkAmong(['/opt/Althar/althar', '--hidden', 'https://althar.ai/'])).toBeUndefined()
  })
})

describe('the scheme, as Althar says it opens it', () => {
  it('is said by the packaged app on Windows alone, where it isn’t already Althar’s', () => {
    expect(started({ packaged: true, platform: 'win32' }).app.setAsDefaultProtocolClient).toHaveBeenCalledWith('althar')
    expect(started({ packaged: true, platform: 'win32', claimed: true }).app.setAsDefaultProtocolClient).not.toHaveBeenCalled()
    expect(started({ packaged: false, platform: 'win32' }).app.setAsDefaultProtocolClient).not.toHaveBeenCalled()
    expect(started({ packaged: true, platform: 'darwin' }).app.setAsDefaultProtocolClient).not.toHaveBeenCalled()
    expect(started({ packaged: true, platform: 'linux' }).app.setAsDefaultProtocolClient).not.toHaveBeenCalled()
  })
})

describe('links as main is handed them', () => {
  it('wait for the first window, then go to it in the order they came: the one Althar started on, then macOS’s', () => {
    const { open, links, handed } = started({ argv: ['/opt/Althar/althar', 'althar://new?project=acme/api&text=First'] })
    expect(handed('althar://new?project=acme/web&text=Second')).toBe(true)
    expect(open).not.toHaveBeenCalled()
    links.windowsOpen()
    expect(open.mock.calls).toEqual([
      [{ kind: 'draft', project: 'acme/api', text: 'First' }],
      [{ kind: 'draft', project: 'acme/web', text: 'Second' }],
    ])
    expect(handed('althar://new?project=acme/api&text=Third')).toBe(true)
    expect(open).toHaveBeenLastCalledWith({ kind: 'draft', project: 'acme/api', text: 'Third' })
  })

  it('go to the window from a second launch on one, as Windows and Linux hand it over', () => {
    const { open, forward, links, again } = started()
    links.windowsOpen()
    again('--no-sandbox', 'althar://new?project=acme/api&text=Hi')
    expect(open).toHaveBeenLastCalledWith({ kind: 'draft', project: 'acme/api', text: 'Hi' })
    expect(forward).not.toHaveBeenCalled()
  })

  it('go to the window as why they can’t be followed, where main can’t read them', () => {
    const { open, links, handed } = started()
    links.windowsOpen()
    handed('althar://new?text=Hi')
    expect(open).toHaveBeenLastCalledWith({ kind: 'refused', why: 'no-project' })
    handed(`althar://new?project=acme/api&text=${'a'.repeat(9_000)}`)
    expect(open).toHaveBeenLastCalledWith({ kind: 'refused', why: 'too-long' })
    handed('althar://new?project=acme/api&text=%2Fmodel%20haiku')
    expect(open).toHaveBeenLastCalledWith({ kind: 'refused', why: 'command' })
  })

  it('bring the window forward as it is on any other link, the phone’s pairing link on a Mac too, or a second launch on none', () => {
    const { open, forward, links, handed, again } = started()
    expect(handed('althar://pair#abc')).toBe(true)
    again()
    expect(forward).not.toHaveBeenCalled()
    links.windowsOpen()
    expect(forward).toHaveBeenCalledTimes(2)
    again('althar://new-thing?project=acme/api')
    handed('althar://new/other?project=acme/api')
    expect(forward).toHaveBeenCalledTimes(4)
    expect(open).not.toHaveBeenCalled()
  })

  it('leave a launch on another link to open the window as any launch does', () => {
    const { open, forward, links } = started({ argv: ['/opt/Althar/althar', 'althar://pair#abc'] })
    links.windowsOpen()
    expect(open).not.toHaveBeenCalled()
    expect(forward).not.toHaveBeenCalled()
  })
})

describe('a link to a task', () => {
  const TASK = `task_${'a1'.repeat(16)}`
  const PROJECT = `proj_${'0f'.repeat(16)}`
  const link = `althar://task?id=${TASK}&project=${PROJECT}`

  it('goes to the window as a task to open, from macOS, a second launch or the launch Althar started on', () => {
    const { open, links, handed, again } = started({ argv: ['/opt/Althar/althar', link] })
    expect(open).not.toHaveBeenCalled()
    links.windowsOpen()
    expect(open).toHaveBeenLastCalledWith({ kind: 'task', task: TASK, project: PROJECT })
    expect(handed(link)).toBe(true)
    again('--no-sandbox', link)
    expect(open).toHaveBeenCalledTimes(3)
    expect(open.mock.calls.every(([opened]) => opened.kind === 'task' && opened.task === TASK)).toBe(true)
  })

  it('goes as why it can’t be read, where it holds more than its ids or says too much', () => {
    const { open, links, handed } = started()
    links.windowsOpen()
    handed(`${link}&text=Fix%20it`)
    expect(open).toHaveBeenLastCalledWith({ kind: 'task-refused', why: 'unreadable' })
    handed(`${link}&${'x'.repeat(300)}=1`)
    expect(open).toHaveBeenLastCalledWith({ kind: 'task-refused', why: 'too-long' })
  })

  it('leaves another address of Althar’s to bring the window forward only', () => {
    const { open, forward, links, handed } = started()
    links.windowsOpen()
    handed(`althar://tasks?id=${TASK}`)
    expect(open).not.toHaveBeenCalled()
    expect(forward).toHaveBeenCalledTimes(1)
  })
})
