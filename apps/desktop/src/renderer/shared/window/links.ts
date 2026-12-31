import { THREAD_LINK_FEATURE } from '@althar/contracts'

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

/** Where Althar posts what it ships. */
export const X = 'https://x.com/GetAlthar'
export const LINKEDIN = 'https://www.linkedin.com/company/althar-ai/'

/**
 * Opens a code host's page worked out from a repository's own remote, as its page for a new pull request, in the person's
 * browser: over plain http too, as a company's own server may serve it, so it goes out as a thread's link does, where the
 * main process's narrower rule for the window's other links would refuse it.
 */
export const openHostPage = (address: string): void => void window.open(address, '_blank', THREAD_LINK_FEATURE)
