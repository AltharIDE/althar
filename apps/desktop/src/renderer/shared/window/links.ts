/* Where Althar's own pages are, as About Althar, the quick settings and Connect a home link to them. */

/** Althar's website. */
export const WEBSITE = 'https://althar.ai'

/** What changed, release by release, on the website. */
export const CHANGELOG = 'https://althar.ai/changelog'

/** Workspaces, in the website's docs: what one is, and setting one up on a server. */
export const WORKSPACES_DOCS = 'https://althar.ai/docs/homes'

/**
 * Althar's Discord server: an invite that never expires, linked from About, What's New and the Althar page. Not the one
 * the site links to (apps/site/src/content/facts.ts), which moved to a new invite in #1230. They differ until the founder
 * confirms which is current.
 */
export const COMMUNITY = 'https://discord.gg/QA2g8MwKda'

/** Althar's repository on GitHub, and its issues, where a feature is asked for. */
export const REPOSITORY = 'https://github.com/AltharIDE/althar'
export const ISSUES = `${REPOSITORY}/issues`

/** Where a version of Althar is downloaded from; the newest, where none is named. */
export const releaseOf = (version: string | null) => `${REPOSITORY}/releases/${version === null ? 'latest' : `tag/v${version}`}`

/** Where Althar posts what it ships. */
export const X = 'https://x.com/GetAlthar'
export const LINKEDIN = 'https://www.linkedin.com/company/althar-ai/'
