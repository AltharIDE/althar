// What a report hides, and the store's migrations, where no runtime is there to say them: read here on the Node Althar
// ships, from the profile's store, read-only (apps/desktop/src/main/report/mainFacts.ts and facts.ts). Printed as JSON.
const { existsSync } = require('node:fs')
const { basename, join } = require('node:path')
const { DatabaseSync } = require('node:sqlite')

const none = { agents: [], migrations: [], projects: [], repositories: [], thread: null, turns: [] }
const file = join(process.argv[1], 'althar.sqlite')

const facts = () => {
  if (!existsSync(file)) return none
  const db = new DatabaseSync(file, { readOnly: true })
  // None where the table isn't there yet, and each column checked, as anything read from disk is.
  const rows = (query) => {
    try {
      return db.prepare(query).all()
    } catch {
      return []
    }
  }
  const texts = (list, ...keys) => list.filter((row) => keys.every((key) => typeof row[key] === 'string'))
  const list = (json) => {
    try {
      const read = JSON.parse(json)
      return Array.isArray(read) ? read.filter((each) => typeof each === 'string') : []
    } catch {
      return []
    }
  }
  /** The owner and name a remote's address carries. */
  const remote = (url) => {
    const found = /[:/]([^/:\s]+)\/([^/\s]+?)(?:\.git)?\/?$/.exec(url)
    return found === null ? [] : [found[1], found[2]].filter(Boolean)
  }
  const bindings = texts(
    rows('SELECT slug, display_name AS name, remote_fingerprints AS remotes FROM repository_bindings'),
    'slug',
    'name',
    'remotes',
  )
  const locations = texts(rows('SELECT path, observed_remotes AS remotes FROM repository_locations'), 'path', 'remotes')
  const folders = texts(rows('SELECT path FROM project_folders'), 'path')
  return {
    ...none,
    migrations: rows('SELECT migration_id AS id, name FROM schema_migrations ORDER BY migration_id'),
    // The person's projects first, the computer's place for chats after them, so each keeps its stand-in.
    projects: texts(
      rows('SELECT * FROM projects').sort((a, b) => Number(a.kind === 'computer') - Number(b.kind === 'computer')),
      'name',
      'slug',
    ).flatMap((project) => [project.name, project.slug]),
    repositories: [
      ...bindings.flatMap((binding) => [binding.slug, binding.name]),
      ...[...locations, ...folders].map((place) => basename(place.path)),
      ...[...bindings, ...locations].flatMap((each) => list(each.remotes).flatMap(remote)),
    ],
  }
}

process.stdout.write(JSON.stringify(facts()))
