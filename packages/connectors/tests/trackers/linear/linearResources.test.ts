import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { parse } from 'graphql'

import { LINEAR_RESOURCES, type LinearResource } from '../../../src/trackers/linear/linearResources'
import { stubFetch, variablesOf } from '../../stub'
import { linearRelationChange, linearRelationsRequest, linearResourceRequest, makeServiceApi } from '../../held'

describe('Linear workspace resources', () => {
  it('builds reads, paginated lists, creates and updates from the resource’s exact GraphQL contract', () => {
    for (const entity of Object.keys(LINEAR_RESOURCES) as Array<LinearResource>) {
      for (const action of ['list', 'read', 'save'] as const) {
        const request = linearResourceRequest(entity, action, {
          id: 'id',
          cursor: 'after',
          limit: 10,
          filter: { id: { eq: 'id' } },
          data: { content: 'Markdown\n\n"Quoted"' },
        })
        assert.doesNotThrow(() => parse(request.query ?? ''))
        assert.notInclude(request.query ?? '', '"Quoted"')
        assert.include(request.query ?? '', LINEAR_RESOURCES[entity].fields)
      }
      assert.include(linearResourceRequest(entity, 'save', {}).query ?? '', `${LINEAR_RESOURCES[entity].result}Create`)
      assert.include(linearResourceRequest(entity, 'save', { id: 'x' }).query ?? '', `${LINEAR_RESOURCES[entity].result}Update`)
    }
  })

  it('distinguishes the incoming blockers from outgoing blocks and preserves duplicate direction', () => {
    assert.include(linearRelationsRequest('DEV-1', 'incoming', 'cursor').query ?? '', 'inverseRelations')
    assert.include(linearRelationsRequest('DEV-1', 'outgoing').query ?? '', 'result: relations')
    assert.deepStrictEqual(linearRelationChange('a', 'b', 'blocked_by').variables, {
      input: { issueId: 'b', relatedIssueId: 'a', type: 'blocks' },
    })
    assert.deepStrictEqual(linearRelationChange('duplicate', 'original', 'duplicate').variables, {
      input: { issueId: 'duplicate', relatedIssueId: 'original', type: 'duplicate' },
    })
    assert.deepStrictEqual(linearRelationChange('a', 'b', 'related', 'relation-id').variables, { id: 'relation-id' })
  })

  it.effect('uploads bytes without the Linear credential before creating an issue resource', () =>
    Effect.gen(function* () {
      const { fetch, sent } = stubFetch([
        [
          'POST',
          'https://api.linear.app/graphql',
          (request) =>
            JSON.stringify(request.body).includes('fileUpload')
              ? {
                  json: {
                    data: {
                      result: {
                        success: true,
                        uploadFile: {
                          uploadUrl: 'https://uploads.linear.app/put?signature=x',
                          assetUrl: 'https://uploads.linear.app/report.txt',
                          headers: [{ key: 'x-amz-acl', value: 'private' }],
                        },
                      },
                    },
                  },
                }
              : {
                  json: {
                    data: {
                      result: {
                        success: true,
                        attachment: { id: 'asset', title: 'report.txt', url: 'https://uploads.linear.app/report.txt' },
                      },
                    },
                  },
                },
        ],
        ['PUT', 'https://uploads.linear.app/put?signature=x', { status: 200 }],
      ])
      const api = makeServiceApi('linear', {
        fetch,
        apiUrl: 'https://api.linear.app',
        webUrl: 'https://linear.app',
        credential: Effect.succeed({ kind: 'key', token: 'linear-secret' }),
      })
      const result = yield* api.uploadAttachment('issue-id', 'report.txt', 'text/plain', new TextEncoder().encode('Report'))
      assert.include(JSON.stringify(result.body), 'asset')
      assert.isUndefined(sent[1]?.headers.authorization)
      assert.strictEqual(sent[1]?.redirect, 'error')
      assert.deepStrictEqual(variablesOf(sent[2]), {
        input: { issueId: 'issue-id', title: 'report.txt', url: 'https://uploads.linear.app/report.txt' },
      })
      assert.strictEqual(new TextDecoder().decode(sent[1]?.bytes), 'Report')
    }),
  )

  it.effect('sends a file with one media type, Linear’s own where it says one, however it writes the header', () =>
    Effect.gen(function* () {
      const uploadFile = {
        uploadUrl: 'https://uploads.linear.app/put',
        assetUrl: 'https://uploads.linear.app/report.txt',
        headers: [{ key: 'Content-Type', value: 'text/plain; charset=utf-8' }],
      }
      const { fetch } = stubFetch([
        ['POST', 'https://api.linear.app/graphql', { json: { data: { result: { success: true, uploadFile } } } }],
        ['PUT', uploadFile.uploadUrl, { status: 200 }],
      ])
      const types: Array<string | null> = []
      const api = makeServiceApi('linear', {
        fetch: (input, init) => {
          // As `fetch` itself reads them: two of a name are one, their values joined.
          if (init?.method === 'PUT') types.push(new Headers(init.headers).get('content-type'))
          return fetch(input, init)
        },
        apiUrl: 'https://api.linear.app',
        webUrl: 'https://linear.app',
        credential: Effect.succeed({ kind: 'key', token: 't' }),
      })
      yield* api.uploadAttachment('i', 'report.txt', 'text/plain', new Uint8Array([1]))
      assert.deepStrictEqual(types, ['text/plain; charset=utf-8'])
    }),
  )

  it.effect('never links a failed upload and refuses an attachment larger than its limit', () =>
    Effect.gen(function* () {
      const { fetch, sent } = stubFetch([
        [
          'POST',
          'https://api.linear.app/graphql',
          {
            json: {
              data: {
                result: {
                  success: true,
                  uploadFile: { uploadUrl: 'https://uploads.linear.app/put', assetUrl: 'https://uploads.linear.app/report', headers: [] },
                },
              },
            },
          },
        ],
        ['PUT', 'https://uploads.linear.app/put', { status: 500 }],
      ])
      const api = makeServiceApi('linear', {
        fetch,
        apiUrl: 'https://api.linear.app',
        webUrl: 'https://linear.app',
        credential: Effect.succeed({ kind: 'key', token: 't' }),
      })
      yield* Effect.flip(api.uploadAttachment('i', 'report', 'text/plain', new Uint8Array([1])))
      assert.lengthOf(sent, 2)
      yield* Effect.flip(api.uploadAttachment('i', 'report', 'text/plain', new Uint8Array(5 * 1024 * 1024 + 1)))
      assert.lengthOf(sent, 2)
    }),
  )

  it.effect('sends a file nowhere but where Linear keeps files, and only with the headers of a file', () =>
    Effect.gen(function* () {
      const uploading = (result: unknown) => {
        const { fetch, sent } = stubFetch([['POST', 'https://api.linear.app/graphql', { json: { data: { result } } }]])
        const api = makeServiceApi('linear', {
          fetch,
          apiUrl: 'https://api.linear.app',
          webUrl: 'https://linear.app',
          credential: Effect.succeed({ kind: 'key', token: 't' }),
        })
        return Effect.map(Effect.flip(api.uploadAttachment('i', 'report', 'text/plain', new Uint8Array([1]))), (error) => {
          assert.strictEqual(error.reason, 'invalid_response')
          assert.lengthOf(sent, 1)
          return error.message
        })
      }
      const to = (uploadUrl: string, headers: ReadonlyArray<{ key: string; value: string }> = []) =>
        uploading({ success: true, uploadFile: { uploadUrl, assetUrl: 'https://uploads.linear.app/report', headers } })
      assert.include(yield* uploading({ success: 'yes' }), 'did not return an upload destination')
      assert.include(yield* uploading({ success: false, uploadFile: null }), 'did not prepare the attachment upload')
      assert.include(yield* uploading({ success: true, uploadFile: null }), 'did not prepare the attachment upload')
      assert.include(yield* to('nowhere'), 'an invalid upload URL')
      for (const url of ['http://uploads.linear.app/a', 'https://files.example.test/a', 'https://a:b@uploads.linear.app/a'])
        assert.include(yield* to(url), 'an unsupported upload destination')
      assert.include(yield* to('https://uploads.linear.app/a', [{ key: 'Authorization', value: 'x' }]), 'an unsupported upload header')
    }),
  )

  it('asks for the first fifty of all of them where nothing narrows a list', () => {
    const plan = linearResourceRequest('project', 'list', {})
    assert.deepStrictEqual(plan.variables, { first: 50, after: null, filter: {} })
  })
})
