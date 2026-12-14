import { parseRemote } from '@althar/connectors'
import { Effect, Option, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { canonicalHost } from '../../kit/git/sshHosts'
import type { QueriesKit } from './kit'
import type { Queries } from './queries'

/*
 * What a link that opens Althar names (contracts' `draftLinkIn`): the
 * projects it may mean, for the window to draft its task in, or to say it
 * has none. A project by its id, which is what Althar's own links give; or
 * one of its repositories as its code host names it, which is what a link
 * written in an issue, a README or a script knows. The repository is told by
 * its remotes as Althar keeps them, never guessed from a folder's name: an
 * SSH alias's host isn't the code host's, so a link that names a host finds
 * a repository whose remote goes through one only by its path.
 */

/** A repository as a link names it: its path on its code host, in lower case, and that host where the link says one. */
export interface NamedRepository {
  readonly host: string | null
  readonly path: string
}

/** The repository a link names, or null where it names none: acme/api, github.com/acme/api, its address there, or its remote. */
export const repositoryNamed = (named: string): NamedRepository | null => {
  const text = named.trim()
  // An address (https://github.com/acme/api) or a remote as git writes it (git@github.com:acme/api.git).
  if (text.includes('://') || /^[^@\s/]+@[^:/\s]+:/.test(text)) {
    const remote = parseRemote(text)
    return remote === null ? null : { host: canonicalHost(remote.host), path: remote.path.join('/').toLowerCase() }
  }
  // A folder on a computer is no repository's name on its host.
  if (/^[/~.]|\\/.test(text)) return null
  const parts = text
    .replace(/\.git\/?$/, '')
    .split('/')
    .filter((part) => part !== '')
  if (parts.length < 2 || parts.some((part) => /\s/.test(part))) return null
  // A first part with a dot in it is the host's name, where a path follows it: github.com/acme/api.
  const [first = '', ...rest] = parts
  return first.includes('.') && rest.length >= 2
    ? { host: canonicalHost(first), path: rest.join('/').toLowerCase() }
    : { host: null, path: parts.join('/').toLowerCase() }
}

/** Whether a remote is the repository named: the same path, on the same host where the link says one. */
const isNamed = (named: NamedRepository, remote: string) => {
  const read = parseRemote(remote)
  return (
    read !== null && read.path.join('/').toLowerCase() === named.path && (named.host === null || canonicalHost(read.host) === named.host)
  )
}

const Remotes = Schema.fromJsonString(Schema.Array(Schema.String))

export const linkReads = ({ run, onReaders }: QueriesKit) => {
  /** The projects not archived that `named` names, newest first; never this computer's place for chats, which is none. */
  const projectsNamed = (named: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const rows = yield* sql<{ id: string; remotes: string | null }>`
        SELECT p.id, b.remote_fingerprints AS remotes FROM projects p
        LEFT JOIN repository_bindings b ON b.project_id = p.id AND b.detached_at IS NULL
        WHERE p.archived_at IS NULL AND p.kind = 'repository' ORDER BY p.created_at DESC, p.id DESC, b.created_at, b.rowid`
      if (rows.some((row) => row.id === named)) return [named]
      const repository = repositoryNamed(named)
      if (repository === null) return []
      const found = rows.filter((row) =>
        Option.getOrElse(Schema.decodeUnknownOption(Remotes)(row.remotes), (): ReadonlyArray<string> => []).some((remote) =>
          isNamed(repository, remote),
        ),
      )
      return [...new Set(found.map((row) => row.id))]
    })

  return {
    projectsNamed: (named) => run(onReaders(projectsNamed(named))),
  } satisfies Partial<Queries['Service']>
}
