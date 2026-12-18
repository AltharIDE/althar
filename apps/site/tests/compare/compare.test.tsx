import type { ComponentType } from 'react'
import { renderToString } from 'react-dom/server'
import { describe, expect, it } from 'vite-plus/test'

import { Compare } from '../../src/compare/Compare'
import { COMPARISONS, comparisonAt } from '../../src/content/compare'
import { PAGE_META, type PageMeta, type PagePath } from '../../src/content/pages'
import { compilePost, POSTS, postAt, VERSUS } from '../../src/content/posts'
import { Pathname } from '../../src/lib/pathname'
import { Post } from '../../src/posts/Post'

/*
 * The pages under /compare: each comparison and each guide at its own
 * address, as the prerender writes them, with a page of the site's that
 * says the same title and description a search shows, and every link on
 * them landing somewhere real.
 */

const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, ' ')
    .replace(/&#x27;|&#39;|&#x2019;/g, '’')
    .replace(/&quot;/g, '"')
    .replace(/&amp;/g, '&')
    .replace(/\s+/g, ' ')

/** A page as the prerender renders it at its address. */
const render = (path: string, Page: ComponentType) => {
  const html = renderToString(
    <Pathname value={path}>
      <Page />
    </Pathname>,
  )
  return {
    words: text(html),
    ids: new Set([...html.matchAll(/\sid="([^"]+)"/g)].map((m) => m[1])),
    hrefs: [...html.matchAll(/<a[^>]*\shref="([^"]+)"[^>]*>/g)].map((m) => ({ href: m[1]!, tag: m[0] })),
  }
}

const meta = (path: string): PageMeta | undefined => PAGE_META[path as PagePath]

describe('a guide, from its Markdown', () => {
  const post = compilePost(`---
slug: a-guide
title: A guide
description: What it says.
updated: 2026-12-07
topic: Guides
---

# A guide

Its opening.

## First section

Before its entries.

### An entry

The entry's words.

### Another entry

More words.

## Second section

Only words.
`)

  it('reads its front matter, and leaves its title heading out of the body', () => {
    expect(post).toMatchObject({ slug: 'a-guide', title: 'A guide', description: 'What it says.', updated: '2026-12-07', topic: 'Guides' })
    expect(post.intro.map((t) => t.raw.trim())).toEqual(['Its opening.'])
  })

  it('makes a section of each ## heading, and an entry of each ### under it', () => {
    expect(post.sections.map((s) => [s.id, s.title])).toEqual([
      ['first-section', 'First section'],
      ['second-section', 'Second section'],
    ])
    expect(post.sections[0]!.body.map((t) => t.raw.trim())).toEqual(['Before its entries.'])
    expect(post.sections[0]!.entries.map((e) => [e.id, e.body.map((t) => t.raw.trim())])).toEqual([
      ['an-entry', ["The entry's words."]],
      ['another-entry', ['More words.']],
    ])
    expect(post.sections[1]!.entries).toEqual([])
  })

  it('takes a minute at least to read', () => {
    expect(post.minutes).toBe(1)
  })
})

describe('the pages under /compare', () => {
  it('has a page of the site’s for each comparison, kept in search', () => {
    for (const c of COMPARISONS) {
      const path = `/compare/${c.slug}`
      expect(meta(path), path).toMatchObject({ index: true, name: `Althar vs ${c.rival.name}` })
      expect(comparisonAt(path)).toBe(c)
    }
  })

  it('has a page of the site’s for each guide, kept in search, saying its title and description', () => {
    expect(POSTS.length).toBeGreaterThan(0)
    for (const post of POSTS) {
      const path = `/compare/${post.slug}`
      expect(meta(path), path).toMatchObject({
        index: true,
        type: 'article',
        name: post.title,
        title: `${post.title} · Althar`,
        description: post.description,
      })
      expect(post.updated).toMatch(/^\d{4}-\d{2}-\d{2}$/)
      expect(postAt(path)).toBe(post)
    }
  })

  it('gives no comparison and guide the same address', () => {
    const slugs = [...COMPARISONS.map((c) => c.slug), ...POSTS.map((p) => p.slug)]
    expect(new Set(slugs).size).toBe(slugs.length)
  })

  for (const c of COMPARISONS)
    describe(`/compare/${c.slug}`, () => {
      const { words, hrefs } = render(`/compare/${c.slug}`, Compare)

      it('prerenders its claim, what differs, every fact and who should pick which', () => {
        for (const line of c.claim) expect(words).toContain(line)
        expect(words).toContain(c.short)
        for (const d of c.differences) for (const line of [d.title, d.althar, d.rival]) expect(words).toContain(line)
        for (const topic of c.topics)
          for (const row of topic.rows) for (const line of [row.what, row.althar.note, row.rival.note]) expect(words).toContain(line)
        for (const line of [...c.pick.althar, ...c.pick.rival]) expect(words).toContain(line)
      })

      it('links its sources, each in a tab of its own', () => {
        for (const href of c.sources.map((s) => s.href)) {
          const link = hrefs.find((a) => a.href === href)
          expect(link, href).toBeDefined()
          expect(link!.tag).toContain('target="_blank"')
        }
      })
    })

  for (const post of POSTS)
    describe(`/compare/${post.slug}`, () => {
      const { words, ids, hrefs } = render(`/compare/${post.slug}`, Post)

      it('prerenders its title and every section and entry', () => {
        expect(words).toContain(post.title)
        for (const section of post.sections) {
          expect(words).toContain(section.title)
          for (const entry of section.entries) expect(words).toContain(entry.title)
        }
      })

      it('takes every link to a section to a heading on the page, and lists each section in its contents', () => {
        // #top is the footer's, which a browser takes to the top of any page.
        for (const { href } of hrefs.filter((a) => a.href.startsWith('#') && a.href !== '#top')) expect(ids).toContain(href.slice(1))
        for (const section of post.sections) expect(hrefs.some((a) => a.href === `#${section.id}`)).toBe(true)
      })

      it('sends a tool it names to Althar’s comparison with it, where there is one', () => {
        for (const section of post.sections)
          for (const entry of section.entries) if (VERSUS[entry.title]) expect(hrefs.some((a) => a.href === VERSUS[entry.title])).toBe(true)
      })

      it('takes every link to a page of the site’s to one there is', () => {
        for (const { href } of hrefs.filter((a) => a.href.startsWith('/'))) {
          const path = href.split('#')[0]!
          expect(meta(path === '/' ? '/' : path.replace(/\/$/, '')), href).toBeDefined()
        }
      })
    })
})
