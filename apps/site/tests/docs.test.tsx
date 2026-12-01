import { renderToString } from 'react-dom/server'
import { describe, expect, it } from 'vite-plus/test'

import { DOC_GROUPS, INSTALLING } from '../src/content/docs'
import { INSTALL } from '../src/content/facts'
import { Inline } from '../src/docs/Blocks'
import { Docs } from '../src/docs/Docs'

/*
 * The docs at /docs, as the prerender writes them: the page's words there
 * before any script runs, and every way round them, the contents and the
 * page's own sections, landing somewhere real.
 */

const html = renderToString(<Docs />)
const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, ' ')
    .replace(/&#x27;|&#39;/g, "'")
    .replace(/\s+/g, ' ')
const ids = new Set([...html.matchAll(/\sid="([^"]+)"/g)].map((m) => m[1]))
/* The docs' own parts: the contents, the page and its sections down the side; not the site's bar and footer round them. */
const docs = [
  /<nav[^>]*aria-label="Docs"[\s\S]*?<\/nav>/,
  /<article[\s\S]*?<\/article>/,
  /<aside[^>]*aria-label="On this page"[\s\S]*?<\/aside>/,
]
  .map((part) => part.exec(html)?.[0] ?? '')
  .join('')
const hrefs = [...docs.matchAll(/<a[^>]*\shref="([^"]+)"[^>]*>/g)].map((m) => ({ href: m[1]!, tag: m[0] }))

describe('the docs', () => {
  it('prerenders the page, its sections and the Homebrew line', () => {
    const words = text(html)
    expect(words).toContain(INSTALLING.title)
    expect(words).toContain(INSTALLING.lede)
    for (const section of INSTALLING.sections) expect(words).toContain(section.title)
    expect(words).toContain(INSTALL.brew)
  })

  it('takes every link to a section to a heading on the page', () => {
    const toSections = hrefs.filter((a) => a.href.startsWith('#'))
    expect(toSections.length).toBeGreaterThan(0)
    for (const { href } of toSections) expect(ids).toContain(href.slice(1))
    for (const section of INSTALLING.sections) expect(hrefs.some((a) => a.href === `#${section.id}`)).toBe(true)
  })

  it('lists every page and every doc elsewhere in the contents, opening the repository’s in a tab of their own', () => {
    for (const group of DOC_GROUPS) {
      for (const page of group.pages) expect(hrefs.some((a) => a.href === page.path)).toBe(true)
      for (const doc of group.out) {
        const link = hrefs.find((a) => a.href === doc.href)
        expect(link, doc.name).toBeDefined()
        expect(link!.tag.includes('target="_blank"')).toBe(/^https?:/.test(doc.href))
      }
    }
  })

  it('sets a settings path as one, a command as code, and a link out as one', () => {
    const line = renderToString(
      <Inline text="In **Settings › About Althar**, run `brew` or read [the guide](https://example.com/guide)." />,
    )
    expect(text(line)).toMatch(/Settings › About Althar/)
    expect(line).toContain('<code')
    expect(line).toMatch(/<a[^>]*href="https:\/\/example\.com\/guide"[^>]*target="_blank"/)
  })
})
