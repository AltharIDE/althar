import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'
import { vi } from 'vitest'

import { NotFound, ProjectRefused } from '../../../src/kit/errors/errors'
import { Instance } from '../../../src/store/instance/instance'
import { Policies } from '../../../src/policy/policies'
import { Projects, readFolder } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { HOST, hosted, repository, runtime } from '../../support/support'

/*
 * A project's repositories and names at their edges: a clone with no branch
 * checked out, a repository it doesn't have, a role there is no such thing
 * as, a change that changes nothing, and what Althar renames on its own.
 */

const open = Effect.gen(function* () {
  const projects = yield* Projects
  return yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
})

describe('a folder read before it is opened', () => {
  it.effect('reads a clone with no branch checked out as on none', () =>
    Effect.gen(function* () {
      const path = repository()
      execFileSync('git', ['checkout', '-q', '--detach'], { cwd: path })
      const read = yield* readFolder(path)
      assert.strictEqual(read.kind, 'repository')
      assert.deepInclude(read.repositories[0], { branch: null, remote: null, folder: null })
    }),
  )
})

describe('a folder chosen on a computer with no git', () => {
  it.live('is refused as wanting git, not said to be one git starts in, a repository or not', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const [code, notes] = [repository(), mkdtempSync(join(tmpdir(), 'althar-plain-'))]
      assert.lengthOf((yield* projects.read(notes)).repositories, 0)
      // By the one name it has here: on Windows, Path is PATH, and stubbed by both it would be put back as the stub.
      vi.stubEnv(Object.keys(process.env).find((name) => name.toUpperCase() === 'PATH') ?? 'PATH', join(notes, 'nothing'))
      for (const folder of [code, notes])
        assert.isDefined(((yield* Effect.flip(projects.read(folder))) as { readonly missing?: string }).missing)
    }).pipe(Effect.ensuring(Effect.sync(() => vi.unstubAllEnvs())), Effect.provide(runtime())),
  )
})

describe('a project’s repository, changed', () => {
  it.live('is refused for a repository it doesn’t have, or a role there is no such thing as, and does nothing where nothing changes', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const sql = yield* SqlClient.SqlClient
      const project = yield* open
      const [repository] = yield* projects.repositories(project.projectId)
      const repositoryId = repository?.id ?? ''
      const gone = yield* Effect.flip(projects.setRepository({ projectId: project.projectId, repositoryId: 'repo_gone', role: 'docs' }))
      assert.instanceOf(gone, NotFound)
      const odd = yield* Effect.flip(projects.setRepository({ projectId: project.projectId, repositoryId, role: 'mascot' }))
      assert.deepInclude(odd, { _tag: 'ProjectRefused', reason: 'no_role' })
      assert.instanceOf(odd, ProjectRefused)
      const facts = sql<{ type: string }>`SELECT type FROM record_events WHERE project_id = ${project.projectId} ORDER BY sequence`
      const before = yield* facts
      yield* projects.setRepository({ projectId: project.projectId, repositoryId })
      assert.deepStrictEqual(yield* facts, before)
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a project renamed or inked by Althar itself', () => {
  it.live('is recorded with no command of the person’s', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const sql = yield* SqlClient.SqlClient
      const project = yield* open
      yield* projects.rename(project.projectId, '  Meridian API  ')
      yield* projects.setInk(project.projectId, 'moss')
      const [row] = yield* sql<{ name: string; ink: string }>`SELECT name, ink FROM projects WHERE id = ${project.projectId}`
      assert.deepStrictEqual(row, { name: 'Meridian API', ink: 'moss' })
      const facts = yield* sql<{ type: string; commandId: string | null }>`
        SELECT type, command_id FROM record_events WHERE project_id = ${project.projectId}
          AND type IN ('project.renamed', 'project.ink_set') ORDER BY sequence`
      assert.deepStrictEqual(facts, [
        { type: 'project.renamed', commandId: null },
        { type: 'project.ink_set', commandId: null },
      ])
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a project’s repositories, as its page lists them', () => {
  it.live(
    'says a clone not on this computer by the remote it was added with, a detached one on no branch, and a role it doesn’t know as other',
    () =>
      Effect.gen(function* () {
        const projects = yield* Projects
        const sql = yield* SqlClient.SqlClient
        const { working } = hosted()
        const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
        const [repository] = yield* projects.repositories(project.projectId)
        const bindingId = repository?.id ?? ''

        // Checked out at no branch, here.
        execFileSync('git', ['checkout', '-q', '--detach'], { cwd: working })
        assert.deepInclude((yield* projects.repositories(project.projectId))[0], { branch: null, remote: `${HOST}/meridian/api.git` })

        // A role a later Althar wrote, read as other.
        yield* sql`UPDATE repository_bindings SET role = 'mascot' WHERE id = ${bindingId}`
        assert.strictEqual((yield* projects.repositories(project.projectId))[0]?.role, 'other')

        // Its clone on another computer only, as a project opened there has it.
        yield* sql`DELETE FROM repository_locations WHERE binding_id = ${bindingId}`
        const [elsewhere] = yield* projects.repositories(project.projectId)
        assert.deepInclude(elsewhere, { path: null, branch: null, fork: null })
        assert.isNotNull(elsewhere?.remote)
      }).pipe(Effect.provide(runtime())),
  )
})

describe('a project’s first command rule', () => {
  it.live('is kept where its rules name no command yet', () =>
    Effect.gen(function* () {
      const policies = yield* Policies
      const instance = yield* Instance
      const project = yield* open
      const kept = yield* policies.set(
        project.projectId,
        { commands: [{ pattern: '  npm   test ', decision: 'allow' }] },
        instance.personId,
      )
      assert.deepStrictEqual(kept.commands, [{ pattern: 'npm test', decision: 'allow' }])
    }).pipe(Effect.provide(runtime())),
  )
})
