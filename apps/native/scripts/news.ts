/*
 * Writes what Althar's own page reads of the site, crates/window/src/features/news/data.json: every release's notes, its
 * highlights, and the roadmap (apps/site's content), with the addresses the page leads to, so they are there offline and
 * at once, as the web window bundles them.
 *
 *   bun apps/native/scripts/news.ts           writes it
 *   bun apps/native/scripts/news.ts --check   writes nothing, and fails where it is stale
 */
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { RELEASES, ROADMAP } from '../../site/src/content/changelog.ts'
import { HIGHLIGHTS } from '../../site/src/changelog/takes/logData.ts'
import { CHANGELOG, COMMUNITY, ISSUES, LINKEDIN, REPOSITORY, X } from '../../desktop/src/renderer/shared/window/links.ts'

const output = join(import.meta.dirname, '../crates/window/src/features/news/data.json')

const generated = `${JSON.stringify(
  {
    releases: RELEASES,
    highlights: HIGHLIGHTS,
    roadmap: ROADMAP,
    links: { changelog: CHANGELOG, community: COMMUNITY, issues: ISSUES, linkedin: LINKEDIN, repository: REPOSITORY, x: X },
  },
  null,
  2,
)}\n`

const current = existsSync(output) ? readFileSync(output, 'utf8') : undefined
if (current === generated) process.stdout.write('data.json is up to date\n')
else if (process.argv.includes('--check')) {
  console.error('crates/window/src/features/news/data.json is stale: run bun apps/native/scripts/news.ts')
  process.exit(1)
} else {
  writeFileSync(output, generated)
  process.stdout.write('wrote data.json\n')
}
