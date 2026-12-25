import { renderToString } from 'react-dom/server'
import { describe, expect, it } from 'vite-plus/test'

import { AGENTS } from '../../src/content/agents'
import { AGENT_DOCS, DOC_GROUPS, DOC_PAGES, docPage } from '../../src/content/docs'
import { INSTALL } from '../../src/content/facts'
import { PAGE_META } from '../../src/content/pages'
import { Inline } from '../../src/docs/Blocks'
import { Docs } from '../../src/docs/Docs'
import { Pathname } from '../../src/lib/pathname'

/*
 * The docs, a page at each address, as the prerender writes them: each
 * page's words there before any script runs, and every way round them, the
 * contents, the page's own sections and the pages either side, landing
 * somewhere real.
 */

const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, ' ')
    .replace(/&#x27;|&#39;|&#x2019;/g, '’')
    .replace(/&amp;/g, '&')
    .replace(/\s+/g, ' ')

/** A page as the prerender renders it at its address; its links and its anchors, from the docs' own parts, not the site's bar and footer. */
const render = (path: string) => {
  const html = renderToString(
    <Pathname value={path}>
      <Docs />
    </Pathname>,
  )
  const own = [
    /<nav[^>]*aria-label="Docs"[\s\S]*?<\/nav>/,
    /<article[\s\S]*?<\/article>/,
    /<aside[^>]*aria-label="On this page"[\s\S]*?<\/aside>/,
    /<nav[^>]*aria-label="Previous and next pages"[\s\S]*?<\/nav>/,
  ]
    .map((part) => part.exec(html)?.[0] ?? '')
    .join('')
  return {
    html,
    words: text(html),
    ids: new Set([...html.matchAll(/\sid="([^"]+)"/g)].map((m) => m[1])),
    hrefs: [...own.matchAll(/<a[^>]*\shref="([^"]+)"[^>]*>/g)].map((m) => ({ href: m[1]!, tag: m[0] })),
  }
}

describe('the docs', () => {
  it('has a page of the site’s for each docs page, kept in search', () => {
    for (const page of DOC_PAGES) expect(PAGE_META[page.path].index).toBe(true)
    expect(docPage('/docs/agents').title).toBe('Agents')
    expect(docPage('/docs/asides').title).toBe('Asides')
    expect(docPage('/docs/ship').title).toBe('Ship')
    expect(docPage('/docs')).toBe(DOC_PAGES[0])
  })

  for (const page of DOC_PAGES)
    describe(page.path, () => {
      const { words, ids, hrefs } = render(page.path)

      it('prerenders its title, lede and every section', () => {
        expect(words).toContain(page.title)
        expect(words).toContain(page.lede)
        for (const section of page.sections) expect(words).toContain(section.title)
      })

      it('takes every link to a section to a heading on the page', () => {
        const toSections = hrefs.filter((a) => a.href.startsWith('#'))
        for (const { href } of toSections) expect(ids).toContain(href.slice(1))
        for (const section of page.sections) expect(hrefs.some((a) => a.href === `#${section.id}`)).toBe(true)
      })

      it('lists every page and every doc elsewhere in the contents, opening the repository’s in a tab of their own', () => {
        for (const group of DOC_GROUPS) {
          for (const other of group.pages) expect(hrefs.some((a) => a.href === other.path)).toBe(true)
          for (const doc of group.out) {
            const link = hrefs.find((a) => a.href === doc.href)
            expect(link, doc.name).toBeDefined()
            expect(link!.tag.includes('target="_blank"')).toBe(/^https?:/.test(doc.href))
          }
        }
      })

      it('marks itself in the contents, and only itself', () => {
        const current = hrefs.filter((a) => a.tag.includes('aria-current="page"'))
        expect(current.map((a) => a.href)).toEqual([page.path])
      })
    })

  it('puts the Homebrew line on Installing Althar', () => {
    expect(render('/docs').words).toContain(INSTALL.brew)
  })

  it('names every agent Althar runs, how it is paid for, and how it signs in', () => {
    const { words } = render('/docs/agents')
    // An agent with two connections, as Copilot and its CLI, has a card for each, the second by a name of its own.
    const cards = AGENT_DOCS.map((doc) => doc.name ?? AGENTS.find((agent) => agent.id === doc.agent)!.name)
    expect(new Set(cards).size).toBe(cards.length)
    expect([...new Set(AGENT_DOCS.map((doc) => doc.agent))].sort()).toEqual(AGENTS.map((agent) => agent.id).sort())
    for (const [i, doc] of AGENT_DOCS.entries()) {
      expect(words).toContain(cards[i])
      expect(words).toContain(doc.plan)
      if (doc.signIn.kind === 'terminal') expect(words).toContain(doc.signIn.line)
    }
  })

  it('turns from one page to the next', () => {
    const first = render(DOC_PAGES[0]!.path).hrefs
    const second = render(DOC_PAGES[1]!.path).hrefs
    expect(first.filter((a) => a.href === DOC_PAGES[1]!.path).length).toBeGreaterThan(1)
    expect(second.filter((a) => a.href === DOC_PAGES[0]!.path).length).toBeGreaterThan(1)
  })

  it('takes every link to another docs page to that page, and to a section on it', () => {
    for (const page of DOC_PAGES)
      for (const { href } of render(page.path).hrefs.filter((a) => a.href.startsWith('/docs'))) {
        const [path, id] = href.split('#')
        const to = DOC_PAGES.find((other) => other.path === path)
        expect(to, href).toBeDefined()
        if (id)
          expect(
            to!.sections.map((section) => section.id),
            href,
          ).toContain(id)
      }
  })

  it('sets a settings path as one, a button as one, a command as code, and a link out as one', () => {
    const line = renderToString(
      <Inline text="In **Settings › About Althar**, press [[Sign in]], run `brew` or read [the guide](https://example.com/guide)." />,
    )
    expect(text(line)).toMatch(/Settings › About Althar/)
    expect(line).toMatch(/<span[^>]*>Sign in<\/span>/)
    expect(line).toContain('<code')
    expect(line).toMatch(/<a[^>]*href="https:\/\/example\.com\/guide"[^>]*target="_blank"/)
  })
})
