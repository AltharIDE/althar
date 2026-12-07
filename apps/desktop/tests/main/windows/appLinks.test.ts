import { describe, expect, it, vi } from 'vitest'

import { answerLinks, claimsScheme, linkAmong } from '../../../src/main/windows/appLinks'

/* Links that open Althar (althar://), as main is handed them: read there, and held until there is a window to draft in. */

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
  it('is said by the packaged app on Windows alone, whose installer doesn’t', () => {
    expect(claimsScheme(true, 'win32')).toBe(true)
    expect(claimsScheme(false, 'win32')).toBe(false)
    expect(claimsScheme(true, 'darwin')).toBe(false)
    expect(claimsScheme(true, 'linux')).toBe(false)
  })
})

describe('links as main is handed them', () => {
  it('wait for the first window, then go to it in the order they came', () => {
    const open = vi.fn()
    const links = answerLinks(open)
    expect(links.opened('althar://new?project=acme/api&text=First')).toBe(true)
    expect(links.opened('althar://new?project=acme/web&text=Second')).toBe(true)
    expect(open).not.toHaveBeenCalled()
    links.windowsOpen()
    expect(open.mock.calls).toEqual([
      [{ kind: 'draft', project: 'acme/api', text: 'First' }],
      [{ kind: 'draft', project: 'acme/web', text: 'Second' }],
    ])
    expect(links.opened('althar://new?project=acme/api&text=Third')).toBe(true)
    expect(open).toHaveBeenLastCalledWith({ kind: 'draft', project: 'acme/api', text: 'Third' })
  })

  it('go to the window as why they can’t be followed, where main can’t read them', () => {
    const open = vi.fn()
    const links = answerLinks(open)
    links.windowsOpen()
    expect(links.opened('althar://new?text=Hi')).toBe(true)
    expect(open).toHaveBeenLastCalledWith({ kind: 'refused', why: 'no-project' })
    expect(links.opened(`althar://new?project=acme/api&text=${'a'.repeat(9_000)}`)).toBe(true)
    expect(open).toHaveBeenLastCalledWith({ kind: 'refused', why: 'too-long' })
  })

  it('leave alone a link that drafts no task, as the phone’s pairing link, so a second launch only brings Althar forward', () => {
    const open = vi.fn()
    const links = answerLinks(open)
    links.windowsOpen()
    expect(links.opened('althar://pair#abc')).toBe(false)
    expect(links.opened('althar://new-thing?project=acme/api')).toBe(false)
    expect(links.opened('https://althar.ai/new?project=acme/api')).toBe(false)
    expect(open).not.toHaveBeenCalled()
  })
})
