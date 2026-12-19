import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

import { describe, expect, it } from 'vite-plus/test'

import { NOT_FOUND, PAGE_META, pageMeta } from '../../src/content/pages'
import { withMeta } from '../../src/lib/meta'
import sharp from 'sharp'

const HTML = `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <title>Old title</title>
  <meta name="description" content="Old description." />
  <link rel="icon" href="/favicon.svg" type="image/svg+xml" />
</head>
<body><div id="app"></div></body>
</html>`

describe('page meta', () => {
  const pages = Object.values(PAGE_META)

  it('has a page for the root and each route, keyed by its own path', () => {
    expect(Object.keys(PAGE_META).sort()).toEqual([
      '/',
      '/changelog',
      '/compare/conductor',
      '/compare/conductor-alternatives',
      '/compare/t3-code',
      '/docs',
      '/docs/agents',
      '/docs/asides',
      '/docs/coordinator',
      '/docs/homes',
      '/docs/projects',
      '/docs/ship',
      '/docs/tasks',
      '/docs/workers',
      '/enterprise',
      '/office-hours',
      '/pair',
      '/privacy',
      '/shifts',
      '/thesis',
      '/wallpaper',
    ])
    for (const [path, meta] of Object.entries(PAGE_META)) expect(meta.path).toBe(path)
  })

  it('gives every page its own title and description, short enough for search results', () => {
    const all = [...pages, NOT_FOUND]
    expect(new Set(all.map((p) => p.title)).size).toBe(all.length)
    expect(new Set(all.map((p) => p.description)).size).toBe(all.length)
    for (const p of all) {
      expect(p.title.length).toBeLessThanOrEqual(60)
      expect(p.description.length).toBeLessThanOrEqual(160)
      expect(p.description.endsWith('.')).toBe(true)
      expect(p.image).toMatch(/^\/og\/[a-z]+\.(jpg|png)$/)
    }
  })

  it('has its preview image in public/og, a JPEG or PNG at 1200×630', async () => {
    for (const p of pages) {
      const { format, width, height } = await sharp(readFileSync(resolve(import.meta.dirname, `../../public${p.image}`))).metadata()
      expect(format).toBe(p.image.endsWith('.jpg') ? 'jpeg' : 'png')
      expect([width, height]).toEqual([1200, 630])
    }
  })

  it('keeps the pairing page and the enterprise page out of search', () => {
    expect(pages.filter((p) => !p.index).map((p) => p.path)).toEqual(['/pair', '/enterprise'])
  })

  it('finds a page by path, ignoring a trailing slash; any other path is the page that isn’t there', () => {
    expect(pageMeta('/shifts/').path).toBe('/shifts')
    expect(pageMeta('/thesis').path).toBe('/thesis')
    expect(pageMeta('/').path).toBe('/')
    expect(pageMeta('/nowhere')).toBe(NOT_FOUND)
    expect(NOT_FOUND.index).toBe(false)
  })
})

describe('withMeta', () => {
  const page = {
    path: '/shifts',
    name: 'Shifts',
    title: 'Shifts · Althar',
    description: 'What changed, and when.',
    image: '/og/shifts.png',
    index: true,
  }

  it('replaces the title and the description', () => {
    const out = withMeta(HTML, page, '')
    expect(out).toContain('<title>Shifts · Althar</title>')
    expect(out).toContain('<meta name="description" content="What changed, and when." />')
    expect(out).not.toContain('Old title')
    expect(out).not.toContain('Old description.')
  })

  it('adds the preview tags inside the head, once', () => {
    const out = withMeta(withMeta(HTML, page, ''), page, '')
    const head = out.slice(0, out.indexOf('</head>'))
    for (const tag of [
      'og:title',
      'og:description',
      'og:image',
      'og:image:width',
      'og:type',
      'og:site_name',
      'twitter:card',
      'twitter:title',
      'twitter:description',
      'twitter:image',
    ]) {
      expect(head.split(`"${tag}"`).length - 1).toBe(1)
    }
    expect(head).toContain('<meta property="og:image" content="/og/shifts.png" />')
    expect(head).toContain('<meta name="twitter:card" content="summary_large_image" />')
  })

  it('makes the image and the page address absolute when the origin is known, and names that address as the page’s own', () => {
    const out = withMeta(HTML, page, 'https://example.test/')
    expect(out).toContain('<meta property="og:image" content="https://example.test/og/shifts.png" />')
    expect(out).toContain('<meta name="twitter:image" content="https://example.test/og/shifts.png" />')
    expect(out).toContain('<meta name="twitter:title" content="Shifts · Althar" />')
    expect(out).toContain('<meta name="twitter:description" content="What changed, and when." />')
    expect(out).toContain('<meta property="og:url" content="https://example.test/shifts" />')
    expect(out).toContain('<link rel="canonical" href="https://example.test/shifts" />')
    expect(withMeta(HTML, page, '')).not.toContain('og:url')
    expect(withMeta(HTML, page, '')).not.toContain('canonical')
  })

  it('marks a page that stays out of search, and only that one, and gives it no canonical address', () => {
    const hidden = withMeta(HTML, { ...page, index: false }, 'https://example.test')
    expect(hidden).toContain('<meta name="robots" content="noindex" />')
    expect(hidden).not.toContain('canonical')
    expect(withMeta(HTML, page, '')).not.toContain('robots')
  })

  it('writes structured data as scripts that no string in it can close', () => {
    const out = withMeta(HTML, page, '', [{ '@type': 'Thing', name: '</script><b>' }])
    const open = '<script type="application/ld+json">'
    expect(out.split(open)).toHaveLength(2)
    expect(out).not.toContain('</script><b>')
    // A browser ends the script at the first `</script` in any case, whatever follows it: that is where the data must end.
    const start = out.indexOf(open) + open.length
    const end = out.toLowerCase().indexOf('</script', start)
    expect(out.slice(end, end + '</script>'.length)).toBe('</script>')
    expect(JSON.parse(out.slice(start, end))).toEqual({ '@type': 'Thing', name: '</script><b>' })
  })

  it('escapes what goes into attributes and the title', () => {
    const out = withMeta(HTML, { ...page, title: 'A <b> & "c"', description: 'Say "hi" & go.' }, '')
    expect(out).toContain('<title>A &lt;b&gt; &amp; &quot;c&quot;</title>')
    expect(out).toContain('content="Say &quot;hi&quot; &amp; go."')
  })
})
