import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import type { Credential } from '../../src/credentials/credential'
import type { ChosenField, IssueChange, Product } from '../../src/model/model'
import { byToken, routed } from '../../src/testing'
import { stubFetch } from '../stub'
import { makeFakeService } from '../held'

/* The fake as a tracker: its issues moved, changed, filed and commented on, as each product's adapter does it. */

const team = (product: Product) => {
  const fake = makeFakeService({ product })
  fake.addContainer({ id: 'team-1', key: 'MER', name: 'Meridian' })
  return { fake, issue: fake.addIssue({ ref: 'MER-1', title: 'Refunds skip: the rate limit!' }) }
}

const FIELDS: ReadonlyArray<ChosenField> = ['status', 'labels', 'assignee', 'project', 'milestone', 'cycle', 'type', 'components']

const sam = { id: 'user-sam', name: 'Sam Rivera' }
const you = { id: '1', name: 'You' }

describe('the fake’s issues', () => {
  it.effect('are read in any case, listed and commented on, and begun once', () =>
    Effect.gen(function* () {
      const { fake, issue } = team('linear')
      const card = fake.addIssue({ ref: 'meridian/api#4', key: 'four', title: 'A card', body: 'Said.' })
      assert.strictEqual((yield* fake.issue('mer-1')).id, issue.id)
      assert.strictEqual((yield* fake.issue('meridian/api#4')).url, 'https://github.com/meridian/api/issues/4')
      assert.strictEqual(issue.url, 'https://linear.app/fake/issue/MER-1/refunds-skip-the-rate-limit-')
      assert.strictEqual((yield* Effect.flip(fake.issue('MER-9'))).message, 'No issue MER-9')
      assert.lengthOf(yield* fake.mine(), 2)
      assert.lengthOf(yield* fake.mine({ limit: 1 }), 1)
      assert.lengthOf(yield* fake.mine({ container: 'meridian/api' }), 1)
      yield* fake.comment(issue, 'First.')
      yield* fake.comment(issue, 'Second.')
      yield* fake.comment(issue, 'Third.')
      assert.deepStrictEqual(
        (yield* fake.comments(issue, 2)).map(({ body }) => body),
        ['Second.', 'Third.'],
      )
      assert.lengthOf(yield* fake.comments(card, 2), 0)
      yield* fake.link(issue, { url: 'https://example.com', title: 'Example' })
      assert.deepStrictEqual(fake.linksOn('MER-1'), [{ url: 'https://example.com', title: 'Example' }])
      assert.lengthOf(fake.linksOn('MER-9'), 0)
      assert.lengthOf(fake.issueComments('MER-1'), 3)
      assert.lengthOf(fake.issueComments('MER-9'), 0)
      assert.deepStrictEqual(yield* fake.start(issue), { moved: true, status: { name: 'In Progress', category: 'started' } })
      assert.isFalse((yield* fake.start(issue)).moved)
      // One it hasn't is begun all the same, as it was given.
      assert.isTrue((yield* fake.start({ ...issue, ref: 'MER-7' })).moved)
    }),
  )

  it.effect('are set to what each product’s adapter lists, and refused what it has no field for', () =>
    Effect.gen(function* () {
      for (const product of ['linear', 'jira_cloud', 'jira_dc', 'trello', 'clickup', 'github', 'gitlab', 'bitbucket_cloud'] as const) {
        const { fake, issue } = team(product)
        fake.addRepository(['meridian', 'api'])
        const offered = yield* Effect.forEach(FIELDS, (field) => Effect.exit(fake.choices(issue, field)))
        assert.strictEqual(
          offered.filter(({ _tag }) => _tag === 'Success').length,
          FIELDS.filter((field) => fake.capabilities.changes.includes(field)).length,
        )
        assert.lengthOf(yield* fake.choicesIn('team-1', 'status'), 6)
        assert.lengthOf(yield* fake.choicesIn('meridian/api', 'status'), 2)
        assert.strictEqual((yield* Effect.flip(fake.choicesIn('team-9', 'status'))).reason, 'not_found')
      }
    }),
  )

  it.effect('are changed field by field, each as asked, and by nothing more', () =>
    Effect.gen(function* () {
      const { fake, issue } = team('linear')
      fake.addIssue({ ref: 'MER-2', title: 'Payments' })
      const change = (wanted: IssueChange) => fake.update(issue, wanted)
      const set = yield* change({
        status: { id: 'in review', name: 'IN REVIEW' },
        priority: 'none',
        assignee: { add: [you, sam], remove: [] },
        labels: {
          add: [
            { id: 'l-1', name: 'bug' },
            { id: 'l-1', name: 'bug' },
          ],
          remove: [],
        },
        project: { id: 'p-1', name: 'Q4 launch' },
        milestone: { id: 'm-1', name: 'Beta' },
        cycle: { id: 'c-1', name: 'Cycle 12' },
        parent: { id: 'issue-2', ref: 'MER-2', key: 'MER-2' },
        estimate: 3,
        due: '2026-11-30',
        title: 'Renamed',
        description: 'Said again.',
      })
      assert.deepStrictEqual(
        [set.status.name, set.priority?.name, set.labels, set.cycle],
        ['In Review', 'No priority', ['bug'], 'Cycle 12'],
      )
      assert.deepStrictEqual(set.parent, { key: 'MER-2', title: 'Payments' })
      // One assignee, the last put on.
      assert.deepStrictEqual(
        set.assignees.map(({ login }) => login),
        ['sam'],
      )
      assert.lengthOf((yield* change({ assignee: { add: [], remove: [sam] } })).assignees, 0)
      const cleared = yield* change({
        close: true,
        priority: 'high',
        assignee: null,
        labels: { add: [{ id: 'l-2', name: 'docs' }], remove: [{ id: 'l-1', name: 'BUG' }] },
        project: null,
        milestone: null,
        cycle: null,
        parent: null,
        estimate: null,
        due: null,
      })
      assert.deepStrictEqual([cleared.status.name, cleared.labels, cleared.project, cleared.parent], ['Done', ['docs'], null, null])
      assert.isNull((yield* change({ parent: { id: 'x', ref: 'MER-9', key: 'MER-9' } })).parent)
      assert.strictEqual((yield* Effect.flip(change({ status: { id: 'x', name: 'Nowhere' } }))).message, 'No such status')
      assert.strictEqual((yield* Effect.flip(change({ type: { id: 'x', name: 'Bug' } }))).reason, 'rejected')
      assert.strictEqual((yield* Effect.flip(fake.update({ ...issue, ref: 'MER-9' }, { title: 'x' }))).reason, 'not_found')
      assert.lengthOf(fake.issueChanges, 4)
    }),
  )

  it.effect('have as many people as their tracker lets them, and a kind and components where it has them', () =>
    Effect.gen(function* () {
      const github = makeFakeService()
      const issue = github.addIssue({ ref: 'meridian/api#1', title: 'Refunds' })
      const both = yield* github.update(issue, { assignee: { add: [sam, you], remove: [] }, type: { id: 't', name: 'Bug' }, close: true })
      assert.deepStrictEqual([both.assignees.map(({ login }) => login), both.type, both.status.name], [['you', 'sam'], 'Bug', 'Closed'])
      const one = yield* github.update(issue, { assignee: { add: [], remove: [you] } })
      assert.deepStrictEqual(
        one.assignees.map(({ login }) => login),
        ['sam'],
      )
      const jira = team('jira_cloud')
      const parts = yield* jira.fake.update(jira.issue, { components: [{ id: 'c', name: 'API' }] })
      assert.deepStrictEqual(parts.components, ['API'])
    }),
  )

  it.effect('are filed with what their tracker sets as it files one, and no more', () =>
    Effect.gen(function* () {
      const { fake } = team('linear')
      const draft = { title: 'New', body: 'Said.', labels: ['bug'] }
      const filed = yield* fake.create('team-1', {
        ...draft,
        priority: 'none',
        fields: { due: '2026-11-30', assignee: { add: [you], remove: [] } },
      })
      assert.deepStrictEqual([filed.ref, filed.priority?.name, filed.due], ['MER-2', 'No priority', '2026-11-30'])
      // Put on it as it was filed, it still isn't among those that were the account's as they were added.
      assert.lengthOf(yield* fake.mine(), 1)
      assert.strictEqual((yield* fake.create('team-1', { ...draft, priority: 'urgent' })).priority?.name, 'urgent')
      // A status it hasn't is left as it was made.
      const kept = yield* fake.create('team-1', { ...draft, fields: { status: { id: 'x', name: 'Nowhere' } } })
      assert.strictEqual(kept.status.name, 'Todo')
      const refused = yield* Effect.flip(fake.create('team-1', { ...draft, fields: { title: 'Another' } }))
      assert.strictEqual(refused.message, 'The fake files no title')
      const github = makeFakeService()
      github.addRepository(['Meridian', 'api'])
      assert.isNull((yield* github.create('Meridian/api', { ...draft, priority: 'high' })).priority)
      // A container added again is in place of the one it was.
      fake.addContainer({ id: 'team-1', name: 'Renamed' })
      assert.deepStrictEqual(yield* fake.containers(), [{ id: 'team-1', key: null, name: 'Renamed' }])
    }),
  )
})

