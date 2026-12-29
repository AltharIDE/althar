import { assert, describe, it } from '@effect/vitest'
import { Schema } from 'effect'

import { FeedObjects, type Place, touches, touchesAny, type Touching } from '../../src/index'

/*
 * What a change touches, said once (docs/plans/sync.md, 0.2): each kind of change moves the places the desktop's feed
 * read again for it (apps/desktop/src/renderer/data/feed.ts), and no more.
 */

const change = (aggregateType: string, more: Partial<Touching> = {}): Touching => ({
  aggregateType,
  aggregateId: 'id_1',
  projectId: 'prj_1',
  threadId: null,
  ...more,
})

const kinds = (places: ReadonlyArray<Place>) => places.map((one) => one.place).sort()

describe('touches', () => {
  it('moves a card where it shows: the workspace, the projects, its board, its coordinator, its pulse and its artifacts', () => {
    const places = touches(change('card'))
    assert.deepStrictEqual(kinds(places), ['artifacts', 'board', 'coordinator', 'home', 'projects', 'pulse'])
    assert.isTrue(places.some((one) => one.place === 'board' && one.projectId === 'prj_1'))
    assert.isTrue(places.some((one) => one.place === 'pulse' && one.projectId === 'prj_1'))
    assert.isTrue(places.some((one) => one.place === 'coordinator' && one.projectId === 'prj_1'))
  })

  it('moves the workspace with no more than a decision the rules made, and no board', () => {
    assert.deepStrictEqual(kinds(touches(change('decision'))), ['home'])
  })

  it('moves a thread with what is said in it, and nothing else of its project', () => {
    const places = touches(change('thread_item', { threadId: 'thr_1' }))
    assert.deepStrictEqual(places, [{ place: 'thread', threadId: 'thr_1' }])
  })

  it('moves every thread of a project, its tracker and its connections, as the project is renamed', () => {
    const places = touches(change('project', { aggregateId: 'prj_1' }))
    assert.deepStrictEqual(kinds(places), ['board', 'connections', 'coordinator', 'home', 'projects', 'repositories', 'threads', 'tracker'])
  })

  it('moves every project’s code, its tracker and every coordinator as a connection changes, and no board', () => {
    const places = touches(change('connection', { projectId: null }))
    assert.isTrue(places.some((one) => one.place === 'repositories' && one.projectId === null))
    assert.isTrue(places.some((one) => one.place === 'tracker' && one.projectId === null))
    assert.isTrue(places.some((one) => one.place === 'coordinator' && one.projectId === null))
    assert.isFalse(touchesAny(change('connection', { projectId: null }), 'board'))
  })

  it('moves an automation’s page by its id, and every one of the project’s for one of its runs', () => {
    assert.isTrue(
      touches(change('automation', { aggregateId: 'aut_1' })).some((one) => one.place === 'automation' && one.automationId === 'aut_1'),
    )
    assert.isTrue(touches(change('automation_occurrence')).some((one) => one.place === 'automation' && one.automationId === null))
  })

  it('moves the settings and who changed what as an agent changes a setting, and the agents with their catalog', () => {
    assert.deepStrictEqual(kinds(touches(change('setting', { projectId: null, aggregateId: 'settings:coAuthor' }))), [
      'instructions',
      'repositories',
      'rules',
      'settingChanges',
      'settings',
      'skills',
      'tracker',
    ])
    assert.isTrue(touchesAny(change('setting', { projectId: null, aggregateId: 'acp-catalog:dev_1' }), 'agents'))
  })

  it('moves the tools each lead is given as who is given a server or skill changes, or a skill does, and no other setting', () => {
    assert.isTrue(touchesAny(change('setting', { projectId: null, aggregateId: 'settings:agentTools' }), 'agentTools'))
    assert.isTrue(touchesAny(change('skill', { projectId: null }), 'agentTools'))
    assert.isFalse(touchesAny(change('setting', { projectId: null, aggregateId: 'settings:coAuthor' }), 'agentTools'))
  })

  it('moves the projects as listed, its rules and its threads as a project’s rules change', () => {
    assert.deepStrictEqual(kinds(touches(change('policy'))), ['projects', 'rules', 'threads'])
  })

  it('moves the pickers, the presets and the devices with what was written and logged nowhere before', () => {
    assert.deepStrictEqual(kinds(touches(change('model_preference', { projectId: null }))), ['models'])
    assert.deepStrictEqual(kinds(touches(change('preset'))), ['presets'])
    assert.deepStrictEqual(kinds(touches(change('client_device', { projectId: null }))), ['devices'])
  })

  it('moves a canvas and its project’s canvases and artifacts', () => {
    const places = touches(change('canvas', { aggregateId: 'cnv_1' }))
    assert.deepStrictEqual(kinds(places), ['artifacts', 'canvas', 'canvases'])
  })

  it('moves the folders with a task or its worktree', () => {
    assert.isTrue(touchesAny(change('task'), 'folders'))
    assert.isTrue(touchesAny(change('folder'), 'folders'))
  })

  it('touches nothing a client shows for a kind it doesn’t know, nor any place twice', () => {
    assert.deepStrictEqual(touches(change('something_new')), [])
    for (const kind of ['card', 'task', 'project', 'setting', 'canvas', 'automation', 'attention_request', 'connection']) {
      const seen = touches(change(kind)).map((one) => JSON.stringify(one))
      assert.strictEqual(new Set(seen).size, seen.length, kind)
    }
  })
})

describe('FeedObjects', () => {
  it('passes over an object of a kind the client doesn’t know, and keeps the rest', () => {
    const decoded = Schema.decodeUnknownSync(FeedObjects)([
      { kind: 'gone', of: 'card', id: 'tsk_1', at: 3 },
      { kind: 'member', id: 'mbr_1', at: 3 },
      { kind: 'gone', of: 'member', id: 'mbr_2', at: 4 },
    ])
    assert.deepStrictEqual(decoded, [
      { kind: 'gone', of: 'card', id: 'tsk_1', at: 3 },
      { kind: 'gone', of: 'unknown', id: 'mbr_2', at: 4 },
    ])
  })
})
