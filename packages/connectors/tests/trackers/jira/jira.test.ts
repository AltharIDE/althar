import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import type { Credential } from '../../../src/credentials/credential'
import { categoryOf, type Found, priorityFor, withoutTrailingSlashes } from '../../../src/trackers/jira/jira'
import type { Issue, IssueQuery } from '../../../src/model/model'
import { products } from '../../../src/products/products'
import { type Route, stubFetch } from '../../stub'
import { jiraLabelOf, jqlFor, levelOf, makeJiraCloud, makeJiraDataCenter, siteOf } from '../../held'

/*
 * The answers here are real ones, trimmed: Jira Cloud's from the Hibernate
 * project's public site (hibernate.atlassian.net), Data Center's from the
 * Apache Software Foundation's (issues.apache.org/jira), read anonymously on
 * 7 October 2026. `/myself` and what a write answers need an account, so
 * those follow Atlassian's documented shapes.
 */

const SITE = 'https://hibernate.atlassian.net'
const CLOUD = `${SITE}/rest/api/3`
const INSTANCE = 'https://issues.apache.org/jira'
const DC = `${INSTANCE}/rest/api/2`
const FIELDS =
  'fields=summary,description,status,priority,assignee,labels,project,updated,created,resolution,fixVersions,components,parent,issuetype,duedate'
const GATEWAY = 'https://api.atlassian.com/ex/jira/0aeb68bb-8040-48f1-9994-30e61701adb4/rest/api/3'

const cloud = (routes: ReadonlyArray<Route>, webUrl = `${SITE}/`) => {
  const { fetch, sent } = stubFetch(routes)
  const credential = Effect.succeed<Credential>({ kind: 'basic', user: 'you@meridian.dev', token: 'ATATT3x' })
  return { tracker: makeJiraCloud({ fetch, apiUrl: products.jira_cloud.apiFor(webUrl), webUrl, credential }), sent }
}

const dataCenter = (routes: ReadonlyArray<Route>) => {
  const { fetch, sent } = stubFetch(routes)
  const credential = Effect.succeed<Credential>({ kind: 'bearer', token: 'NjQ5pat' })
  return { tracker: makeJiraDataCenter({ fetch, apiUrl: DC, webUrl: INSTANCE, credential }), sent }
}

/** HHH-20844, trimmed, with HHH-1’s assignee and HHH-20479’s label. */
const cloudIssue = (fields: Record<string, unknown> = {}) => ({
  expand: 'renderedFields,names,schema,operations,editmeta,changelog,versionedRepresentations',
  id: '115161',
  self: `${CLOUD}/issue/115161`,
  key: 'HHH-20844',
  fields: {
    summary: '@MapKey on an association whose target has a composite id fails during bootstrap',
    description: {
      type: 'doc',
      version: 1,
      content: [
        {
          type: 'paragraph',
          content: [
            { type: 'text', text: 'Building the ' },
            { type: 'text', text: 'SessionFactory', marks: [{ type: 'code' }] },
            { type: 'text', text: ' aborts with a ' },
            { type: 'text', text: 'java.lang.AssertionError', marks: [{ type: 'code' }] },
            { type: 'text', text: ':' },
          ],
          attrs: { localId: 'c81f0cd34f98' },
        },
        {
          type: 'codeBlock',
          attrs: { language: 'java', localId: 'ee16aa25-3003-414f-85ce-175039626fe4', wrap: true },
          content: [
            {
              type: 'text',
              text: 'java.lang.AssertionError\n    at org.hibernate.metamodel.mapping.internal.MappingModelCreationHelper.getPropertyOrder(MappingModelCreationHelper.java:1256)',
            },
          ],
        },
        { type: 'heading', attrs: { level: 2, localId: '44773ed8f6a1' }, content: [{ type: 'text', text: 'Trigger' }] },
        {
          type: 'paragraph',
          content: [
            { type: 'text', text: 'If the identifier is ' },
            { type: 'text', text: 'not', marks: [{ type: 'em' }] },
            { type: 'text', text: ' composite, ' },
            { type: 'text', text: 'getPropertyOrder', marks: [{ type: 'code' }] },
            { type: 'text', text: ' returns early.' },
          ],
        },
        { type: 'rule', attrs: { localId: '6e62d3c8a9ac' } },
        { type: 'paragraph', content: [{ type: 'text', text: 'Please find a reproducer attached.' }], attrs: { localId: 'd99515dafa88' } },
      ],
    },
    status: {
      self: `${CLOUD}/status/10002`,
      description: 'This issue’s work was completed and there is a pull request which is awaiting review.',
      iconUrl: `${SITE}/images/icons/statuses/document.png`,
      name: 'Waiting for review',
      id: '10002',
      statusCategory: { self: `${CLOUD}/statuscategory/4`, id: 4, key: 'indeterminate', colorName: 'yellow', name: 'In Progress' },
    },
    priority: { self: `${CLOUD}/priority/3`, iconUrl: `${SITE}/images/icons/priorities/major_new.svg`, name: 'Major', id: '3' },
    assignee: {
      self: `${CLOUD}/user?accountId=557058%3Aaafa2e9a-7a21-4c62-bf4a-050acb31276c`,
      accountId: '557058:aafa2e9a-7a21-4c62-bf4a-050acb31276c',
      displayName: 'Steve Ebersole',
      active: true,
      timeZone: 'America/Los_Angeles',
      accountType: 'atlassian',
    },
    labels: ['good-first-issue'],
    project: {
      self: `${CLOUD}/project/10031`,
      id: '10031',
      key: 'HHH',
      name: 'Hibernate ORM',
      projectTypeKey: 'software',
      simplified: false,
    },
    updated: '2026-10-07T08:26:17.722-0700',
    created: '2026-10-01T05:12:40.118-0700',
    resolution: null,
    fixVersions: [],
    components: [],
    issuetype: { self: `${CLOUD}/issuetype/1`, id: '1', name: 'Bug', subtask: false },
    duedate: null,
    ...fields,
  },
})

/** KAFKA-21043, trimmed. */
const dcIssue = (fields: Record<string, unknown> = {}) => ({
  expand: 'operations,versionedRepresentations,editmeta,changelog,renderedFields',
  id: '13665242',
  self: `${DC}/issue/13665242`,
  key: 'KAFKA-21043',
  fields: {
    summary: '(SASL/OAUTHBEARER) LoginManager cache omits the class loader, so the credential refresh thread outlives its deployment',
    description: [
      '{{LoginManager}} caches instances by JAAS configuration, login class, login',
      'callback class and the {{sasl.*}} configs.',
      'h3. Sequence',
      ' # Deployment A creates a client. Its LoginManager is cached and',
      '{{ExpiringCredentialRefreshingLogin}} starts a refresh thread.',
      ' # Deployment B creates a client with the same JAAS configuration.',
      'h3. Observed failure',
      '{code:java}',
      'javax.security.auth.login.LoginException: java.lang.IllegalStateException: Trying to access closed classloader',
      '    at javax.security.auth.login.LoginContext.invoke(LoginContext.java:691)',
      '{code}',
      '||Change||Key||',
      '|KIP-83 / KAFKA-4180 (0.10.2.0)|JAAS config|',
      '|KAFKA-14676 (3.3.3, 3.4.1, 3.5.0)|+ all {{sasl.*}} configs|',
    ].join('\r\n'),
    status: {
      self: `${DC}/status/1`,
      description: 'The issue is open and ready for the assignee to start work on it.',
      iconUrl: `${INSTANCE}/images/icons/statuses/open.png`,
      name: 'Open',
      id: '1',
      statusCategory: { self: `${DC}/statuscategory/2`, id: 2, key: 'new', colorName: 'blue-gray', name: 'To Do' },
    },
    priority: { self: `${DC}/priority/3`, iconUrl: `${INSTANCE}/images/icons/priorities/major.svg`, name: 'Major', id: '3' },
    assignee: {
      self: `${DC}/user?username=seokmoyoo`,
      name: 'seokmoyoo',
      key: 'JIRAUSER314554',
      displayName: 'Seokmo Yoo',
      active: true,
      timeZone: 'Etc/UTC',
    },
    labels: [],
    project: { self: `${DC}/project/12311720`, id: '12311720', key: 'KAFKA', name: 'Kafka', projectTypeKey: 'software' },
    updated: '2026-10-07T03:24:57.000+0000',
    created: '2026-10-02T11:40:03.000+0000',
    resolution: null,
    fixVersions: [],
    components: [],
    issuetype: { self: `${DC}/issuetype/1`, id: '1', name: 'Bug', subtask: false },
    duedate: null,
    ...fields,
  },
})

const issue = (overrides: Partial<Issue> = {}): Issue => ({
  id: '115161',
  ref: 'HHH-20844',
  key: 'HHH-20844',
  title: 't',
  body: '',
  url: `${SITE}/browse/HHH-20844`,
  status: { name: 'Waiting for review', category: 'started' },
  priority: null,
  assignees: [],
  labels: [],
  container: 'Hibernate ORM',
  updatedAt: '2026-10-07T15:26:17.722Z',
  ...overrides,
})

/** A search's JQL, read back from the URL it went to. */
const jqlOf = (url: string | undefined) => new URL(url ?? 'https://x').searchParams.get('jql')

