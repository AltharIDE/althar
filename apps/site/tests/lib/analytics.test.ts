import { describe, expect, it } from 'vite-plus/test'

import { LINKS } from '../../src/content/facts'
import { counts, plainEvent, plainUrl, pressOf } from '../../src/lib/analytics'

/* What the site counts, and what it never sends: which links are a download or GitHub, which pages count, and an address made plain. */

describe('pressOf', () => {
  it('names a release’s file, its system and its version', () => {
    const file = (name: string) => pressOf(`${LINKS.releases}/download/v0.13.0/${name}`)
    expect(file('Althar-0.13.0-arm64.dmg')).toEqual({
      event: 'download_clicked',
      properties: { file: 'Althar-0.13.0-arm64.dmg', os: 'mac', version: 'v0.13.0' },
    })
    expect(file('Althar-0.13.0-x64-setup.exe')?.properties).toMatchObject({ os: 'windows' })
    for (const name of ['Althar-0.13.0.AppImage', 'althar_0.13.0_amd64.deb', 'althar-0.13.0.x86_64.rpm'])
      expect(file(name)?.properties, name).toMatchObject({ os: 'linux' })
  })

  it('counts the releases page as a download, as a download link is until GitHub answers', () => {
    for (const href of [LINKS.releases, `${LINKS.releases}/latest`])
      expect(pressOf(href)).toEqual({ event: 'download_clicked', properties: { file: 'releases page', os: null, version: null } })
  })

  it('counts the rest of Althar’s GitHub by its path, and no other link', () => {
    expect(pressOf(LINKS.repo)).toEqual({ event: 'github_clicked', properties: { to: 'althar' } })
    expect(pressOf(LINKS.org)?.properties).toEqual({ to: 'organization' })
    expect(pressOf(`${LINKS.repo}#readme`)?.properties).toEqual({ to: 'althar' })
    expect(pressOf(`${LINKS.releases}/tag/v0.13.0`)).toEqual({ event: 'github_clicked', properties: { to: 'althar/releases/tag/v0.13.0' } })
    for (const href of ['https://althar.ai/docs', LINKS.discord, 'https://github.com/AltharIDEs/other', ''])
      expect(pressOf(href), href).toBeNull()
  })
})

describe('counts', () => {
  const at = (hostname: string, pathname = '/') => ({ hostname, pathname })

  it('counts althar.ai only, and never the pairing page', () => {
    expect(counts(at('althar.ai'), {})).toBe(true)
    expect(counts(at('althar.ai', '/docs/agents'), { doNotTrack: null })).toBe(true)
    for (const host of ['localhost', 'althar-site.example.workers.dev', 'notalthar.ai']) expect(counts(at(host), {}), host).toBe(false)
    for (const path of ['/pair', '/pair/', '/pair.html']) expect(counts(at('althar.ai', path), {}), path).toBe(false)
  })

  it('leaves out a browser that asks not to be tracked', () => {
    expect(counts(at('althar.ai'), { doNotTrack: '1' })).toBe(false)
    expect(counts(at('althar.ai'), { globalPrivacyControl: true })).toBe(false)
  })
})

describe('what goes', () => {
  it('keeps an address’s campaign tags, and drops the rest of its query and its #', () => {
    expect(plainUrl('https://althar.ai/docs?utm_source=reddit&code=secret&utm_campaign=launch#homebrew')).toBe(
      'https://althar.ai/docs?utm_source=reddit&utm_campaign=launch',
    )
    expect(plainUrl('https://althar.ai/')).toBe('https://althar.ai/')
    for (const other of ['$direct', 'Chrome', 'https://']) expect(plainUrl(other)).toBe(other)
  })

  it('makes every address in an event plain', () => {
    const event = { uuid: 'u', event: '$pageview', properties: { $current_url: 'https://althar.ai/?code=1#x', $screen_width: 1440 } }
    expect(plainEvent(event as never)).toEqual({ ...event, properties: { $current_url: 'https://althar.ai/', $screen_width: 1440 } })
    expect(plainEvent(null)).toBeNull()
  })
})
