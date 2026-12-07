import { describe, expect, it } from 'vite-plus/test'

import { NOT_FOUND, PAGE_META } from '../../src/content/pages'
import { render } from '../../src/entryServer'

/*
 * Every page as the build prerenders it (scripts/prerender.ts, through
 * entryServer's render): it renders, lazy parts and all, or the build fails;
 * its heading is there before any script runs, for the crawlers that run none;
 * and the skip link at its top lands on its main content.
 */

const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()

describe('every page', () => {
  for (const page of [...Object.values(PAGE_META), NOT_FOUND])
    it(`${page.path} renders with its heading, and one place its skip link lands`, async () => {
      const html = await render(page.path)
      expect(text(/<h1[^>]*>([\s\S]*?)<\/h1>/.exec(html)?.[1] ?? '')).not.toBe('')
      expect(html).toContain('href="#main"')
      expect(html.match(/\bid="main"/g)).toHaveLength(1)
    })
})