describe('Jira, either edition', () => {
  it('reads a status’s category, telling a resolution that wasn’t done', () => {
    assert.deepStrictEqual(
      [
        categoryOf('new', 'To Do', null),
        categoryOf('new', 'Backlog', null),
        categoryOf('new', 'Needs Triage', null),
        categoryOf(undefined, 'Planning', null),
        categoryOf('indeterminate', 'Waiting for review', null),
        categoryOf('done', 'Closed', 'Fixed'),
        categoryOf('done', 'Done', null),
      ],
      ['todo', 'backlog', 'triage', 'todo', 'started', 'done', 'done'],
    )
    // Resolutions from the two public instances.
    for (const resolution of [
      "Won't Do",
      'Won’t Fix',
      'Duplicate',
      'Cannot Reproduce',
      'Invalid',
      'Not A Problem',
      'Rejected',
      'Out of Date',
    ])
      assert.strictEqual(categoryOf('done', 'Closed', resolution), 'cancelled', resolution)
    for (const resolution of ['Fixed', 'Done', 'Implemented', 'Resolved', 'Delivered'])
      assert.strictEqual(categoryOf('done', 'Resolved', resolution), 'done')
  })

  it('finds a site’s priority for a level by Jira’s own name first, then by any of that level', () => {
    const site = [
      { id: '1', name: 'Blocker' },
      { id: '2', name: 'Highest' },
      { id: '3', name: 'Minor' },
    ]
    assert.deepStrictEqual(
      (['urgent', 'low', 'medium'] as const).map((level) => priorityFor(site, level)?.id),
      ['2', '3', undefined],
    )
  })

  it('reads a priority’s level by its name, and a site’s own name as medium', () => {
    assert.deepStrictEqual(['Highest', 'High', 'Medium', 'Low', 'Lowest'].map(levelOf), ['urgent', 'high', 'medium', 'low', 'low'])
    assert.deepStrictEqual(['Blocker', 'Critical', 'Major', 'Minor', 'Trivial'].map(levelOf), ['urgent', 'high', 'medium', 'low', 'low'])
    assert.deepStrictEqual(['P0', 'P1', 'P2', 'P3', 'Normal', 'Not a Priority', 'Sev 2'].map(levelOf), [
      'urgent',
      'high',
      'medium',
      'low',
      'medium',
      'none',
      'medium',
    ])
  })

  it('narrows a search by each filter, in JQL', () => {
    const jql = (query: Partial<IssueQuery>, found: Found = { people: [], priorities: [] }) => {
      const said = jqlFor({ state: 'all', limit: 10, ...query }, found)
      return said === null ? null : said.replace(/ ORDER BY updated DESC$/, '')
    }
    assert.strictEqual(jql({ labels: ['payments', 'needs "review"'] }), 'labels = "payments" AND labels = "needs \\"review\\""')
    // A status by name, or by category: Jira has three, so a backlog is To Do, and cancelled Done.
    assert.strictEqual(jql({ status: { names: ['In Review', 'QA'], categories: [] } }), 'status in ("In Review", "QA")')
    assert.strictEqual(
      jql({ status: { names: [], categories: ['triage', 'backlog', 'todo', 'started', 'done', 'cancelled'] } }),
      'statusCategory in ("To Do", "In Progress", "Done")',
    )
    assert.strictEqual(
      jql({ status: { names: ['In Review'], categories: ['started'] } }),
      '(status in ("In Review") OR statusCategory in ("In Progress"))',
    )
    assert.strictEqual(jql({ milestone: '7.2.0' }), 'fixVersion = "7.2.0"')
    assert.deepStrictEqual(
      ['current', 'Sprint 12'].map((cycle) => jql({ cycle })),
      ['sprint in openSprints()', 'sprint = "Sprint 12"'],
    )
    // Assigned to no one, or to those a name was found to be.
    assert.strictEqual(jql({ assignee: null }), 'assignee is EMPTY')
    assert.strictEqual(
      jql({ assignee: 'ana' }, { people: ['557058:a1', '557058:a2'], priorities: [] }),
      'assignee in ("557058:a1", "557058:a2")',
    )
    assert.isNull(jql({ assignee: 'nobody' }))
    // Priorities by the site's names of each level; none is those without one.
    const priorities = ['Blocker', 'Critical', 'Major', 'Minor', 'Trivial']
    assert.strictEqual(jql({ priority: ['urgent', 'high'] }, { people: [], priorities }), 'priority in ("Blocker", "Critical")')
    assert.strictEqual(
      jql({ priority: ['low', 'none'] }, { people: [], priorities }),
      '(priority in ("Minor", "Trivial") OR priority is EMPTY)',
    )
    assert.strictEqual(jql({ priority: ['none'] }), 'priority is EMPTY')
    assert.isNull(jql({ priority: ['urgent'] }, { people: [], priorities: ['Major'] }))
    assert.strictEqual(jql({ parent: 'hhh-20000' }), 'parent = HHH-20000')
    assert.isNull(jql({ parent: 'Bootstrap' }))
    // A day as it is; a moment to its minute, in UTC.
    assert.strictEqual(jql({ updatedSince: '2026-11-01' }), 'updated >= "2026-11-01"')
    assert.strictEqual(jql({ updatedSince: '2026-11-01T10:30:45+02:00' }), 'updated >= "2026-11-01 08:30"')
    // Keys upper-cased, once each; one that isn't Jira's is left out, and none that is finds nothing.
    assert.strictEqual(jql({ keys: ['hhh-1', 'HHH-2', '#12', 'HHH-1'] }), 'key in (HHH-1, HHH-2)')
    assert.isNull(jql({ keys: ['#12'] }))
    // Each clause after where it lives, where its work stands, the account's and words.
    assert.strictEqual(
      jql({ container: 'HHH', state: 'open', labels: ['orm'], keys: ['HHH-1'] }),
      'project = "HHH" AND statusCategory != Done AND labels = "orm" AND key in (HHH-1)',
    )
  })
})

