import type { EventFilter, EventSchedule } from '@althar/contracts'
import { makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { Connections } from '../../../src/connections/connections'
import { Instance } from '../../../src/store/instance/instance'
import { sight } from '../../../src/workflow/tasks/automationEvents'
import { passes, PatternTooSlow } from '../../../src/workflow/tasks/automationFilters'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { fakeConnectors, HOST, hosted, runtime } from '../../support/support'

/*
 * What narrows an automation's event, as a look reads it (docs/plans/automations.md, "Events"): each filter against what
 * the host or the tracker says of the thing, read again only where a listing doesn't say it.
 */

const PATH = ['meridian', 'api']

const filter = (field: EventFilter['field'], match: EventFilter['match'], value: string): EventFilter => ({ field, match, value })

/** A project on a fake GitHub, what the test set there to be sighted. */
const onGitHub = (set: (github: ReturnType<typeof makeFakeService>) => void) => {
  const at = hosted()
  const github = makeFakeService({ product: 'github', pushUrl: () => at.bare })
  github.addRepository(PATH)
  set(github)
  const project = Effect.gen(function* () {
    const { personId: actorId } = yield* Instance
    yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId, webUrl: HOST })
    const opened = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: at.working })
    return opened.projectId as ProjectId
  })
  /** What a look sights, by its title; or why it couldn't look. */
  const looking = (projectId: ProjectId) => (schedule: EventSchedule) =>
    Effect.map(sight(projectId, schedule, { automationId: 'none', since: '2020-01-01T00:00:00Z', last: null, listed: 20 }), (found) =>
      'sightings' in found ? found.sightings.map((one) => one.title).toSorted() : found.failed,
    )
  return { github, project, looking, layer: runtime(':memory:', {}, { connectors: fakeConnectors({ github }) }) }
}

