import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { repositoryNamed } from '../../../src/read/queries/links'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { repository, runtime } from '../../support/support'

/*
 * What a link that opens Althar names (read/queries/links.ts): a project by
 * its id, or by a repository of it, as its code host names it, told by its
 * remotes, never by a folder's name.
 */

const withQueries = () => Queries.layer.pipe(Layer.provideMerge(runtime(':memory:')))

/** A project made with a repository whose remotes are these. */
const project = (...remotes: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const sql = yield* SqlClient.SqlClient
    const { projectId } = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    yield* sql`UPDATE repository_bindings SET remote_fingerprints = ${JSON.stringify(remotes)} WHERE project_id = ${projectId}`
    return projectId
  })

describe('the repository a link names', () => {
  it('is its path on its code host, with the host where the link says one', () => {
    assert.deepStrictEqual(repositoryNamed('Acme/API'), { host: null, path: 'acme/api' })
    assert.deepStrictEqual(repositoryNamed('acme/platform/api.git'), { host: null, path: 'acme/platform/api' })
    assert.deepStrictEqual(repositoryNamed('github.com/acme/api'), { host: 'github.com', path: 'acme/api' })
    assert.deepStrictEqual(repositoryNamed('https://GitHub.com/acme/api/'), { host: 'github.com', path: 'acme/api' })
    assert.deepStrictEqual(repositoryNamed('git@gitlab.com:acme/platform/api.git'), { host: 'gitlab.com', path: 'acme/platform/api' })
    assert.deepStrictEqual(repositoryNamed('ssh://git@ssh.github.com:443/acme/api.git'), { host: 'github.com', path: 'acme/api' })
  })

  it('is none where the link names a project, a folder or nothing like a repository', () => {
    for (const named of [
      'api',
      'proj_0190aa',
      '/Users/me/code/api',
      '~/code/acme/api',
      'C:\\code\\acme\\api',
      'acme / api',
      'file:///Users/me/code/api',
      'https://github.com/acme',
    ])
      assert.isNull(repositoryNamed(named))
  })
})

describe('the projects a link names', () => {
  it.live('is the project whose id it is, else each with the repository it names, newest first', () =>
    Effect.gen(function* () {
      const queries = yield* Queries
      const sql = yield* SqlClient.SqlClient
      const api = yield* project('git@github.com:Acme/api.git', 'https://github.com/acme-fork/api.git')
      const web = yield* project('https://gitlab.com/acme/web.git')
      const alias = yield* project('git@github.com-work:acme/tools.git')
      const again = yield* project('https://github.com/acme/api')
      assert.deepStrictEqual(yield* queries.projectsNamed(web), [web])
      assert.deepStrictEqual(yield* queries.projectsNamed('acme/web'), [web])
      assert.deepStrictEqual(yield* queries.projectsNamed('gitlab.com/acme/web'), [web])
      assert.deepStrictEqual(yield* queries.projectsNamed('https://gitlab.com/acme/web'), [web])
      // On another host, it is another repository.
      assert.deepStrictEqual(yield* queries.projectsNamed('github.com/acme/web'), [])
      // A fork's remote names it too; two projects with the same one are both named, the newest first.
      assert.deepStrictEqual(yield* queries.projectsNamed('acme-fork/api'), [api])
      assert.deepStrictEqual(yield* queries.projectsNamed('ACME/API'), [again, api])
      // A remote through an SSH alias is found by its path, not by a host the link names.
      assert.deepStrictEqual(yield* queries.projectsNamed('acme/tools'), [alias])
      assert.deepStrictEqual(yield* queries.projectsNamed('github.com/acme/tools'), [])
      // Nothing by a folder's name, nor what Althar hasn't.
      for (const named of ['api', 'acme', 'acme/mobile', 'proj_00000000000000000000000000000000'])
        assert.deepStrictEqual(yield* queries.projectsNamed(named), [])
      // A project removed from Althar is named by nothing.
      yield* sql`UPDATE projects SET archived_at = ${new Date().toISOString()} WHERE id = ${again}`
      assert.deepStrictEqual(yield* queries.projectsNamed('acme/api'), [api])
      assert.deepStrictEqual(yield* queries.projectsNamed(again), [])
    }).pipe(Effect.provide(withQueries())),
  )
})
