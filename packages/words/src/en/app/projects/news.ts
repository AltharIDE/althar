/** Althar's own page: what's new, and what's coming next. */
const altharPage = {
  name: 'Althar',
  upToDate: 'Up to date',
  ready: (version: string) => `${version} is ready`,
  views: 'View',
  whatsNew: 'What’s new',
  comingNext: 'Coming next',
  /** The lead's pictures, by the site's name for each, under a title of their own. */
  pictures: { home: 'Where the work runs now' } as Readonly<Record<string, string>>,
}

/** What a release's notes are drawn with. */
const releaseNotes = {
  addAgent: 'Add an agent',
  bringIn: 'Bring in your work',
  /** The name Althar's Discord server is followed by. */
  server: 'Althar’s server',
}

export const news = { altharPage, releaseNotes }