describe('what narrows an automation’s event', () => {
  it.live('takes the pull requests whose title, author and target every filter holds of, in any case', () => {
    const { project, looking, layer } = onGitHub((github) => {
      const open = (title: string, author: string, target?: string) =>
        github.addPullRequest({ path: PATH, title, author, body: '', ...(target === undefined ? {} : { target }) })
      open('fix: the login', 'nine')
      open('Fix(api): the export', 'dependabot')
      open('Prefix the logs', 'nine')
      open('feat: refunds', 'nine', 'release/2')
    })
    return Effect.gen(function* () {
      const look = looking(yield* project)
      const opened = (...only: ReadonlyArray<EventFilter>) =>
        look({ every: 'pullRequestOpened', ...(only.length === 0 ? {} : { only }) } as EventSchedule)
      assert.lengthOf(yield* opened(), 4)
      assert.deepStrictEqual(yield* opened(filter('title', 'contains', 'fix')), [
        '#1 fix: the login',
        '#2 Fix(api): the export',
        '#3 Prefix the logs',
      ])
      assert.deepStrictEqual(yield* opened(filter('title', 'matches', '^fix(\\(.+\\))?:')), [
        '#1 fix: the login',
        '#2 Fix(api): the export',
      ])
      assert.deepStrictEqual(yield* opened(filter('title', 'matches', '^fix'), filter('author', 'isNot', 'Dependabot')), [
        '#1 fix: the login',
      ])
      assert.deepStrictEqual(yield* opened(filter('target', 'matches', '^release/')), ['#4 feat: refunds'])
      assert.deepStrictEqual(yield* opened(filter('title', 'excludes', 'fix'), filter('target', 'is', 'main')), [])
    }).pipe(Effect.provide(layer))
  })

  it.live('reads the names of the checks that failed only where a filter asks, and a comment’s words and who wrote it', () => {
    const { project, looking, layer } = onGitHub((github) => {
      for (const title of ['One', 'Two']) github.addPullRequest({ path: PATH, title, author: 'nine', body: '' })
      github.setChecks(1, [
        { name: 'unit tests', state: 'failed' },
        { name: 'lint', state: 'passed' },
      ])
      github.setChecks(2, [{ name: 'lint', state: 'failed' }])
      github.commentAs(1, 'nine', 'Please /rebase this')
      github.commentAs(2, 'ten', 'Looks good')
    })
    return Effect.gen(function* () {
      const look = looking(yield* project)
      assert.deepStrictEqual(yield* look({ every: 'checksFailed' }), ['#1 One', '#2 Two'])
      // A check that passed isn't one that failed.
      assert.deepStrictEqual(yield* look({ every: 'checksFailed', only: [filter('check', 'is', 'lint')] }), ['#2 Two'])
      assert.deepStrictEqual(yield* look({ every: 'checksFailed', only: [filter('check', 'matches', '^unit')] }), ['#1 One'])
      assert.deepStrictEqual(yield* look({ every: 'pullRequestCommented' }), ['#1 One', '#2 Two'])
      assert.deepStrictEqual(yield* look({ every: 'pullRequestCommented', only: [filter('comment', 'matches', '/re(base|run)\\b')] }), [
        '#1 One',
      ])
      assert.deepStrictEqual(yield* look({ every: 'pullRequestCommented', only: [filter('commenter', 'is', 'ten')] }), ['#2 Two'])
    }).pipe(Effect.provide(layer))
  })

  it.live('takes every failing pull request as so on its first look, past those whose checks it reads', () => {
    const { project, layer } = onGitHub((github) => {
      for (let n = 1; n <= 22; n += 1) {
        github.addPullRequest({ path: PATH, title: `Change ${n}`, author: 'nine', body: '' })
        github.setChecks(n, [{ name: 'e2e', state: 'failed' }])
      }
    })
    return Effect.gen(function* () {
      const projectId = yield* project
      const sighted = (first: boolean) =>
        Effect.map(
          sight(
            projectId,
            { every: 'checksFailed', only: [filter('check', 'is', 'e2e')] },
            { automationId: 'none', since: '2020-01-01T00:00:00Z', last: null, listed: 50, first },
          ),
          (found) => ('sightings' in found ? found.sightings.length : 0),
        )
      assert.strictEqual(yield* sighted(true), 22)
      assert.strictEqual(yield* sighted(false), 20)
    }).pipe(Effect.provide(layer))
  })

  it.live('lets the thread go between texts a pattern reads', () =>
    Effect.gen(function* () {
      let answered = false
      setImmediate(() => (answered = true))
      const check = Array.from({ length: 50 }, (_, n) => `unit ${n}`)
      assert.isFalse(yield* passes({ every: 'checksFailed', only: [filter('check', 'matches', '^e2e')] }, { check }))
      assert.isTrue(answered)
    }),
  )

  it.live('takes the issues with a label that is, contains or matches what it says, and by their title', () => {
    const { project, looking, layer } = onGitHub((github) => {
      github.addIssue({ ref: 'meridian/api#7', title: 'Export is broken', with: { labels: ['bug', 'area/export'] } })
      github.addIssue({ ref: 'meridian/api#8', title: 'Sign in loops', with: { labels: ['bugfix', 'area/auth'] } })
      github.addIssue({ ref: 'meridian/api#9', title: 'A wish', with: { labels: ['idea'] } })
    })
    return Effect.gen(function* () {
      const look = looking(yield* project)
      assert.deepStrictEqual(yield* look({ every: 'issueLabeled', label: 'bug' }), ['#7 Export is broken'])
      assert.deepStrictEqual(yield* look({ every: 'issueLabeled', label: 'bug', match: 'contains' }), [
        '#7 Export is broken',
        '#8 Sign in loops',
      ])
      assert.deepStrictEqual(yield* look({ every: 'issueLabeled', label: '^area/(auth|billing)$', match: 'matches' }), ['#8 Sign in loops'])
      assert.deepStrictEqual(
        yield* look({ every: 'issueLabeled', label: '^area/', match: 'matches', only: [filter('title', 'contains', 'export')] }),
        ['#7 Export is broken'],
      )
      assert.deepStrictEqual(yield* look({ every: 'issueOpened', only: [filter('label', 'isNot', 'idea')] }), [
        '#7 Export is broken',
        '#8 Sign in loops',
      ])
    }).pipe(Effect.provide(layer))
  })

  it.live('stops a pattern that takes too long, and says which', () => {
    const slow = '^(a+)+$'
    const text = `${'a'.repeat(60)}!`
    const { project, looking, layer } = onGitHub((github) => {
      github.addPullRequest({ path: PATH, title: text, author: 'nine', body: '' })
      github.addIssue({ ref: 'meridian/api#7', title: 'One', with: { labels: [text] } })
    })
    return Effect.gen(function* () {
      const only = [filter('title', 'matches', slow)]
      const refused = yield* Effect.flip(passes({ every: 'pullRequestOpened', only }, { title: [text] }))
      assert.instanceOf(refused, PatternTooSlow)
      // The next pattern is matched as any.
      assert.isTrue(yield* passes({ every: 'pullRequestOpened', only }, { title: ['aaa'] }))
      const look = looking(yield* project)
      assert.strictEqual(yield* look({ every: 'pullRequestOpened', only }), refused.message)
      assert.strictEqual(yield* look({ every: 'issueLabeled', label: slow, match: 'matches' }), refused.message)
    }).pipe(Effect.provide(layer))
  })
})