describe('several fakes of one product', () => {
  const { fetch } = stubFetch([])
  const at = (token: string) => ({
    fetch,
    apiUrl: '',
    webUrl: '',
    credential: Effect.succeed<Credential>({ kind: 'key', token }),
  })

  it.effect('are each reached by their own token, and the first by any other', () =>
    Effect.gen(function* () {
      const [first, second] = [team('linear').fake, team('linear').fake]
      const services = byToken({ one: first, two: second })
      const [mine, theirs, others] = [services.tracker(at('one')), services.tracker(at('two')), services.tracker(at('three'))]
      const issue = yield* theirs.issue('MER-1')
      yield* theirs.account
      yield* theirs.mine()
      yield* theirs.find({ state: 'open', limit: 5 })
      yield* theirs.comment(issue, 'Said.')
      assert.lengthOf(yield* theirs.comments(issue, 5), 1)
      yield* theirs.link(issue, { url: 'https://example.com', title: 'Example' })
      yield* theirs.start(issue)
      yield* theirs.containers()
      yield* theirs.create('team-1', { title: 'New', body: '', labels: [] })
      yield* theirs.choices(issue, 'status')
      yield* theirs.choicesIn('team-1', 'status')
      yield* theirs.update(issue, { title: 'Renamed' })
      assert.lengthOf(first.calls, 0)
      assert.lengthOf(second.calls, 13)
      yield* mine.account
      yield* others.account
      assert.lengthOf(first.calls, 2)
      assert.throws(() => byToken({}), 'byToken needs a fake')
      const one = routed(() => first)
      assert.strictEqual(one.tracker(at('')).product, 'linear')
    }),
  )
})
