import { describe, expect, it } from 'vite-plus/test'

import { RELEASES, ROADMAP } from '../../src/content/changelog'
import { LINKS } from '../../src/content/facts'
import { render } from '../../src/entryServer'
import { KM } from '../../src/home/altitude/Altitude'
import { ASKED, cameOf, EXAMPLES } from '../../src/home/community/Community'
import { COPY } from '../../src/home/hero/Title'

/*
 * The home page as the build prerenders it: the headline and the download
 * first, then each section under its numbered rule, in the order the page
 * reads, the altitude falling all the way down, and the community's answers
 * true to the changelog and the roadmap.
 */

const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, ' ')
    .replace(/&#x27;|&#39;/g, "'")
    .replace(/&amp;/g, '&')
    .replace(/\s+/g, ' ')
    .trim()

const SECTIONS = [
  ['canvas', 'Design'],
  ['features', 'Features'],
  ['phone', 'Phone'],
  ['review', 'Review'],
  ['community', 'Community'],
  ['connections', 'Connections'],
  ['edge', 'In reach'],
  ['gallery', 'Inside'],
] as const

describe('the home page', () => {
  it('opens on the headline, the line, the download and the repository', async () => {
    const html = await render('/')
    expect(text(/<h1[^>]*>([\s\S]*?)<\/h1>/.exec(html)?.[1] ?? '')).toBe(`${COPY.title} ${COPY.beat}`)
    expect(html).toContain(COPY.line)
    expect(html).toContain('aria-label="Every system’s download"')
    expect(html).toContain(`href="${LINKS.repo}"`)
  })

  it('has each section under its numbered rule, in the order the page reads', async () => {
    const html = await render('/')
    let from = 0
    SECTIONS.forEach(([id, name], i) => {
      const label = html.indexOf(`<b>${String(i + 1).padStart(2, '0')}</b>${name}`, from)
      const section = html.indexOf(`id="${id}"`, from)
      expect(label, name).toBeGreaterThan(from)
      expect(section, id).toBeGreaterThan(label)
      from = section
    })
    expect(html.indexOf('id="end"')).toBeGreaterThan(from)
  })

  it('falls in altitude from the hero to the end, each section lower than the one before', async () => {
    const html = await render('/')
    const km = [...html.matchAll(/data-km="(\d+)"/g)].map((m) => Number(m[1]))
    expect(km[0]).toBe(KM.hero)
    expect(km.at(-1)).toBe(0)
    km.slice(1).forEach((k, i) => expect(k).toBeLessThan(km[i]!))
  })

  it('reads as a Mac’s before any script runs: the island round the notch, no tray', async () => {
    const html = text(await render('/'))
    expect(html).toContain('Althar sits round your Mac’s notch')
    expect(html).not.toContain('Althar sits in the system tray')
  })

  it('asks people onto Discord and to office hours', async () => {
    const html = await render('/')
    expect(html).toContain(`href="${LINKS.discord}"`)
    expect(html).toContain(`href="${LINKS.officeHours}"`)
  })
})

describe('what the community asked for', () => {
  it('each shipped in a release the changelog has, or stands where the roadmap has it', () => {
    for (const asked of ASKED) {
      if ('release' in asked.came)
        expect(
          RELEASES.map((r) => r.version),
          asked.who,
        ).toContain(asked.came.release)
      else
        expect(
          ROADMAP.map((p) => p.title),
          asked.who,
        ).toContain(asked.came.planned)
      expect(cameOf(asked), asked.who).not.toBeNull()
    }
  })

  it('says the release by its short number and the day the changelog has it out', () => {
    const ask = { who: 'a', tint: '#000', channel: 'ideas', said: '', came: { what: 'Review bots', release: '0.10.0' } }
    expect(cameOf(ask)).toEqual({ shipped: true, words: 'Shipped in 0.10 · 28 Nov' })
  })

  it('says where the roadmap has what isn’t out yet, and nothing of what neither knows', () => {
    const plan = ROADMAP[0]!
    const words = { now: 'Being built now', next: 'Coming next', later: 'On the roadmap' }[plan.stage]
    expect(cameOf({ who: 'a', tint: '#000', channel: 'help', said: '', came: { what: 'x', planned: plan.title } })).toEqual({
      shipped: false,
      words,
    })
    expect(cameOf({ who: 'a', tint: '#000', channel: 'help', said: '', came: { what: 'x', planned: 'Nothing planned' } })).toBeNull()
    expect(cameOf({ who: 'a', tint: '#000', channel: 'help', said: '', came: { what: 'x', release: '9.9.9' } })).toBeNull()
  })

  it('is on the page, each ask with what came of it under it', async () => {
    const html = text(await render('/'))
    let from = 0
    for (const asked of ASKED) {
      const said = html.indexOf(asked.said, from)
      const came = html.indexOf(`${asked.came.what} ${cameOf(asked)!.words}`, said)
      expect(said, asked.who).toBeGreaterThan(from)
      expect(came, asked.who).toBeGreaterThan(said)
      from = came
    }
  })

  it('says under the asks that they are examples, and what came of them the record', async () => {
    const html = text(await render('/'))
    expect(html.indexOf(EXAMPLES), 'the note').toBeGreaterThan(html.lastIndexOf(ASKED.at(-1)!.said))
  })
})
