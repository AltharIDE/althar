import { assert, describe, it } from '@effect/vitest'
import { Effect, Fiber } from 'effect'
import { TestClock } from 'effect/testing'

import type { Fetch } from '../../src/http/http'
import type { Service } from '../../src/model/model'
import { type Answer as Canned, stubFetch } from '../stub'
import { identify, jiraCloudSiteOf } from '../held'

/** A page, as a server that isn't the one asked for answers. */
const page: Canned = { status: 404, text: '<!doctype html><title>Not found</title>' }

const offline: Fetch = () => Promise.reject(new TypeError('fetch failed'))

/** Jira's server info, as it always answers: where it lives, and its version. */
const jira = (more: Record<string, unknown>) => ({
  baseUrl: 'https://jira.northwind.dev',
  version: '9.12.2',
  versionNumbers: [9, 12, 2],
  ...more,
})

describe('identifying a company’s own server', () => {
  it.effect('knows GitLab by the header it marks every answer with, a stranger’s included, or by its version', () =>
    Effect.gen(function* () {
      const { fetch, sent } = stubFetch([
        [
          'GET',
          'https://gitlab.northwind.dev/api/v4/version',
          { status: 401, json: { message: '401 Unauthorized' }, headers: { 'x-gitlab-meta': '{"correlation_id":"c1","version":"1"}' } },
        ],
        ['GET', 'https://code.northwind.dev/api/v4/version', { json: { version: '17.5.0', revision: 'abc' } }],
      ])
      assert.deepStrictEqual(yield* identify(fetch, 'gitlab', ' gitlab.northwind.dev '), {
        product: 'gitlab',
        webUrl: 'https://gitlab.northwind.dev',
        reason: null,
      })
      // Asked without signing in.
      assert.isUndefined(sent[0]?.headers.authorization)
      assert.strictEqual((yield* identify(fetch, 'gitlab', 'https://code.northwind.dev/northwind/api')).product, 'gitlab')
    }),
  )

  it.effect('knows Bitbucket Data Center by its application’s name', () =>
    Effect.gen(function* () {
      const { fetch } = stubFetch([
        ['GET', 'https://git.northwind.dev/rest/api/1.0/application-properties', { json: { displayName: 'Bitbucket', version: '8.19.0' } }],
        ['GET', 'https://wiki.northwind.dev/rest/api/1.0/application-properties', { json: { displayName: 'Confluence', version: '9.0' } }],
      ])
      assert.deepStrictEqual(yield* identify(fetch, 'bitbucket', 'https://git.northwind.dev/'), {
        product: 'bitbucket_dc',
        webUrl: 'https://git.northwind.dev',
        reason: null,
      })
      assert.deepStrictEqual(yield* identify(fetch, 'bitbucket', 'wiki.northwind.dev'), {
        product: null,
        webUrl: 'https://wiki.northwind.dev',
        reason: 'other',
      })
    }),
  )

  it.effect('knows GitHub Enterprise Server by the version its meta says', () =>
    Effect.gen(function* () {
      const { fetch } = stubFetch([
        [
          'GET',
          'https://github.northwind.dev/api/v3/meta',
          { json: { installed_version: '3.14.2', verifiable_password_authentication: true } },
        ],
      ])
      assert.deepStrictEqual(yield* identify(fetch, 'github', 'github.northwind.dev/northwind/api'), {
        product: 'github',
        webUrl: 'https://github.northwind.dev',
        reason: null,
      })
      const elsewhere = stubFetch([['GET', 'https://github.northwind.dev/api/v3/meta', { json: { hooks: [] } }]])
      assert.strictEqual((yield* identify(elsewhere.fetch, 'github', 'github.northwind.dev')).reason, 'other')
    }),
  )

  it.effect('tells Jira Cloud from Data Center by its server info, where it lives as well', () =>
    Effect.gen(function* () {
      const { fetch } = stubFetch([
        [
          'GET',
          'https://northwind.atlassian.net/rest/api/2/serverInfo',
          { json: jira({ deploymentType: 'Cloud', baseUrl: 'https://northwind.atlassian.net' }) },
        ],
        [
          'GET',
          'https://jira.northwind.dev/rest/api/2/serverInfo',
          { json: jira({ deploymentType: 'Server', baseUrl: 'https://jira.northwind.dev/' }) },
        ],
        // A Jira under a path: the origin answers with a page, the path with Jira.
        ['GET', 'https://issues.northwind.dev/rest/api/2/serverInfo', page],
        [
          'GET',
          'https://issues.northwind.dev/jira/rest/api/2/serverInfo',
          { json: jira({ deploymentType: 'Server', baseUrl: 'https://issues.northwind.dev/jira' }) },
        ],
        // A custom domain whose Jira says it lives somewhere else: kept where it was asked.
        [
          'GET',
          'https://tickets.northwind.dev/rest/api/2/serverInfo',
          { json: jira({ deploymentType: 'Cloud', baseUrl: 'https://northwind.atlassian.net' }) },
        ],
        // A Jira that says it lives at a host that only starts like the one asked, or with a password in it: kept where it was asked.
        [
          'GET',
          'https://jira.halyard.dev/rest/api/2/serverInfo',
          { json: jira({ deploymentType: 'Server', baseUrl: 'https://jira.halyard.dev.elsewhere.test' }) },
        ],
        [
          'GET',
          'https://desk.halyard.dev/rest/api/2/serverInfo',
          { json: jira({ deploymentType: 'Server', baseUrl: 'https://someone:secret@desk.halyard.dev' }) },
        ],
        ['GET', 'https://refused.northwind.dev/rest/api/2/serverInfo', { status: 403, json: jira({ deploymentType: 'Server' }) }],
        // Any other JSON isn't Jira.
        ['GET', 'https://json.northwind.dev/rest/api/2/serverInfo', { json: { hello: 'world' } }],
        ['GET', 'https://empty.northwind.dev/rest/api/2/serverInfo', { json: {} }],
      ])
      assert.deepStrictEqual(yield* identify(fetch, 'jira', 'https://northwind.atlassian.net/jira/your-work'), {
        product: 'jira_cloud',
        webUrl: 'https://northwind.atlassian.net',
        reason: null,
      })
      assert.deepStrictEqual(yield* identify(fetch, 'jira', 'jira.northwind.dev'), {
        product: 'jira_dc',
        webUrl: 'https://jira.northwind.dev',
        reason: null,
      })
      assert.deepStrictEqual(yield* identify(fetch, 'jira', 'https://issues.northwind.dev/jira/secure/Dashboard.jspa'), {
        product: 'jira_dc',
        webUrl: 'https://issues.northwind.dev/jira',
        reason: null,
      })
      assert.deepStrictEqual(yield* identify(fetch, 'jira', 'tickets.northwind.dev'), {
        product: 'jira_cloud',
        webUrl: 'https://tickets.northwind.dev',
        reason: null,
      })
      assert.strictEqual((yield* identify(fetch, 'jira', 'jira.halyard.dev')).webUrl, 'https://jira.halyard.dev')
      assert.strictEqual((yield* identify(fetch, 'jira', 'desk.halyard.dev')).webUrl, 'https://desk.halyard.dev')
      assert.strictEqual((yield* identify(fetch, 'jira', 'refused.northwind.dev')).reason, 'other')
      assert.strictEqual((yield* identify(fetch, 'jira', 'json.northwind.dev')).reason, 'other')
      assert.strictEqual((yield* identify(fetch, 'jira', 'empty.northwind.dev')).reason, 'other')
    }),
  )

  it.effect('finds a Jira Cloud site’s API at its atlassian.net address, where it lives on its own domain', () =>
    Effect.gen(function* () {
      const { fetch, sent } = stubFetch([
        [
          'GET',
          'https://tickets.northwind.dev/rest/api/2/serverInfo',
          { json: jira({ deploymentType: 'Cloud', baseUrl: 'https://northwind.atlassian.net/' }) },
        ],
        // A server that names somewhere not Atlassian's, or Atlassian's without HTTPS or with a password: its own address stands.
        [
          'GET',
          'https://jira.halyard.dev/rest/api/2/serverInfo',
          { json: jira({ deploymentType: 'Cloud', baseUrl: 'https://elsewhere.test' }) },
        ],
        [
          'GET',
          'https://plain.halyard.dev/rest/api/2/serverInfo',
          { json: jira({ deploymentType: 'Cloud', baseUrl: 'http://halyard.atlassian.net' }) },
        ],
        [
          'GET',
          'https://secret.halyard.dev/rest/api/2/serverInfo',
          { json: jira({ deploymentType: 'Cloud', baseUrl: 'https://someone:secret@halyard.atlassian.net' }) },
        ],
        [
          'GET',
          'https://lookalike.halyard.dev/rest/api/2/serverInfo',
          { json: jira({ baseUrl: 'https://halyard.atlassian.net.evil.test' }) },
        ],
        ['GET', 'https://quiet.halyard.dev/rest/api/2/serverInfo', page],
      ])
      assert.strictEqual(yield* jiraCloudSiteOf(fetch, 'https://tickets.northwind.dev'), 'https://northwind.atlassian.net')
      // Asked without signing in.
      assert.isUndefined(sent[0]?.headers.authorization)
      for (const site of ['jira', 'plain', 'secret', 'lookalike', 'quiet'].map((name) => `https://${name}.halyard.dev`))
        assert.strictEqual(yield* jiraCloudSiteOf(fetch, site), site)
      assert.strictEqual(yield* jiraCloudSiteOf(offline, 'https://away.halyard.dev'), 'https://away.halyard.dev')
      // An atlassian.net site is its own, without asking.
      const before = sent.length
      assert.strictEqual(yield* jiraCloudSiteOf(fetch, 'https://northwind.atlassian.net'), 'https://northwind.atlassian.net')
      assert.lengthOf(sent, before)
    }),
  )

  it.effect('says when nothing answers, in time or at all', () =>
    Effect.gen(function* () {
      for (const service of ['gitlab', 'bitbucket', 'github', 'jira'] as const)
        assert.deepStrictEqual(yield* identify(offline, service, 'https://git.northwind.dev/team'), {
          product: null,
          webUrl: 'https://git.northwind.dev',
          reason: 'unreachable',
        })
      const silent: Fetch = () => new Promise(() => undefined)
      const fiber = yield* Effect.forkChild(identify(silent, 'gitlab', 'gitlab.northwind.dev'))
      yield* TestClock.adjust('6 seconds')
      assert.strictEqual((yield* Fiber.join(fiber)).reason, 'unreachable')
    }),
  )

  it.effect('says when something else answers, there or under the path typed', () =>
    Effect.gen(function* () {
      const { fetch, sent } = stubFetch([
        ['GET', 'https://code.northwind.dev/api/v4/version', page],
        ['GET', 'https://code.northwind.dev/git/api/v4/version', page],
      ])
      assert.deepStrictEqual(yield* identify(fetch, 'gitlab', 'https://code.northwind.dev/git/northwind'), {
        product: null,
        webUrl: 'https://code.northwind.dev',
        reason: 'other',
      })
      assert.deepStrictEqual(
        sent.map((request) => request.url),
        ['https://code.northwind.dev/api/v4/version', 'https://code.northwind.dev/git/api/v4/version'],
      )
      // Linear and Trello run on no company's server: whatever answers is something else.
      for (const service of ['linear', 'trello', 'clickup'] satisfies ReadonlyArray<Service>)
        assert.strictEqual((yield* identify(fetch, service, 'code.northwind.dev')).reason, 'other')
    }),
  )

  it.effect('keeps the address asked where Jira says it lives at none, and its site where that isn’t Atlassian’s', () =>
    Effect.gen(function* () {
      const base = 'https://jira.northwind.dev'
      const answering = (said: string) => stubFetch([['GET', `${base}/rest/api/2/serverInfo`, { json: jira({ baseUrl: said }) }]]).fetch
      assert.strictEqual((yield* identify(answering('not an address'), 'jira', base)).webUrl, base)
      assert.strictEqual(yield* jiraCloudSiteOf(answering('not an address'), base), base)
    }),
  )

  it.effect('says when what was typed isn’t an address', () =>
    Effect.gen(function* () {
      for (const typed of ['', '   ', 'not a server', 'localhost', 'ftp://files.northwind.dev', 'https://'])
        assert.deepStrictEqual(yield* identify(offline, 'gitlab', typed), { product: null, webUrl: typed.trim(), reason: 'invalid' })
    }),
  )
})