describe('Jira Cloud', () => {
  it.effect('says who it signs in as, with the account’s email and API token', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        [
          'GET',
          `${CLOUD}/myself`,
          {
            json: {
              self: `${CLOUD}/user?accountId=5b10a2844c20165700ede21g`,
              accountId: '5b10a2844c20165700ede21g',
              accountType: 'atlassian',
              emailAddress: 'you@meridian.dev',
              displayName: 'You Person',
              active: true,
              timeZone: 'Europe/London',
              locale: 'en_GB',
            },
          },
        ],
      ])
      assert.deepStrictEqual(yield* tracker.account, { id: '5b10a2844c20165700ede21g', login: 'you@meridian.dev', name: 'You Person' })
      assert.strictEqual(sent[0]?.headers.authorization, `Basic ${Buffer.from('you@meridian.dev:ATATT3x').toString('base64')}`)
      assert.strictEqual(sent[0]?.headers.accept, 'application/json')
      assert.strictEqual(tracker.product, 'jira_cloud')
    }),
  )

  it.effect('says who it signs in as when the account keeps its email to itself', () =>
    Effect.gen(function* () {
      const hidden = cloud([['GET', `${CLOUD}/myself`, { json: { accountId: 'a1', displayName: 'You Person' } }]])
      assert.strictEqual((yield* hidden.tracker.account).login, 'You Person')
      const bare = cloud([['GET', `${CLOUD}/myself`, { json: { accountId: 'a1' } }]])
      assert.deepStrictEqual(yield* bare.tracker.account, { id: 'a1', login: 'a1', name: null })
    }),
  )

  it.effect('reads an issue by its key, its description from ADF', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }]])
      assert.deepStrictEqual(yield* tracker.issue('HHH-20844'), {
        id: '115161',
        ref: 'HHH-20844',
        key: 'HHH-20844',
        title: '@MapKey on an association whose target has a composite id fails during bootstrap',
        body: [
          'Building the `SessionFactory` aborts with a `java.lang.AssertionError`:',
          '',
          '```java',
          'java.lang.AssertionError',
          '    at org.hibernate.metamodel.mapping.internal.MappingModelCreationHelper.getPropertyOrder(MappingModelCreationHelper.java:1256)',
          '```',
          '',
          '## Trigger',
          '',
          'If the identifier is *not* composite, `getPropertyOrder` returns early.',
          '',
          '---',
          '',
          'Please find a reproducer attached.',
        ].join('\n'),
        url: 'https://hibernate.atlassian.net/browse/HHH-20844',
        status: { name: 'Waiting for review', category: 'started' },
        priority: { level: 'medium', name: 'Major' },
        assignees: [{ id: '557058:aafa2e9a-7a21-4c62-bf4a-050acb31276c', login: 'Steve Ebersole', name: 'Steve Ebersole', bot: false }],
        labels: ['good-first-issue'],
        container: 'Hibernate ORM',
        updatedAt: '2026-10-07T15:26:17.722Z',
        createdAt: '2026-10-01T12:12:40.118Z',
        milestone: null,
        parent: null,
        type: 'Bug',
        due: null,
        components: [],
      })
      assert.lengthOf(sent, 1)
    }),
  )

  it.effect('reads an issue by its key as typed, in lower case too', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }]])
      assert.strictEqual((yield* tracker.issue(' hhh-20844 ')).ref, 'HHH-20844')
      assert.strictEqual(sent[0]?.url, `${CLOUD}/issue/HHH-20844?${FIELDS}`)
    }),
  )

  it.effect('names a site to the gateway by its id alone, whatever is in it', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { status: 401, text: '' }],
        ['GET', `${SITE}/_edge/tenant_info`, { json: { cloudId: '../../me?a=b#c' } }],
        ['GET', /^https:\/\/api\.atlassian\.com\/ex\/jira\//, { json: cloudIssue() }],
      ])
      yield* tracker.issue('HHH-20844')
      assert.strictEqual(
        sent.at(-1)?.url,
        `https://api.atlassian.com/ex/jira/..%2F..%2Fme%3Fa%3Db%23c/rest/api/3/issue/HHH-20844?${FIELDS}`,
      )
    }),
  )

  it.effect('takes a site by its origin, whatever page of it was pasted', () =>
    Effect.gen(function* () {
      const board = `${SITE}/jira/software/projects/HHH/boards/3`
      const { tracker, sent } = cloud(
        [
          ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { status: 401, text: '' }],
          ['GET', `${SITE}/_edge/tenant_info`, { json: { cloudId: '0aeb68bb-8040-48f1-9994-30e61701adb4' } }],
          ['GET', `${GATEWAY}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }],
        ],
        board,
      )
      assert.strictEqual((yield* tracker.issue('HHH-20844')).url, 'https://hibernate.atlassian.net/browse/HHH-20844')
      assert.deepStrictEqual(
        sent.map((request) => request.url),
        [`${CLOUD}/issue/HHH-20844?${FIELDS}`, `${SITE}/_edge/tenant_info`, `${GATEWAY}/issue/HHH-20844?${FIELDS}`],
      )
      assert.strictEqual(siteOf(board), SITE)
      assert.strictEqual(siteOf('hibernate.atlassian.net/'), 'hibernate.atlassian.net')
      assert.strictEqual(withoutTrailingSlashes('https://jira.acme.dev/jira///'), 'https://jira.acme.dev/jira')
      assert.strictEqual(withoutTrailingSlashes('///'), '')
      // A long run of slashes not at the end is quick to read past.
      const slashes = `${'/'.repeat(100_000)}x`
      const started = performance.now()
      assert.strictEqual(siteOf(slashes), slashes)
      assert.isBelow(performance.now() - started, 100)
    }),
  )

  it.effect('on its own domain, calls its API and the gateway at its atlassian.net address, and links issues on its own', () =>
    Effect.gen(function* () {
      const own = 'https://hibernate.example.org'
      const { fetch, sent } = stubFetch([
        ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { status: 401, text: '' }],
        ['GET', `${SITE}/_edge/tenant_info`, { json: { cloudId: '0aeb68bb-8040-48f1-9994-30e61701adb4' } }],
        ['GET', `${GATEWAY}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }],
      ])
      const credential = Effect.succeed<Credential>({ kind: 'basic', user: 'you@meridian.dev', token: 'ATATT3x' })
      const tracker = makeJiraCloud({ fetch, apiUrl: CLOUD, webUrl: `${own}/browse/HHH-1`, credential })
      assert.strictEqual((yield* tracker.issue('HHH-20844')).url, `${own}/browse/HHH-20844`)
      assert.isTrue(sent.every((request) => new URL(request.url).origin !== own))
    }),
  )

  it.effect('reads an issue with little filled in, and an app as a bot', () =>
    Effect.gen(function* () {
      const { tracker } = cloud([
        [
          'GET',
          `${CLOUD}/issue/HHH-1?${FIELDS}`,
          {
            json: cloudIssue({
              description: null,
              status: { name: 'Closed', statusCategory: { key: 'done' } },
              priority: undefined,
              assignee: { accountId: '557058:app', accountType: 'app' },
              labels: undefined,
              project: undefined,
              updated: 'last week',
              resolution: { name: 'Out of Date' },
            }),
          },
        ],
      ])
      const bare = yield* tracker.issue('HHH-1')
      assert.deepStrictEqual(
        [bare.body, bare.status, bare.priority, bare.assignees, bare.labels, bare.container, bare.updatedAt],
        [
          '',
          { name: 'Closed', category: 'cancelled' },
          null,
          [{ id: '557058:app', login: '557058:app', name: null, bot: true }],
          [],
          null,
          'last week',
        ],
      )
    }),
  )

  it.effect('lists the account’s open issues through /search/jql, newest change first, in a project when asked', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        [
          'GET',
          /\/rest\/api\/3\/search\/jql\?/,
          {
            json: {
              issues: [cloudIssue(), cloudIssue({ priority: { name: 'Minor', id: '4' } })],
              nextPageToken: 'Ck11cGRhdGVk',
              isLast: false,
            },
          },
        ],
      ])
      const mine = yield* tracker.mine({ limit: 5 })
      assert.deepStrictEqual(
        mine.map((found) => [found.key, found.priority?.level]),
        [
          ['HHH-20844', 'medium'],
          ['HHH-20844', 'low'],
        ],
      )
      assert.strictEqual(jqlOf(sent[0]?.url), 'assignee = currentUser() AND statusCategory != Done ORDER BY updated DESC')
      assert.include(sent[0]?.url, `&maxResults=5&${FIELDS}`)
      yield* tracker.mine({ container: 'Hibernate "ORM"' })
      assert.strictEqual(
        jqlOf(sent[1]?.url),
        'assignee = currentUser() AND statusCategory != Done AND project = "Hibernate \\"ORM\\"" ORDER BY updated DESC',
      )
      assert.include(sent[1]?.url, '&maxResults=50&')
    }),
  )

  it.effect('comments in ADF, and links a pull request as a remote link', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        ['POST', `${CLOUD}/issue/HHH-20844/comment`, { status: 201, json: { self: `${CLOUD}/issue/115161/comment/10000`, id: '10000' } }],
        [
          'POST',
          `${CLOUD}/issue/HHH-20844/remotelink`,
          { status: 201, json: { id: 10000, self: `${CLOUD}/issue/HHH-20844/remotelink/10000` } },
        ],
      ])
      yield* tracker.comment(issue(), 'Picked up by **Althar**.')
      assert.deepStrictEqual(sent[0]?.body, {
        body: {
          type: 'doc',
          version: 1,
          content: [
            {
              type: 'paragraph',
              content: [
                { type: 'text', text: 'Picked up by ' },
                { type: 'text', text: 'Althar', marks: [{ type: 'strong' }] },
                { type: 'text', text: '.' },
              ],
            },
          ],
        },
      })
      yield* tracker.link(issue(), { url: 'https://github.com/hibernate/hibernate-orm/pull/12', title: 'Fix @MapKey: #12' })
      assert.deepStrictEqual(sent[1]?.body, {
        globalId: 'https://github.com/hibernate/hibernate-orm/pull/12',
        object: { url: 'https://github.com/hibernate/hibernate-orm/pull/12', title: 'Fix @MapKey: #12' },
      })
      assert.isTrue(tracker.capabilities.links)
    }),
  )

  describe('moving an issue to In Progress', () => {
    const todo = issue({ status: { name: 'To Do', category: 'todo' } })
    const transition = (id: string, name: string, category: string, more: Record<string, unknown> = {}) => ({
      id,
      name,
      to: { self: `${CLOUD}/status/${id}`, name, id, statusCategory: { id: 2, key: category, name: category } },
      hasScreen: false,
      ...more,
    })
    const transitions = [
      transition('11', 'Backlog', 'new'),
      transition('21', 'In Progress', 'indeterminate', { isAvailable: false }),
      transition('31', 'In Development', 'indeterminate', { isAvailable: true }),
      transition('41', 'In Review', 'indeterminate'),
      transition('51', 'Done', 'done'),
    ]

    it.effect('takes the first transition the workflow offers it now into In Progress’s category', () =>
      Effect.gen(function* () {
        const { tracker, sent } = cloud([
          ['GET', `${CLOUD}/issue/HHH-20844/transitions`, { json: { expand: 'transitions', transitions } }],
          ['POST', `${CLOUD}/issue/HHH-20844/transitions`, { status: 204 }],
        ])
        assert.deepStrictEqual(yield* tracker.start(todo), { moved: true, status: { name: 'In Development', category: 'started' } })
        assert.deepStrictEqual(sent[1]?.body, { transition: { id: '31' } })
        assert.isTrue(tracker.capabilities.starts)
      }),
    )

    it.effect('moves one on Data Center the same way', () =>
      Effect.gen(function* () {
        const { tracker, sent } = dataCenter([
          ['GET', `${DC}/issue/KAFKA-21043/transitions`, { json: { transitions: [transition('4', 'Start Progress', 'indeterminate')] } }],
          ['POST', `${DC}/issue/KAFKA-21043/transitions`, { status: 204 }],
        ])
        const found = issue({ id: '13665242', ref: 'KAFKA-21043', key: 'KAFKA-21043', status: { name: 'Open', category: 'todo' } })
        assert.isTrue((yield* tracker.start(found)).moved)
        assert.deepStrictEqual(sent[1]?.body, { transition: { id: '4' } })
      }),
    )

    it.effect('leaves one started, done or cancelled as it is, asking Jira nothing', () =>
      Effect.gen(function* () {
        const { tracker, sent } = cloud([])
        for (const status of [
          { name: 'Waiting for review', category: 'started' as const },
          { name: 'Closed', category: 'done' as const },
          { name: 'Rejected', category: 'cancelled' as const },
        ]) {
          assert.deepStrictEqual(yield* tracker.start(issue({ status })), { moved: false, status })
        }
        assert.lengthOf(sent, 0)
      }),
    )

    it.effect('fails when the workflow has no way into In Progress from here, or Jira refuses the transition', () =>
      Effect.gen(function* () {
        const stuck = cloud([
          ['GET', `${CLOUD}/issue/HHH-20844/transitions`, { json: { transitions: [transitions[0], transitions[1], transitions[4]] } }],
        ])
        const nowhere = yield* Effect.flip(stuck.tracker.start(todo))
        assert.deepStrictEqual([nowhere.reason, nowhere.message], ['rejected', 'Its workflow has no way into In Progress from here'])
        assert.lengthOf(stuck.sent, 1)
        const refused = yield* Effect.flip(
          cloud([
            ['GET', `${CLOUD}/issue/HHH-20844/transitions`, { json: { transitions } }],
            [
              'POST',
              `${CLOUD}/issue/HHH-20844/transitions`,
              { status: 403, json: { errorMessages: ['You do not have permission to transition this issue.'], errors: {} } },
            ],
          ]).tracker.start(todo),
        )
        assert.deepStrictEqual([refused.reason, refused.message], ['forbidden', 'You do not have permission to transition this issue.'])
      }),
    )
  })

  it.effect('says when the token is no longer good, or the issue isn’t there, in Jira’s words', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        ['GET', `${CLOUD}/myself`, { status: 401, text: 'Client must be authenticated to access this resource.' }],
        ['GET', `${SITE}/_edge/tenant_info`, { status: 503, text: '' }],
        [
          'GET',
          `${CLOUD}/issue/HHH-99999999?${FIELDS}`,
          { status: 404, json: { errorMessages: ['Issue does not exist or you do not have permission to see it.'], errors: {} } },
        ],
      ])
      const signedOut = yield* Effect.flip(tracker.account)
      assert.deepStrictEqual([signedOut.reason, signedOut.status], ['unauthorized', 401])
      const missing = yield* Effect.flip(tracker.issue('HHH-99999999'))
      assert.deepStrictEqual(
        [missing.reason, missing.message],
        ['not_found', 'Issue does not exist or you do not have permission to see it.'],
      )
      // The site refused, so the gateway was asked for, once; it couldn't say.
      assert.deepStrictEqual(
        sent.map((request) => request.url),
        [`${CLOUD}/myself`, `${SITE}/_edge/tenant_info`, `${CLOUD}/issue/HHH-99999999?${FIELDS}`],
      )
    }),
  )

  it.effect('asks Atlassian’s gateway when the site refuses a scoped token, and keeps to it', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        ['GET', `${CLOUD}/myself`, { status: 401, text: 'Client must be authenticated to access this resource.' }],
        ['GET', `${SITE}/_edge/tenant_info`, { json: { cloudId: '0aeb68bb-8040-48f1-9994-30e61701adb4' } }],
        ['GET', `${GATEWAY}/myself`, { json: { accountId: 'a1', emailAddress: 'you@meridian.dev', displayName: 'You Person' } }],
        ['GET', `${GATEWAY}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }],
      ])
      assert.strictEqual((yield* tracker.account).login, 'you@meridian.dev')
      assert.strictEqual((yield* tracker.issue('HHH-20844')).url, 'https://hibernate.atlassian.net/browse/HHH-20844')
      assert.deepStrictEqual(
        sent.map((request) => request.url),
        [`${CLOUD}/myself`, `${SITE}/_edge/tenant_info`, `${GATEWAY}/myself`, `${GATEWAY}/issue/HHH-20844?${FIELDS}`],
      )
    }),
  )

  it.effect('keeps to the gateway once it judges a request, as not found or not allowed', () =>
    Effect.gen(function* () {
      for (const [status, reason] of [
        [404, 'not_found'],
        [403, 'forbidden'],
      ] as const) {
        const { tracker, sent } = cloud([
          ['GET', `${CLOUD}/issue/HHH-2?${FIELDS}`, { status: 401, text: '' }],
          ['GET', `${SITE}/_edge/tenant_info`, { json: { cloudId: '0aeb68bb-8040-48f1-9994-30e61701adb4' } }],
          ['GET', `${GATEWAY}/issue/HHH-2?${FIELDS}`, { status, json: { errorMessages: ['Issue does not exist'], errors: {} } }],
          ['GET', `${GATEWAY}/myself`, { json: { accountId: 'a1' } }],
        ])
        assert.strictEqual((yield* Effect.flip(tracker.issue('HHH-2'))).reason, reason)
        yield* tracker.account
        assert.strictEqual(sent.at(-1)?.url, `${GATEWAY}/myself`)
      }
    }),
  )

  it.effect('asks the site first again when the gateway couldn’t say, and keeps the gateway once it answers', () =>
    Effect.gen(function* () {
      for (const [once, reason] of [
        [{ status: 503, text: '' }, 'unreachable'],
        [{ status: 429, headers: { 'retry-after': '30' }, json: { message: 'Too many requests' } }, 'rate_limited'],
      ] as const) {
        let asked = 0
        const { tracker, sent } = cloud([
          ['GET', `${CLOUD}/myself`, { status: 401, text: '' }],
          ['GET', `${SITE}/_edge/tenant_info`, { json: { cloudId: '0aeb68bb-8040-48f1-9994-30e61701adb4' } }],
          ['GET', `${GATEWAY}/myself`, () => ((asked += 1) === 1 ? once : { json: { accountId: 'a1', displayName: 'You Person' } })],
        ])
        // The gateway's own failure, not the site's refusal: the token may well be good there.
        assert.strictEqual((yield* Effect.flip(tracker.account)).reason, reason)
        assert.strictEqual((yield* tracker.account).login, 'You Person')
        yield* tracker.account
        assert.deepStrictEqual(
          sent.map((request) => request.url),
          [
            `${CLOUD}/myself`,
            `${SITE}/_edge/tenant_info`,
            `${GATEWAY}/myself`,
            `${CLOUD}/myself`,
            `${SITE}/_edge/tenant_info`,
            `${GATEWAY}/myself`,
            `${GATEWAY}/myself`,
          ],
        )
      }
    }),
  )

  it.effect('keeps the site’s answer when the gateway refuses the token too', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        ['GET', `${CLOUD}/myself`, { status: 401, json: { message: 'Basic authentication with passwords is deprecated.' } }],
        ['GET', `${SITE}/_edge/tenant_info`, { json: { cloudId: '0aeb68bb-8040-48f1-9994-30e61701adb4' } }],
        ['GET', `${GATEWAY}/myself`, { status: 401, json: { code: 401, message: 'Unauthorized' } }],
      ])
      const refused = yield* Effect.flip(tracker.account)
      assert.deepStrictEqual([refused.reason, refused.message], ['unauthorized', 'Basic authentication with passwords is deprecated.'])
      yield* Effect.flip(tracker.account)
      // Not kept: the site is asked first again.
      assert.strictEqual(sent[3]?.url, `${CLOUD}/myself`)
    }),
  )
  it.effect('lists the projects an issue can be filed in, the latest issue’s first', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        [
          'GET',
          `${CLOUD}/project/search?maxResults=100&orderBy=-lastIssueUpdatedTime&startAt=0`,
          {
            json: {
              self: `${CLOUD}/project/search?maxResults=100`,
              maxResults: 100,
              startAt: 0,
              total: 2,
              isLast: true,
              values: [
                { self: `${CLOUD}/project/10031`, id: '10031', key: 'HHH', name: 'Hibernate ORM', projectTypeKey: 'software' },
                { self: `${CLOUD}/project/10060`, id: '10060', key: 'HSEARCH', name: 'Hibernate Search', projectTypeKey: 'software' },
              ],
            },
          },
        ],
      ])
      assert.deepStrictEqual(yield* tracker.containers(), [
        { id: 'HHH', key: 'HHH', name: 'Hibernate ORM' },
        { id: 'HSEARCH', key: 'HSEARCH', name: 'Hibernate Search' },
      ])
      assert.lengthOf(sent, 1)
    }),
  )

  it.effect('follows the projects page after page, until a page says it is the last or comes short', () =>
    Effect.gen(function* () {
      const projects = (from: number, count: number) =>
        Array.from({ length: count }, (_, at) => ({ id: `${from + at}`, key: `P${from + at}`, name: `Project ${from + at}` }))
      const search = `${CLOUD}/project/search?maxResults=100&orderBy=-lastIssueUpdatedTime&startAt=`
      const { tracker, sent } = cloud([
        ['GET', `${search}0`, { json: { startAt: 0, maxResults: 100, isLast: false, values: projects(0, 100) } }],
        ['GET', `${search}100`, { json: { startAt: 100, maxResults: 100, isLast: true, values: projects(100, 2) } }],
      ])
      const found = yield* tracker.containers()
      assert.lengthOf(found, 102)
      assert.deepStrictEqual(found.at(-1), { id: 'P101', key: 'P101', name: 'Project 101' })
      assert.deepStrictEqual(
        sent.map((request) => request.url),
        [`${search}0`, `${search}100`],
      )
      // A short page is the last, whatever it says.
      const short = cloud([['GET', `${search}0`, { json: { values: projects(0, 99) } }]])
      assert.lengthOf(yield* short.tracker.containers(), 99)
      assert.lengthOf(short.sent, 1)
    }),
  )

  it.effect('files an issue once Jira takes it, though reading it back fails, as it was sent', () =>
    Effect.gen(function* () {
      for (const failed of [
        { status: 500, json: { errorMessages: ['Internal server error'] } },
        { status: 429, json: { errorMessages: ['Rate limit exceeded'] } },
      ]) {
        const { tracker, sent } = cloud([
          ['GET', `${CLOUD}/issue/createmeta/HHH/issuetypes`, { json: { issueTypes: [{ id: '10003', name: 'Task' }] } }],
          ['POST', `${CLOUD}/issue`, { status: 201, json: { id: '115161', key: 'HHH-20844', self: `${CLOUD}/issue/115161` } }],
          ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, failed],
        ])
        const filed = yield* tracker.create('HHH', { title: 'A summary', body: 'Fails on **bootstrap**.', labels: ['needs test'] })
        assert.deepStrictEqual(
          { ...filed, updatedAt: '', createdAt: '' },
          {
            id: '115161',
            ref: 'HHH-20844',
            key: 'HHH-20844',
            title: 'A summary',
            body: 'Fails on **bootstrap**.',
            url: `${SITE}/browse/HHH-20844`,
            status: { name: 'To Do', category: 'todo' },
            priority: null,
            assignees: [],
            labels: ['needs-test'],
            container: 'HHH',
            updatedAt: '',
            createdAt: '',
          },
        )
        assert.isFalse(Number.isNaN(Date.parse(filed.updatedAt)))
        assert.strictEqual(filed.createdAt, filed.updatedAt)
        assert.lengthOf(sent, 3)
      }
      // Filed without its labels, it says none.
      const { tracker } = cloud([
        ['GET', `${CLOUD}/issue/createmeta/HHH/issuetypes`, { json: { issueTypes: [{ id: '10003', name: 'Task' }] } }],
        [
          'POST',
          `${CLOUD}/issue`,
          (request) =>
            (request.body as { fields: Record<string, unknown> }).fields.labels === undefined
              ? { status: 201, json: { id: '115161', key: 'HHH-20844' } }
              : { status: 400, json: { errorMessages: [], errors: { labels: "Field 'labels' cannot be set." } } },
        ],
        ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { status: 200, text: 'not JSON' }],
      ])
      const bare = yield* tracker.create('HHH', { title: 'A summary', body: '', labels: ['triage'] })
      assert.deepStrictEqual([bare.key, bare.labels], ['HHH-20844', []])
    }),
  )

  it.effect('fails to file an issue when the project’s types can’t be read, before anything is filed', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        ['GET', `${CLOUD}/issue/createmeta/HHH/issuetypes`, { status: 429, json: { errorMessages: ['Rate limit exceeded'] } }],
        ['POST', `${CLOUD}/issue`, { status: 201, json: { id: '115161', key: 'HHH-20844' } }],
      ])
      const failed = yield* Effect.flip(tracker.create('HHH', { title: 'A summary', body: '', labels: [] }))
      assert.strictEqual(failed.reason, 'rate_limited')
      assert.isFalse(sent.some((request) => request.method === 'POST'))
    }),
  )

  describe('changing an issue', () => {
    const transition = (id: string, name: string, category: string, more: Record<string, unknown> = {}) => ({
      id,
      name: `To ${name}`,
      to: { name, id, statusCategory: { key: category } },
      ...more,
    })
    const transitions = [
      transition('11', 'Backlog', 'new'),
      transition('41', 'In Review', 'indeterminate'),
      transition('61', 'Won’t Do', 'done', { isAvailable: false }),
      transition('71', 'Closed', 'done'),
      transition('51', 'Done', 'done'),
    ]
    const priorities = [
      { id: '1', name: 'Highest' },
      { id: '2', name: 'High' },
      { id: '3', name: 'Medium' },
      { id: '4', name: 'Low' },
      { id: '5', name: 'Lowest' },
    ]

    it('changes all but a project, a sprint and story points, files with all but a status, and has one assignee', () => {
      const { capabilities } = cloud([]).tracker
      assert.deepStrictEqual(capabilities.changes, [
        'status',
        'close',
        'priority',
        'assignee',
        'labels',
        'milestone',
        'parent',
        'type',
        'components',
        'due',
        'title',
        'description',
      ])
      assert.deepStrictEqual(capabilities.creates, ['assignee', 'milestone', 'parent', 'type', 'components', 'due'])
      assert.strictEqual(capabilities.assignees, 'one')
    })

    it.effect('offers the statuses its workflow lets it go to now, and where it is; the label wanted, and its own', () =>
      Effect.gen(function* () {
        const { tracker } = cloud([['GET', `${CLOUD}/issue/HHH-20844/transitions`, { json: { transitions } }]])
        const here = issue({ labels: ['needs-test'] })
        assert.deepStrictEqual(
          (yield* tracker.choices(here, 'status')).map((one) => one.name),
          ['Waiting for review', 'Backlog', 'In Review', 'Closed', 'Done'],
        )
        assert.deepStrictEqual(
          (yield* tracker.choices(here, 'labels', 'good first issue')).map((one) => one.id),
          ['needs-test', 'good-first-issue'],
        )
        const project = yield* Effect.flip(tracker.choices(here, 'project'))
        assert.strictEqual(project.reason, 'rejected')
      }),
    )

    it.effect('finds who it can be assigned to by a name: on Cloud by query and account id, on Data Center by user name', () =>
      Effect.gen(function* () {
        const atCloud = cloud([
          [
            'GET',
            `${CLOUD}/user/assignable/search?issueKey=HHH-20844&maxResults=50&query=gavin`,
            { json: [{ accountId: '557058:f1', displayName: 'Gavin King', emailAddress: 'gavin@hibernate.org' }] },
          ],
        ])
        assert.deepStrictEqual(yield* atCloud.tracker.choices(issue(), 'assignee', ' gavin '), [
          { id: '557058:f1', name: 'Gavin King', also: ['Gavin King', 'gavin@hibernate.org'] },
        ])
        const atServer = dataCenter([
          [
            'GET',
            `${DC}/user/assignable/search?issueKey=KAFKA-1&maxResults=50&username=chia`,
            { json: [{ name: 'chia7712', key: 'JIRAUSER1', displayName: 'Chia-Ping Tsai' }] },
          ],
        ])
        assert.deepStrictEqual(yield* atServer.tracker.choices(issue({ ref: 'KAFKA-1', key: 'KAFKA-1' }), 'assignee', 'chia'), [
          { id: 'chia7712', name: 'Chia-Ping Tsai', also: ['chia7712'] },
        ])
      }),
    )

    it.effect('edits its title, priority and labels at once, then its assignee, then moves it by a transition, and reads it back', () =>
      Effect.gen(function* () {
        const { tracker, sent } = cloud([
          ['GET', `${CLOUD}/priority`, { json: priorities }],
          ['PUT', `${CLOUD}/issue/HHH-20844`, { status: 204 }],
          ['PUT', `${CLOUD}/issue/HHH-20844/assignee`, { status: 204 }],
          ['GET', `${CLOUD}/issue/HHH-20844/transitions`, { json: { transitions } }],
          ['POST', `${CLOUD}/issue/HHH-20844/transitions`, { status: 204 }],
          ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }],
        ])
        const changed = yield* tracker.update(issue(), {
          title: 'A new summary',
          priority: 'urgent',
          labels: { add: [{ id: 'needs-test', name: 'needs-test' }], remove: [{ id: 'triage', name: 'triage' }] },
          assignee: { add: [{ id: '557058:f1', name: 'Gavin King' }], remove: [] },
          status: { id: 'In Review', name: 'in review' },
        })
        assert.strictEqual(changed.key, 'HHH-20844')
        assert.deepStrictEqual(
          sent.map((request) => request.method),
          ['GET', 'PUT', 'PUT', 'GET', 'POST', 'GET'],
        )
        assert.deepStrictEqual(sent[1]?.body, {
          fields: { summary: 'A new summary', priority: { id: '1' } },
          update: { labels: [{ add: 'needs-test' }, { remove: 'triage' }] },
        })
        assert.deepStrictEqual(sent[2]?.body, { accountId: '557058:f1' })
        assert.deepStrictEqual(sent[4]?.body, { transition: { id: '41' } })
      }),
    )

    it.effect(
      'closes it into Done before any other of Done’s category, takes the assignee off by name on Data Center, and leaves it where it is already',
      () =>
        Effect.gen(function* () {
          const closing = cloud([
            ['GET', `${CLOUD}/issue/HHH-20844/transitions`, { json: { transitions } }],
            ['POST', `${CLOUD}/issue/HHH-20844/transitions`, { status: 204 }],
            ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }],
          ])
          yield* closing.tracker.update(issue(), { close: true })
          assert.deepStrictEqual(closing.sent[1]?.body, { transition: { id: '51' } })
          const server = dataCenter([
            ['PUT', `${DC}/issue/KAFKA-1/assignee`, { status: 204 }],
            ['GET', `${DC}/issue/KAFKA-1?${FIELDS}`, { json: { ...cloudIssue(), key: 'KAFKA-1' } }],
          ])
          // Done already, and asked to close: no transition is asked for.
          yield* server.tracker.update(issue({ ref: 'KAFKA-1', key: 'KAFKA-1', status: { name: 'Resolved', category: 'done' } }), {
            assignee: null,
            close: true,
          })
          assert.deepStrictEqual(server.sent[0]?.body, { name: null })
          assert.lengthOf(server.sent, 2)
        }),
    )

    it.effect(
      'refuses no priority, a level the site hasn’t, a status its workflow can’t reach, and a project, before changing anything',
      () =>
        Effect.gen(function* () {
          const { tracker, sent } = cloud([
            ['GET', `${CLOUD}/priority`, { json: [{ id: '3', name: 'Normal' }] }],
            ['GET', `${CLOUD}/issue/HHH-20844/transitions`, { json: { transitions } }],
          ])
          const none = yield* Effect.flip(tracker.update(issue(), { priority: 'none' }))
          assert.strictEqual(none.message, 'A Jira issue always has a priority: name one')
          const low = yield* Effect.flip(tracker.update(issue(), { priority: 'low' }))
          assert.strictEqual(low.message, 'This site has no low priority')
          const nowhere = yield* Effect.flip(tracker.update(issue(), { status: { id: 'Won’t Do', name: 'Won’t Do' } }))
          assert.strictEqual(nowhere.message, 'Its workflow has no way from Waiting for review into Won’t Do')
          const project = yield* Effect.flip(tracker.update(issue(), { project: null }))
          assert.strictEqual(project.reason, 'rejected')
          assert.isFalse(sent.some((request) => request.method !== 'GET'))
        }),
    )

    it.effect('refuses a project, a sprint and story points in words an agent can pass on, before changing anything', () =>
      Effect.gen(function* () {
        const { tracker, sent } = cloud([])
        const said = (failed: { readonly reason: string; readonly message: string }) => [failed.reason, failed.message]
        assert.deepStrictEqual(said(yield* Effect.flip(tracker.update(issue(), { title: 'A new summary', project: null }))), [
          'rejected',
          'Althar can’t change an issue’s project here: Jira moves an issue to another project only by its own Move',
        ])
        assert.deepStrictEqual(said(yield* Effect.flip(tracker.update(issue(), { cycle: { id: '12', name: 'Sprint 12' } }))), [
          'rejected',
          'Althar can’t change an issue’s cycle here: Jira’s sprints belong to its boards: Althar can’t set one yet',
        ])
        assert.deepStrictEqual(said(yield* Effect.flip(tracker.update(issue(), { due: '2025-11-30', estimate: 3 }))), [
          'rejected',
          'Althar can’t change an issue’s estimate here: Jira’s story points are a field each site names: Althar can’t set them yet',
        ])
        for (const asked of [tracker.choices(issue(), 'cycle'), tracker.choicesIn('HHH', 'cycle'), tracker.choicesIn('HHH', 'project')])
          assert.strictEqual((yield* Effect.flip(asked)).reason, 'rejected')
        assert.lengthOf(sent, 0)
      }),
    )

    it.effect('sets its description, due day, fix version, components, parent and type in one edit, and takes each off', () =>
      Effect.gen(function* () {
        const { tracker, sent } = cloud([
          ['PUT', `${CLOUD}/issue/HHH-20844`, { status: 204 }],
          ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }],
        ])
        yield* tracker.update(issue(), {
          description: 'Fails on **bootstrap**.',
          due: '2025-11-30',
          milestone: { id: '32100', name: '7.2.0' },
          components: [
            { id: '10220', name: 'hibernate-core' },
            { id: '10221', name: 'hibernate-envers' },
          ],
          parent: { id: '115000', ref: 'HHH-20000', key: 'HHH-20000' },
          type: { id: '10003', name: 'Task' },
        })
        assert.deepStrictEqual(sent[0]?.body, {
          fields: {
            description: {
              type: 'doc',
              version: 1,
              content: [
                {
                  type: 'paragraph',
                  content: [
                    { type: 'text', text: 'Fails on ' },
                    { type: 'text', text: 'bootstrap', marks: [{ type: 'strong' }] },
                    { type: 'text', text: '.' },
                  ],
                },
              ],
            },
            duedate: '2025-11-30',
            components: [{ id: '10220' }, { id: '10221' }],
            parent: { key: 'HHH-20000' },
            issuetype: { id: '10003' },
          },
          // Added beside the fix versions it has, not in their place.
          update: { fixVersions: [{ add: { id: '32100' } }] },
        })
        yield* tracker.update(issue(), { description: '', due: null, milestone: null, components: [], parent: null })
        assert.deepStrictEqual(sent[2]?.body, {
          fields: { description: null, duedate: null, fixVersions: [], components: [], parent: null },
        })
        // One read as having no parent is left as it is: Jira's edit fails taking off one it hasn't.
        yield* tracker.update(issue({ parent: null }), { parent: null })
        assert.deepStrictEqual(
          sent.map((request) => request.method),
          ['PUT', 'GET', 'PUT', 'GET', 'GET'],
        )
      }),
    )

    it.effect('puts its one assignee in place of whoever had it, takes off the one who has it, and leaves it for one who hasn’t', () =>
      Effect.gen(function* () {
        const { tracker, sent } = cloud([
          ['PUT', `${CLOUD}/issue/HHH-20844/assignee`, { status: 204 }],
          ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }],
        ])
        const steve = { id: '557058:aafa', name: 'Steve Ebersole' }
        const gavin = { id: '557058:f1', name: 'Gavin King' }
        const assigned = issue({ assignees: [{ id: steve.id, login: steve.name, name: steve.name, bot: false }] })
        yield* tracker.update(assigned, { assignee: { add: [{ id: '557058:f2', name: 'Yoann Rodière' }, gavin], remove: [steve] } })
        yield* tracker.update(assigned, { assignee: { add: [], remove: [steve] } })
        yield* tracker.update(assigned, { assignee: null })
        // Gavin hasn't it: nothing is asked of Jira but the issue.
        yield* tracker.update(assigned, { assignee: { add: [], remove: [gavin] } })
        assert.deepStrictEqual(
          sent.filter((request) => request.method === 'PUT').map((request) => request.body),
          [{ accountId: '557058:f1' }, { accountId: null }, { accountId: null }],
        )
        assert.lengthOf(sent, 7)
      }),
    )

    it.effect('lists what an issue filed in a project can be set to: its versions to come, components, types and statuses', () =>
      Effect.gen(function* () {
        const { tracker, sent } = cloud([
          [
            'GET',
            `${CLOUD}/project/HHH/versions`,
            {
              json: [
                { self: `${CLOUD}/version/31900`, id: '31900', name: '7.0.0', archived: false, released: true, projectId: 10031 },
                { self: `${CLOUD}/version/32000`, id: '32000', name: '6.6.99', archived: true, released: false, projectId: 10031 },
                { self: `${CLOUD}/version/32100`, id: '32100', name: '7.2.0', archived: false, released: false, projectId: 10031 },
              ],
            },
          ],
          [
            'GET',
            `${CLOUD}/project/HHH/components`,
            {
              json: [
                { self: `${CLOUD}/component/10220`, id: '10220', name: 'hibernate-core', isAssigneeTypeValid: false },
                { self: `${CLOUD}/component/10221`, id: '10221', name: 'hibernate-envers', isAssigneeTypeValid: false },
              ],
            },
          ],
          [
            'GET',
            `${CLOUD}/issue/createmeta/HHH/issuetypes`,
            {
              json: {
                issueTypes: [
                  { id: '10002', name: 'Sub-task', subtask: true },
                  { id: '1', name: 'Bug', subtask: false },
                  { id: '10003', name: 'Task', subtask: false },
                ],
              },
            },
          ],
          [
            'GET',
            `${CLOUD}/project/HHH/statuses`,
            {
              json: [
                {
                  self: `${CLOUD}/issuetype/1`,
                  id: '1',
                  name: 'Bug',
                  subtask: false,
                  statuses: [
                    { name: 'Open', id: '1', statusCategory: { key: 'new' } },
                    { name: 'In Progress', id: '3', statusCategory: { key: 'indeterminate' } },
                    { name: 'Closed', id: '6', statusCategory: { key: 'done' } },
                  ],
                },
                {
                  id: '10003',
                  name: 'Task',
                  subtask: false,
                  statuses: [
                    { name: 'Open', id: '1' },
                    { name: 'Waiting for review', id: '10002' },
                    { name: 'closed', id: '6' },
                  ],
                },
              ],
            },
          ],
          [
            'GET',
            `${CLOUD}/user/assignable/search?project=HHH&maxResults=50&query=gavin`,
            { json: [{ accountId: '557058:f1', displayName: 'Gavin King' }] },
          ],
        ])
        assert.deepStrictEqual(yield* tracker.choicesIn('HHH', 'milestone'), [{ id: '32100', name: '7.2.0' }])
        assert.deepStrictEqual(yield* tracker.choicesIn('HHH', 'components'), [
          { id: '10220', name: 'hibernate-core' },
          { id: '10221', name: 'hibernate-envers' },
        ])
        // Sub-tasks left out: each needs a parent.
        assert.deepStrictEqual(yield* tracker.choicesIn('HHH', 'type'), [
          { id: '1', name: 'Bug' },
          { id: '10003', name: 'Task' },
        ])
        assert.deepStrictEqual(
          (yield* tracker.choicesIn('HHH', 'status')).map((one) => one.name),
          ['Open', 'In Progress', 'Closed', 'Waiting for review'],
        )
        assert.deepStrictEqual(yield* tracker.choicesIn('HHH', 'labels', 'good first issue'), [
          { id: 'good-first-issue', name: 'good-first-issue' },
        ])
        assert.deepStrictEqual(yield* tracker.choicesIn('HHH', 'assignee', 'gavin'), [
          { id: '557058:f1', name: 'Gavin King', also: ['Gavin King'] },
        ])
        // An issue's, by the project its key is in.
        assert.deepStrictEqual(yield* tracker.choices(issue(), 'milestone'), [{ id: '32100', name: '7.2.0' }])
        assert.strictEqual(sent.at(-1)?.url, `${CLOUD}/project/HHH/versions`)
      }),
    )
  })

  it.effect('files an issue of the type chosen, with its assignee, fix version, components, parent and due day', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        ['POST', `${CLOUD}/issue`, { status: 201, json: { id: '115161', key: 'HHH-20844' } }],
        ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }],
      ])
      yield* tracker.create('HHH', {
        title: 'A summary',
        body: '',
        labels: [],
        fields: {
          type: { id: '1', name: 'Bug' },
          assignee: { add: [{ id: '557058:f1', name: 'Gavin King' }], remove: [] },
          milestone: { id: '32100', name: '7.2.0' },
          components: [
            { id: '10220', name: 'hibernate-core' },
            { id: '10221', name: 'hibernate-envers' },
          ],
          parent: { id: '115000', ref: 'HHH-20000', key: 'HHH-20000' },
          due: '2025-11-30',
        },
      })
      // A type chosen needs no looking up.
      assert.deepStrictEqual(
        sent.map((request) => `${request.method} ${request.url}`),
        [`POST ${CLOUD}/issue`, `GET ${CLOUD}/issue/HHH-20844?${FIELDS}`],
      )
      assert.deepStrictEqual(sent[0]?.body, {
        fields: {
          project: { key: 'HHH' },
          issuetype: { id: '1' },
          summary: 'A summary',
          assignee: { accountId: '557058:f1' },
          fixVersions: [{ id: '32100' }],
          components: [{ id: '10220' }, { id: '10221' }],
          parent: { key: 'HHH-20000' },
          duedate: '2025-11-30',
        },
      })
    }),
  )

  it.effect('reads an issue’s fix version, components, parent, type and due day', () =>
    Effect.gen(function* () {
      const { tracker } = cloud([
        [
          'GET',
          `${CLOUD}/issue/HHH-20845?${FIELDS}`,
          {
            json: cloudIssue({
              fixVersions: [
                { self: `${CLOUD}/version/32100`, id: '32100', name: '7.2.0', archived: false, released: false },
                { self: `${CLOUD}/version/32200`, id: '32200', name: '7.3.0', archived: false, released: false },
              ],
              components: [{ self: `${CLOUD}/component/10220`, id: '10220', name: 'hibernate-core' }],
              parent: {
                id: '115000',
                key: 'HHH-20000',
                self: `${CLOUD}/issue/115000`,
                fields: { summary: 'Bootstrap fails for composite ids', status: { name: 'Open' }, issuetype: { name: 'Bug' } },
              },
              issuetype: { id: '10002', name: 'Sub-task', subtask: true },
              duedate: '2025-11-30',
            }),
          },
        ],
      ])
      const read = yield* tracker.issue('HHH-20845')
      assert.deepStrictEqual(
        [read.milestone, read.components, read.parent, read.type, read.due],
        [
          { id: '32100', name: '7.2.0' },
          ['hibernate-core'],
          { key: 'HHH-20000', title: 'Bootstrap fails for composite ids' },
          'Sub-task',
          '2025-11-30',
        ],
      )
    }),
  )

  it.effect('finds issues through /search/jql, by project, where their work stands, the account’s and words', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([['GET', /\/rest\/api\/3\/search\/jql\?/, { json: { issues: [cloudIssue()], isLast: true } }]])
      assert.deepStrictEqual(
        (yield* tracker.find({ state: 'open', limit: 10 })).issues.map((found) => found.key),
        ['HHH-20844'],
      )
      assert.strictEqual(jqlOf(sent[0]?.url), 'statusCategory != Done ORDER BY updated DESC')
      assert.include(sent[0]?.url, `&maxResults=10&${FIELDS}`)
      yield* tracker.find({ container: 'HHH', state: 'closed', mine: true, text: ' bootstrap "MapKey" ', limit: 5 })
      assert.strictEqual(
        jqlOf(sent[1]?.url),
        'project = "HHH" AND statusCategory = Done AND assignee = currentUser() AND text ~ "bootstrap \\"MapKey\\"" ORDER BY updated DESC',
      )
      yield* tracker.find({ container: 'HHH', state: 'all', text: '  ', limit: 20 })
      assert.strictEqual(jqlOf(sent[2]?.url), 'project = "HHH" ORDER BY updated DESC')
      // Narrowed by nothing, which Cloud refuses: every issue in a project.
      yield* tracker.find({ state: 'all', limit: 20 })
      assert.strictEqual(jqlOf(sent[3]?.url), 'project IS NOT EMPTY ORDER BY updated DESC')
    }),
  )

  it.effect('finds issues by those a name finds, by account id, and by the site’s priorities of each level', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        [
          'GET',
          `${CLOUD}/user/search?query=Ana%20Ruiz&maxResults=10`,
          {
            json: [
              { accountId: '557058:a1', displayName: 'Ana Ruiz' },
              { accountId: '557058:a2', displayName: 'Ana Ruiz-Ortega' },
            ],
          },
        ],
        ['GET', `${CLOUD}/user/search?query=nobody&maxResults=10`, { json: [] }],
        [
          'GET',
          `${CLOUD}/priority`,
          {
            json: [
              { id: '1', name: 'Blocker' },
              { id: '2', name: 'Critical' },
              { id: '3', name: 'Major' },
              { id: '4', name: 'Minor' },
            ],
          },
        ],
        ['GET', /\/rest\/api\/3\/search\/jql\?/, { json: { issues: [cloudIssue()], isLast: true } }],
      ])
      const found = yield* tracker.find({ state: 'open', assignee: '@Ana Ruiz', priority: ['urgent', 'none'], limit: 10 })
      assert.deepStrictEqual([found.issues.map((one) => one.key), found.next], [['HHH-20844'], null])
      assert.strictEqual(
        jqlOf(sent.at(-1)?.url),
        'statusCategory != Done AND assignee in ("557058:a1", "557058:a2") AND (priority in ("Blocker") OR priority is EMPTY) ORDER BY updated DESC',
      )
      // Nobody by that name: nothing found, and no search made.
      const asked = sent.length
      assert.deepStrictEqual(yield* tracker.find({ state: 'open', assignee: 'nobody', limit: 10 }), { issues: [], next: null })
      assert.strictEqual(sent.length, asked + 1)
      // None without a priority asks for none of the site's.
      yield* tracker.find({ state: 'all', priority: ['none'], limit: 10 })
      assert.isFalse(sent.slice(asked + 1).some((request) => request.url.endsWith('/priority')))
    }),
  )

  it.effect('tells a backlog from to do, and cancelled from done, after its search, paging on by its own cursor', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        [
          'GET',
          /\/rest\/api\/3\/search\/jql\?/,
          {
            json: {
              issues: [
                cloudIssue({ status: { name: 'Backlog', statusCategory: { key: 'new' } } }),
                cloudIssue({ status: { name: 'To Do', statusCategory: { key: 'new' } } }),
                cloudIssue({ status: { name: 'Closed', statusCategory: { key: 'done' } }, resolution: { name: "Won't Do" } }),
                cloudIssue({ status: { name: 'Closed', statusCategory: { key: 'done' } }, resolution: { name: 'Fixed' } }),
              ],
              nextPageToken: 'Ck11cGRhdGVk',
              isLast: false,
            },
          },
        ],
      ])
      const found = yield* tracker.find({ state: 'all', status: { names: [], categories: ['backlog', 'cancelled'] }, limit: 4 })
      assert.deepStrictEqual(
        found.issues.map((one) => [one.status.name, one.status.category]),
        [
          ['Backlog', 'backlog'],
          ['Closed', 'cancelled'],
        ],
      )
      assert.strictEqual(found.next, 'Ck11cGRhdGVk')
      assert.strictEqual(jqlOf(sent[0]?.url), 'statusCategory in ("To Do", "Done") ORDER BY updated DESC')
      assert.notInclude(sent[0]?.url, 'nextPageToken')
      yield* tracker.find({ state: 'all', status: { names: [], categories: ['backlog', 'cancelled'] }, limit: 4, cursor: 'Ck11cGRhdGVk' })
      assert.include(sent[1]?.url, '&maxResults=4&')
      assert.strictEqual(new URL(sent[1]?.url ?? '').searchParams.get('nextPageToken'), 'Ck11cGRhdGVk')
    }),
  )

  it.effect('finds keys Jira has when it refuses a search naming one it hasn’t', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        [
          'GET',
          /\/rest\/api\/3\/search\/jql\?/,
          (request) =>
            /HHH-404/.test(jqlOf(request.url) ?? '')
              ? { status: 400, json: { errorMessages: ["An issue with key 'HHH-404' does not exist for field 'key'."] } }
              : { json: { issues: [cloudIssue()], isLast: true } },
        ],
        ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }],
        ['GET', `${CLOUD}/issue/HHH-404?${FIELDS}`, { status: 404, json: { errorMessages: ['Issue does not exist'] } }],
      ])
      const found = yield* tracker.find({ state: 'open', keys: ['hhh-20844', 'HHH-404'], limit: 10 })
      assert.deepStrictEqual([found.issues.map((one) => one.key), found.next], [['HHH-20844'], null])
      assert.strictEqual(jqlOf(sent[0]?.url), 'statusCategory != Done AND key in (HHH-20844, HHH-404) ORDER BY updated DESC')
      assert.strictEqual(jqlOf(sent.at(-1)?.url), 'statusCategory != Done AND key in (HHH-20844) ORDER BY updated DESC')
      // None of them there: nothing found.
      const gone = cloud([
        ['GET', /\/rest\/api\/3\/search\/jql\?/, { status: 400, json: { errorMessages: ["An issue with key 'HHH-404' does not exist"] } }],
        ['GET', `${CLOUD}/issue/HHH-404?${FIELDS}`, { status: 404, json: { errorMessages: ['Issue does not exist'] } }],
      ])
      assert.deepStrictEqual(yield* gone.tracker.find({ state: 'all', keys: ['HHH-404'], limit: 10 }), { issues: [], next: null })
      assert.lengthOf(gone.sent, 2)
      // A refusal of a search without keys stands.
      const refused = cloud([
        [
          'GET',
          /\/rest\/api\/3\/search\/jql\?/,
          { status: 400, json: { errorMessages: ["The value 'Nope' does not exist for the field 'status'."] } },
        ],
      ])
      const failed = yield* Effect.flip(refused.tracker.find({ state: 'all', status: { names: ['Nope'], categories: [] }, limit: 10 }))
      assert.deepStrictEqual([failed.reason, failed.message], ['rejected', "The value 'Nope' does not exist for the field 'status'."])
    }),
  )

  it.effect('finds nothing, unasked, by keys none of which is Jira’s, and refuses what it can’t narrow by', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([])
      assert.deepStrictEqual(yield* tracker.find({ state: 'all', keys: ['#12', 'meridian/api#3'], limit: 10 }), { issues: [], next: null })
      // A project is where a Jira issue lives: a filter by one is never sent, and refused if it is.
      const project = yield* Effect.flip(tracker.find({ state: 'all', project: 'Q4 launch', limit: 10 }))
      const parent = yield* Effect.flip(tracker.find({ state: 'all', parent: 'Bootstrap', limit: 10 }))
      assert.deepStrictEqual(
        [project, parent].map((refusal) => [refusal.product, refusal.reason]),
        [
          ['jira_cloud', 'rejected'],
          ['jira_cloud', 'rejected'],
        ],
      )
      assert.match(parent.message, /Bootstrap/)
      assert.lengthOf(sent, 0)
    }),
  )

  it.effect('reads an issue’s latest comments, oldest first, from ADF', () =>
    Effect.gen(function* () {
      const paragraph = (...content: ReadonlyArray<Record<string, unknown>>) => ({
        type: 'doc',
        version: 1,
        content: [{ type: 'paragraph', content }],
      })
      const { tracker, sent } = cloud([
        [
          'GET',
          `${CLOUD}/issue/HHH-20844/comment?orderBy=-created&maxResults=2`,
          {
            json: {
              startAt: 0,
              maxResults: 2,
              total: 5,
              comments: [
                {
                  self: `${CLOUD}/issue/115161/comment/10005`,
                  id: '10005',
                  author: { accountId: '557058:f1', displayName: 'Gavin King', accountType: 'atlassian' },
                  body: paragraph({ type: 'text', text: 'Fixed in ' }, { type: 'text', text: 'main', marks: [{ type: 'strong' }] }),
                  created: '2026-10-07T09:00:00.000-0700',
                  updated: '2026-10-07T09:00:00.000-0700',
                },
                {
                  self: `${CLOUD}/issue/115161/comment/10004`,
                  id: '10004',
                  author: { accountId: '557058:app', accountType: 'app' },
                  body: paragraph({ type: 'text', text: 'Picked up.' }),
                  created: '2026-10-07T08:00:00.000-0700',
                },
              ],
            },
          },
        ],
      ])
      assert.deepStrictEqual(yield* tracker.comments(issue(), 2), [
        { author: { id: '557058:app', login: '557058:app', name: null, bot: true }, body: 'Picked up.', at: '2026-10-07T15:00:00.000Z' },
        {
          author: { id: '557058:f1', login: 'Gavin King', name: 'Gavin King', bot: false },
          body: 'Fixed in **main**',
          at: '2026-10-07T16:00:00.000Z',
        },
      ])
      assert.lengthOf(sent, 1)
    }),
  )

  it.effect('files an issue at the site’s priority of its level, and without it where the project’s screen takes none', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        ['GET', `${CLOUD}/issue/createmeta/HHH/issuetypes`, { json: { issueTypes: [{ id: '10001', name: 'Bug' }] } }],
        [
          'GET',
          `${CLOUD}/priority`,
          {
            json: [
              { id: '2', name: 'Major' },
              { id: '4', name: 'Low' },
              { id: '5', name: 'Trivial' },
            ],
          },
        ],
        [
          'POST',
          `${CLOUD}/issue`,
          (request) =>
            (request.body as { fields: Record<string, unknown> }).fields.priority === undefined
              ? { status: 201, json: { id: '115161', key: 'HHH-20844' } }
              : { status: 400, json: { errorMessages: [], errors: { priority: "Field 'priority' cannot be set." } } },
        ],
        ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }],
      ])
      yield* tracker.create('HHH', { title: 'A summary', body: '', labels: ['triage'], priority: 'low' })
      assert.deepStrictEqual(sent[2]?.body, {
        fields: { project: { key: 'HHH' }, issuetype: { id: '10001' }, summary: 'A summary', labels: ['triage'], priority: { id: '4' } },
      })
      // Its labels kept, its priority left to the project's default.
      assert.deepStrictEqual(sent[3]?.body, {
        fields: { project: { key: 'HHH' }, issuetype: { id: '10001' }, summary: 'A summary', labels: ['triage'] },
      })
    }),
  )

  it.effect('files a Task in a project, its body in ADF and its labels without spaces, and reads it back', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        [
          'GET',
          `${CLOUD}/issue/createmeta/HHH/issuetypes`,
          {
            json: {
              maxResults: 50,
              startAt: 0,
              total: 3,
              issueTypes: [
                { id: '10002', name: 'Sub-task', subtask: true },
                { id: '10001', name: 'Bug', subtask: false },
                { id: '10003', name: 'Task', subtask: false },
              ],
            },
          },
        ],
        ['POST', `${CLOUD}/issue`, { status: 201, json: { id: '115161', key: 'HHH-20844', self: `${CLOUD}/issue/115161` } }],
        ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue({ labels: ['needs-test'] }) }],
      ])
      const filed = yield* tracker.create('HHH', {
        title: 'A summary',
        body: 'Fails on **bootstrap**.',
        labels: ['needs test', 'Bug  fix', ' '],
      })
      assert.deepStrictEqual([filed.key, filed.labels], ['HHH-20844', ['needs-test']])
      assert.deepStrictEqual(
        sent.map((request) => `${request.method} ${request.url}`),
        [`GET ${CLOUD}/issue/createmeta/HHH/issuetypes`, `POST ${CLOUD}/issue`, `GET ${CLOUD}/issue/HHH-20844?${FIELDS}`],
      )
      assert.deepStrictEqual(sent[1]?.body, {
        fields: {
          project: { key: 'HHH' },
          issuetype: { id: '10003' },
          summary: 'A summary',
          description: {
            type: 'doc',
            version: 1,
            content: [
              {
                type: 'paragraph',
                content: [
                  { type: 'text', text: 'Fails on ' },
                  { type: 'text', text: 'bootstrap', marks: [{ type: 'strong' }] },
                  { type: 'text', text: '.' },
                ],
              },
            ],
          },
          labels: ['needs-test', 'Bug-fix'],
        },
      })
      assert.deepStrictEqual(['a b', '  c\td  e ', 'one'].map(jiraLabelOf), ['a-b', 'c-d-e', 'one'])
    }),
  )

  it.effect('files an issue without its labels where the project’s screen takes none', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        ['GET', `${CLOUD}/issue/createmeta/HHH/issuetypes`, { json: { issueTypes: [{ id: '10001', name: 'Bug' }] } }],
        [
          'POST',
          `${CLOUD}/issue`,
          (request) =>
            (request.body as { fields: Record<string, unknown> }).fields.labels === undefined
              ? { status: 201, json: { id: '115161', key: 'HHH-20844' } }
              : {
                  status: 400,
                  json: {
                    errorMessages: [],
                    errors: { labels: "Field 'labels' cannot be set. It is not on the appropriate screen, or unknown." },
                  },
                },
        ],
        ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }],
      ])
      yield* tracker.create('HHH', { title: 'A summary', body: '', labels: ['triage'] })
      // The first type that isn't a sub-task, where there is no Task; no description for an empty body.
      assert.deepStrictEqual(sent[1]?.body, {
        fields: { project: { key: 'HHH' }, issuetype: { id: '10001' }, summary: 'A summary', labels: ['triage'] },
      })
      assert.deepStrictEqual(sent[2]?.body, { fields: { project: { key: 'HHH' }, issuetype: { id: '10001' }, summary: 'A summary' } })
      assert.lengthOf(sent, 4)
    }),
  )

  it.effect('says when a project has no type of issue it can file, or refuses one for another reason', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        ['GET', `${CLOUD}/issue/createmeta/SUBS/issuetypes`, { json: { issueTypes: [{ id: '10002', name: 'Sub-task', subtask: true }] } }],
        ['GET', `${CLOUD}/issue/createmeta/HHH/issuetypes`, { json: { issueTypes: [{ id: '10003', name: 'Task' }] } }],
        [
          'POST',
          `${CLOUD}/issue`,
          { status: 400, json: { errorMessages: [], errors: { summary: 'You must specify a summary of the issue.' } } },
        ],
      ])
      const none = yield* Effect.flip(tracker.create('SUBS', { title: 'A summary', body: '', labels: [] }))
      assert.deepStrictEqual(
        [none.reason, none.message],
        ['rejected', 'The project SUBS has no type of issue Althar can file: sub-tasks need a parent'],
      )
      assert.lengthOf(sent, 1)
      const refused = yield* Effect.flip(tracker.create('HHH', { title: '', body: '', labels: ['triage'] }))
      assert.deepStrictEqual([refused.reason, refused.message], ['rejected', 'You must specify a summary of the issue.'])
      // Refused for its summary, not its labels: not filed again.
      assert.lengthOf(sent, 3)
    }),
  )
})

describe('Jira Data Center', () => {
  it.effect('says who it signs in as, with a personal access token', () =>
    Effect.gen(function* () {
      const { tracker, sent } = dataCenter([
        [
          'GET',
          `${DC}/myself`,
          {
            json: {
              self: `${DC}/user?username=you`,
              key: 'JIRAUSER10100',
              name: 'you',
              emailAddress: 'you@meridian.dev',
              displayName: 'You Person',
              active: true,
              deleted: false,
              timeZone: 'Europe/London',
              locale: 'en_UK',
            },
          },
        ],
      ])
      assert.deepStrictEqual(yield* tracker.account, { id: 'JIRAUSER10100', login: 'you', name: 'You Person' })
      assert.strictEqual(sent[0]?.headers.authorization, 'Bearer NjQ5pat')
      assert.strictEqual(tracker.product, 'jira_dc')
      const older = dataCenter([['GET', `${DC}/myself`, { json: { name: 'you' } }]])
      assert.deepStrictEqual(yield* older.tracker.account, { id: 'you', login: 'you', name: null })
    }),
  )

  it.effect('reads an issue by its key, its description from wiki markup', () =>
    Effect.gen(function* () {
      const { tracker } = dataCenter([['GET', `${DC}/issue/KAFKA-21043?${FIELDS}`, { json: dcIssue() }]])
      assert.deepStrictEqual(yield* tracker.issue('KAFKA-21043'), {
        id: '13665242',
        ref: 'KAFKA-21043',
        key: 'KAFKA-21043',
        title: '(SASL/OAUTHBEARER) LoginManager cache omits the class loader, so the credential refresh thread outlives its deployment',
        body: [
          '`LoginManager` caches instances by JAAS configuration, login class, login  ',
          'callback class and the `sasl.*` configs.',
          '',
          '### Sequence',
          '',
          '1. Deployment A creates a client. Its LoginManager is cached and  ',
          '   `ExpiringCredentialRefreshingLogin` starts a refresh thread.',
          '1. Deployment B creates a client with the same JAAS configuration.',
          '',
          '### Observed failure',
          '',
          '```java',
          'javax.security.auth.login.LoginException: java.lang.IllegalStateException: Trying to access closed classloader',
          '    at javax.security.auth.login.LoginContext.invoke(LoginContext.java:691)',
          '```',
          '',
          '| Change | Key |',
          '| --- | --- |',
          '| KIP-83 / KAFKA-4180 (0.10.2.0) | JAAS config |',
          '| KAFKA-14676 (3.3.3, 3.4.1, 3.5.0) | + all `sasl.*` configs |',
        ].join('\n'),
        url: 'https://issues.apache.org/jira/browse/KAFKA-21043',
        status: { name: 'Open', category: 'todo' },
        priority: { level: 'medium', name: 'Major' },
        assignees: [{ id: 'JIRAUSER314554', login: 'seokmoyoo', name: 'Seokmo Yoo', bot: false }],
        labels: [],
        container: 'Kafka',
        updatedAt: '2026-10-07T03:24:57.000Z',
        createdAt: '2026-10-02T11:40:03.000Z',
        milestone: null,
        parent: null,
        type: 'Bug',
        due: null,
        components: [],
      })
    }),
  )

  it.effect('reads an issue resolved as not done as cancelled', () =>
    Effect.gen(function* () {
      // KAFKA-1: Resolved, as Invalid.
      const { tracker } = dataCenter([
        [
          'GET',
          `${DC}/issue/KAFKA-1?${FIELDS}`,
          {
            json: dcIssue({
              description:
                'The log4j appender still uses the SyncProducer API. Change it to use the Producer API using the StringEncoder instead.',
              status: { name: 'Resolved', id: '5', statusCategory: { id: 3, key: 'done', name: 'Done' } },
              assignee: null,
              resolution: {
                self: `${DC}/resolution/6`,
                id: '6',
                description: 'The problem isn’t valid and it can’t be fixed.',
                name: 'Invalid',
              },
            }),
          },
        ],
      ])
      const resolved = yield* tracker.issue('KAFKA-1')
      assert.deepStrictEqual(resolved.status, { name: 'Resolved', category: 'cancelled' })
      assert.strictEqual(
        resolved.body,
        'The log4j appender still uses the SyncProducer API. Change it to use the Producer API using the StringEncoder instead.',
      )
      assert.deepStrictEqual(resolved.assignees, [])
    }),
  )

  it.effect('lists the account’s open issues through /search', () =>
    Effect.gen(function* () {
      const { tracker, sent } = dataCenter([
        [
          'GET',
          /\/rest\/api\/2\/search\?/,
          {
            json: {
              expand: 'schema,names',
              startAt: 0,
              maxResults: 50,
              total: 2,
              issues: [dcIssue(), dcIssue({ assignee: { name: 'jkreps' } })],
            },
          },
        ],
      ])
      assert.deepStrictEqual(
        (yield* tracker.mine({ container: 'Kafka' })).map((found) => found.assignees),
        [
          [{ id: 'JIRAUSER314554', login: 'seokmoyoo', name: 'Seokmo Yoo', bot: false }],
          [{ id: 'jkreps', login: 'jkreps', name: null, bot: false }],
        ],
      )
      assert.isTrue(sent[0]?.url.startsWith(`${DC}/search?jql=`))
      assert.strictEqual(
        jqlOf(sent[0]?.url),
        'assignee = currentUser() AND statusCategory != Done AND project = "Kafka" ORDER BY updated DESC',
      )
    }),
  )

  it.effect('comments in wiki markup, and links a pull request', () =>
    Effect.gen(function* () {
      const { tracker, sent } = dataCenter([
        [
          'POST',
          `${DC}/issue/KAFKA-21043/comment`,
          { status: 201, json: { self: `${DC}/issue/13665242/comment/18000000`, id: '18000000' } },
        ],
        ['POST', `${DC}/issue/KAFKA-21043/remotelink`, { json: { id: 700000, self: `${DC}/issue/KAFKA-21043/remotelink/700000` } }],
      ])
      const found = issue({ id: '13665242', ref: 'KAFKA-21043', key: 'KAFKA-21043' })
      yield* tracker.comment(found, 'Opened [a draft](https://github.com/apache/kafka/pull/1) for `LoginManager`.')
      assert.deepStrictEqual(sent[0]?.body, { body: 'Opened [a draft|https://github.com/apache/kafka/pull/1] for {{LoginManager}}.' })
      yield* tracker.link(found, { url: 'https://github.com/apache/kafka/pull/1', title: 'apache/kafka#1' })
      assert.deepStrictEqual(sent[1]?.body, {
        globalId: 'https://github.com/apache/kafka/pull/1',
        object: { url: 'https://github.com/apache/kafka/pull/1', title: 'apache/kafka#1' },
      })
    }),
  )

  it.effect('says when the token is no longer good, without a gateway to ask, or the issue isn’t there', () =>
    Effect.gen(function* () {
      const { tracker, sent } = dataCenter([
        [
          'GET',
          `${DC}/myself`,
          { status: 401, json: { message: 'Client must be authenticated to access this resource.', 'status-code': 401 } },
        ],
        ['GET', `${DC}/issue/KAFKA-99999999?${FIELDS}`, { status: 404, json: { errorMessages: ['Issue Does Not Exist'], errors: {} } }],
      ])
      const signedOut = yield* Effect.flip(tracker.account)
      assert.deepStrictEqual(
        [signedOut.reason, signedOut.message],
        ['unauthorized', 'Client must be authenticated to access this resource.'],
      )
      const missing = yield* Effect.flip(tracker.issue('KAFKA-99999999'))
      assert.deepStrictEqual([missing.reason, missing.message], ['not_found', 'Issue Does Not Exist'])
      assert.lengthOf(sent, 2)
    }),
  )
  it.effect('lists the projects an issue can be filed in, and files one in wiki markup', () =>
    Effect.gen(function* () {
      const { tracker, sent } = dataCenter([
        [
          'GET',
          `${DC}/project`,
          { json: [{ self: `${DC}/project/12311720`, id: '12311720', key: 'KAFKA', name: 'Kafka', projectTypeKey: 'software' }] },
        ],
        [
          'GET',
          `${DC}/issue/createmeta/KAFKA/issuetypes`,
          {
            json: {
              maxResults: 50,
              startAt: 0,
              total: 2,
              isLast: true,
              values: [
                { self: `${DC}/issuetype/7`, id: '7', name: 'Sub-task', subtask: true },
                { self: `${DC}/issuetype/3`, id: '3', name: 'task', subtask: false },
              ],
            },
          },
        ],
        ['POST', `${DC}/issue`, { status: 201, json: { id: '13665242', key: 'KAFKA-21043', self: `${DC}/issue/13665242` } }],
        ['GET', `${DC}/issue/KAFKA-21043?${FIELDS}`, { json: dcIssue() }],
      ])
      assert.deepStrictEqual(yield* tracker.containers(), [{ id: 'KAFKA', key: 'KAFKA', name: 'Kafka' }])
      const filed = yield* tracker.create('KAFKA', { title: 'A summary', body: 'Caches `LoginManager`.', labels: [] })
      assert.strictEqual(filed.key, 'KAFKA-21043')
      assert.deepStrictEqual(sent[2]?.body, {
        fields: { project: { key: 'KAFKA' }, issuetype: { id: '3' }, summary: 'A summary', description: 'Caches {{LoginManager}}.' },
      })
    }),
  )

  it.effect('files one with its assignee by user name, and edits its description in wiki markup', () =>
    Effect.gen(function* () {
      const { tracker, sent } = dataCenter([
        ['GET', `${DC}/issue/createmeta/KAFKA/issuetypes`, { json: { values: [{ id: '3', name: 'Task', subtask: false }] } }],
        ['POST', `${DC}/issue`, { status: 201, json: { id: '13665242', key: 'KAFKA-21043' } }],
        ['PUT', `${DC}/issue/KAFKA-21043`, { status: 204 }],
        ['GET', `${DC}/issue/KAFKA-21043?${FIELDS}`, { json: dcIssue() }],
      ])
      const filed = yield* tracker.create('KAFKA', {
        title: 'A summary',
        body: '',
        labels: [],
        fields: {
          assignee: { add: [{ id: 'chia7712', name: 'Chia-Ping Tsai' }], remove: [] },
          milestone: { id: '12354100', name: '4.2.0' },
        },
      })
      assert.deepStrictEqual(sent[1]?.body, {
        fields: {
          project: { key: 'KAFKA' },
          issuetype: { id: '3' },
          summary: 'A summary',
          assignee: { name: 'chia7712' },
          fixVersions: [{ id: '12354100' }],
        },
      })
      yield* tracker.update(filed, { description: 'Caches `LoginManager`.', components: [{ id: '12313200', name: 'clients' }] })
      assert.deepStrictEqual(sent[3]?.body, {
        fields: { description: 'Caches {{LoginManager}}.', components: [{ id: '12313200' }] },
      })
    }),
  )

  it.effect('takes off the one assignee it has by their user name', () =>
    Effect.gen(function* () {
      const { tracker, sent } = dataCenter([
        ['PUT', `${DC}/issue/KAFKA-21043/assignee`, { status: 204 }],
        ['GET', `${DC}/issue/KAFKA-21043?${FIELDS}`, { json: dcIssue() }],
      ])
      const assigned = issue({
        ref: 'KAFKA-21043',
        key: 'KAFKA-21043',
        assignees: [{ id: 'JIRAUSER314554', login: 'seokmoyoo', name: 'Seokmo Yoo', bot: false }],
      })
      yield* tracker.update(assigned, { assignee: { add: [], remove: [{ id: 'seokmoyoo', name: 'Seokmo Yoo' }] } })
      assert.deepStrictEqual(sent[0]?.body, { name: null })
    }),
  )

  it.effect('finds issues through /search, and reads an issue’s comments from wiki markup', () =>
    Effect.gen(function* () {
      const { tracker, sent } = dataCenter([
        ['GET', /\/rest\/api\/2\/search\?/, { json: { startAt: 0, maxResults: 50, total: 1, issues: [dcIssue()] } }],
        [
          'GET',
          `${DC}/issue/KAFKA-21043/comment?orderBy=-created&maxResults=10`,
          {
            json: {
              startAt: 0,
              maxResults: 10,
              total: 2,
              comments: [
                {
                  self: `${DC}/issue/13665242/comment/18000001`,
                  id: '18000001',
                  body: 'Thanks!',
                  created: '2026-10-08T10:00:00.000+0000',
                },
                {
                  self: `${DC}/issue/13665242/comment/18000000`,
                  id: '18000000',
                  author: { name: 'chia7712', key: 'JIRAUSER1', displayName: 'Chia-Ping Tsai' },
                  body: 'Opened [a draft|https://github.com/apache/kafka/pull/1] for {{LoginManager}}.',
                  created: '2026-10-07T03:24:57.000+0000',
                },
              ],
            },
          },
        ],
      ])
      const found = yield* tracker.find({ container: 'KAFKA', state: 'open', mine: true, limit: 50 })
      assert.isTrue(sent[0]?.url.startsWith(`${DC}/search?jql=`))
      assert.strictEqual(
        jqlOf(sent[0]?.url),
        'project = "KAFKA" AND statusCategory != Done AND assignee = currentUser() ORDER BY updated DESC',
      )
      const said = yield* tracker.comments(found.issues[0] ?? issue(), 10)
      assert.deepStrictEqual(said, [
        {
          author: { id: 'JIRAUSER1', login: 'chia7712', name: 'Chia-Ping Tsai', bot: false },
          body: 'Opened [a draft](https://github.com/apache/kafka/pull/1) for `LoginManager`.',
          at: '2026-10-07T03:24:57.000Z',
        },
        { author: null, body: 'Thanks!', at: '2026-10-08T10:00:00.000Z' },
      ])
    }),
  )

  it.effect('pages a search by its offset, and finds those a name finds by user name', () =>
    Effect.gen(function* () {
      const { tracker, sent } = dataCenter([
        ['GET', `${DC}/user/search?username=chia`, { json: [{ name: 'chia7712', key: 'JIRAUSER1', displayName: 'Chia-Ping Tsai' }] }],
        [
          'GET',
          /\/rest\/api\/2\/search\?/,
          (request) =>
            new URL(request.url).searchParams.get('startAt') === null
              ? { json: { startAt: 0, maxResults: 2, total: 3, issues: [dcIssue(), dcIssue()] } }
              : { json: { startAt: 2, maxResults: 2, total: 3, issues: [dcIssue()] } },
        ],
      ])
      const first = yield* tracker.find({ container: 'KAFKA', state: 'open', assignee: 'chia', limit: 2 })
      assert.deepStrictEqual([first.issues.length, first.next], [2, '2'])
      assert.strictEqual(
        jqlOf(sent[1]?.url),
        'project = "KAFKA" AND statusCategory != Done AND assignee in ("chia7712") ORDER BY updated DESC',
      )
      assert.include(sent[1]?.url, '&maxResults=2&')
      const second = yield* tracker.find({ container: 'KAFKA', state: 'open', assignee: 'chia', limit: 2, cursor: first.next ?? '' })
      assert.deepStrictEqual([second.issues.length, second.next], [1, null])
      assert.strictEqual(new URL(sent.at(-1)?.url ?? '').searchParams.get('startAt'), '2')
    }),
  )

  it.effect('reads an issue’s parent by its key where it has no summary, and no day it was made where none is said', () =>
    Effect.gen(function* () {
      const { tracker } = dataCenter([
        [
          'GET',
          `${DC}/issue/KAFKA-21043?${FIELDS}`,
          {
            json: dcIssue({
              parent: { key: 'KAFKA-1' },
              created: undefined,
              issuetype: undefined,
              duedate: undefined,
              components: undefined,
            }),
          },
        ],
      ])
      const read = yield* tracker.issue('KAFKA-21043')
      assert.deepInclude(read, { parent: { key: 'KAFKA-1', title: 'KAFKA-1' }, type: null, due: null, components: [] })
      assert.notProperty(read, 'createdAt')
    }),
  )

  it.effect('lists everyone and every label where no name is wanted, and a project’s types where they come as values', () =>
    Effect.gen(function* () {
      const { tracker } = dataCenter([
        [
          'GET',
          `${DC}/user/assignable/search?project=KAFKA&maxResults=50`,
          { json: [{ name: 'chia7712', key: 'JIRAUSER1' }, { accountId: '557058:f1' }] },
        ],
        [
          'GET',
          `${DC}/issue/createmeta/KAFKA/issuetypes`,
          {
            json: {
              values: [
                { id: '5', name: 'Sub-task', subtask: true },
                { id: '1', name: 'Bug', subtask: false },
              ],
            },
          },
        ],
      ])
      assert.deepStrictEqual(yield* tracker.choicesIn('KAFKA', 'assignee', ' '), [
        { id: 'chia7712', name: 'chia7712', also: ['chia7712'] },
        { id: '557058:f1', name: '557058:f1', also: ['557058:f1'] },
      ])
      assert.deepStrictEqual(yield* tracker.choicesIn('KAFKA', 'labels'), [])
      assert.deepStrictEqual(yield* tracker.choicesIn('KAFKA', 'labels', ' '), [])
      assert.deepStrictEqual(yield* tracker.choicesIn('KAFKA', 'type'), [{ id: '1', name: 'Bug' }])
    }),
  )
})

