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
  // This computer's own place for chats is no project of the person's: its name and folder are Althar's words, and hidden
  // they would garble what a report says of "this computer". A store from before places has no kind.
  const all = rows('SELECT * FROM projects')
  const own = new Set(all.flatMap((project) => (project.kind === 'computer' ? [project.id] : [])))
  const folders = texts(rows('SELECT * FROM project_folders'), 'path').filter((folder) => !own.has(folder.project_id))
  return {
    ...none,
    migrations: rows('SELECT migration_id AS id, name FROM schema_migrations ORDER BY migration_id'),
    projects: texts(all, 'name', 'slug')
      .filter((project) => project.kind !== 'computer')
      .flatMap((project) => [project.name, project.slug]),
    repositories: [
      ...bindings.flatMap((binding) => [binding.slug, binding.name]),
      ...[...locations, ...folders].map((place) => basename(place.path)),
      ...[...bindings, ...locations].flatMap((each) => list(each.remotes).flatMap(remote)),
    ],
  }
}

process.stdout.write(JSON.stringify(facts()))