describe('changing and finding, where little is offered', () => {
  const transitions = [
    { id: '71', name: 'Close', to: { name: 'Closed', id: '71', statusCategory: { key: 'done' } } },
    { id: '11', name: 'Back', to: { name: 'Backlog', id: '11' } },
  ]

  it.effect('closes an issue into any of Done’s category where there is no Done, and says where there is no way there', () =>
    Effect.gen(function* () {
      const closing = (offered: ReadonlyArray<unknown>) =>
        cloud([
          ['GET', `${CLOUD}/issue/HHH-20844/transitions`, { json: { transitions: offered } }],
          ['POST', `${CLOUD}/issue/HHH-20844/transitions`, { status: 204 }],
          ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }],
        ])
      const into = closing(transitions)
      yield* into.tracker.update(issue(), { close: true })
      assert.deepStrictEqual(into.sent[1]?.body, { transition: { id: '71' } })
      const none = yield* Effect.flip(closing(transitions.slice(1)).tracker.update(issue(), { close: true }))
      assert.strictEqual(none.message, 'Its workflow has no way from Waiting for review into Done')
    }),
  )

  it.effect('adds a label with no field beside it, and files at the default where the site won’t say its priorities', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        ['PUT', `${CLOUD}/issue/HHH-20844`, { status: 204 }],
        ['GET', `${CLOUD}/issue/HHH-20844?${FIELDS}`, { json: cloudIssue() }],
        ['GET', `${CLOUD}/priority`, { status: 403 }],
        ['POST', `${CLOUD}/issue`, { json: { id: '115161', key: 'HHH-20844' } }],
      ])
      yield* tracker.update(issue(), { labels: { add: [{ id: 'orm', name: 'orm' }], remove: [] } })
      assert.deepStrictEqual(sent[0]?.body, { update: { labels: [{ add: 'orm' }] } })
      yield* tracker.create('HHH', { title: 'T', body: '', labels: [], priority: 'high', fields: { type: { id: '1', name: 'Bug' } } })
      assert.notNestedProperty(sent.find((one) => one.method === 'POST')?.body as object, 'fields.priority')
    }),
  )

  it.effect('refuses to find by a project or a part Jira hasn’t, and keeps what it finds to those changed since', () =>
    Effect.gen(function* () {
      const { tracker, sent } = cloud([
        [
          'GET',
          /\/search\/jql\?/,
          { json: { issues: [cloudIssue(), { ...cloudIssue({ updated: '2020-01-01T00:00:00.000+0000' }), key: 'HHH-1' }] } },
        ],
      ])
      const project = yield* Effect.flip(tracker.find({ state: 'all', limit: 10, project: 'Hibernate' }))
      assert.include(project.message, 'find in it as the container')
      assert.lengthOf(sent, 0)
      const since = yield* tracker.find({ state: 'all', limit: 10, updatedSince: '2026-01-01' })
      assert.deepStrictEqual([since.issues.map((one) => one.key), since.next], [['HHH-20844'], null])
      yield* tracker.find({ state: 'all', limit: 10, updatedSince: 'last week' })
      assert.include(jqlOf(sent.at(-1)?.url), 'updated >= "last week"')
    }),
  )
})
