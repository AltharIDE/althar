import { assert, describe, it } from '@effect/vitest'

import {
  afterStep,
  calledOffNote,
  DETAILS_MOST,
  failedNote,
  heldNote,
  keptNote,
  labelOf,
  mergesLeft,
  plainReason,
  resumedNote,
  settledNote,
  stepNote,
  stepWords,
  stillNote,
  TITLE_MOST,
  unwatched,
  waitsWords,
} from '../../../src/connections/errands/errandNotes'

const PR = 'https://github.com/AltharIDE/althar/pull/698'
const RELEASE = 'https://github.com/AltharIDE/althar/releases/tag/v0.9.0'

describe('an errand’s notes at their less common shapes', () => {
  it('labels each address a tracker or host gives, and leaves an address it cannot name alone', () => {
    assert.deepStrictEqual(labelOf('https://github.com/a/b/issues/12')?.label, '#12')
    assert.deepStrictEqual(labelOf('https://github.com/a/b/pull-requests/13')?.label, '#13')
    assert.deepStrictEqual(labelOf('https://gitlab.com/a/b/-/merge_requests/14')?.label, '!14')
    assert.deepStrictEqual(labelOf(RELEASE)?.label, 'v0.9.0')
    assert.deepStrictEqual(labelOf('https://github.com/a/b/releases/tag/v0.9.0%2B1')?.label, 'v0.9.0+1')
    assert.deepStrictEqual(labelOf('https://acme.atlassian.net/browse/DEV-9')?.label, 'DEV-9')
    assert.deepStrictEqual(labelOf('https://linear.app/acme/issue/DEV-10/title')?.label, 'DEV-10')
    // An address whose parts name nothing, and a target that is no address at all.
    assert.isNull(labelOf('https://example.test/a/b'))
    assert.isNull(labelOf('owner/repository'))
    assert.isNull(labelOf('https://'))
  })

  it('says a target without a label by its short last part, and cuts one that is long', () => {
    const short = stepNote('save_linear_resource', 'conn_1:issue:DEV-145', {}, '')
    assert.strictEqual(short.title, 'save linear resource: issue:DEV-145: done')
    const long = stepNote('save_linear_resource', `conn_1:${'x'.repeat(70)}`, {}, '')
    assert.include(long.title, '…')
    const address = stepNote('save_linear_resource', `https://example.test/${'a'.repeat(70)}`, {}, '')
    assert.include(address.title, 'example.test/')
    assert.include(address.title, '…')
  })

  it('reads a host answer that names its error in the body, and one that has no status', () => {
    const refused = (body: unknown) => stepNote('mark_pull_request_draft', PR, {}, JSON.stringify({ status: 422, body })).title
    assert.include(refused({ error: 'Draft is not allowed here' }), 'failed: Draft is not allowed here')
    assert.include(refused({ errors: [] }), 'failed: the host refused it')
    assert.include(refused({ errors: [{ message: 7 }] }), 'failed: the host refused it')
    assert.include(refused({ message: 7 }), 'failed: the host refused it')
    const noStatus = stepNote('mark_pull_request_draft', PR, {}, JSON.stringify({ body: { message: 'No' } }))
    assert.strictEqual(noStatus.title, 'Marked #698 as a draft')
  })

  it('keeps a host answer that is a bare value or no object out of the line, as prose', () => {
    assert.strictEqual(stepNote('merge_pull_request', PR, {}, 'null').title, 'null')
    assert.strictEqual(stepNote('merge_pull_request', PR, {}, '42').title, '42')
    assert.strictEqual(stepNote('merge_pull_request', PR, {}, '{}').title, 'Merged #698')
  })

  it('cuts a long sentence at a word, and a long one with no spaces at the line’s length', () => {
    const words = stepNote('merge_pull_request', PR, {}, `${'the queue waits. '.repeat(40)}`)
    assert.isAtMost(words.title.length, TITLE_MOST + 1)
    assert.isTrue(words.title.endsWith('…'))
    const unbroken = stepNote('open_pull_request', 'AltharIDE/althar:branch', {}, 'A'.repeat(400))
    assert.isAtMost(unbroken.title.length, TITLE_MOST + 1)
    assert.isTrue(unbroken.title.endsWith('…'))
    assert.isDefined(unbroken.details)
  })

  it('links an address that is alone, and a bare host without a name keeps its host', () => {
    const alone = stepNote('open_pull_request', 'AltharIDE/althar:branch', {}, PR)
    assert.strictEqual(alone.title, '#698')
    assert.deepStrictEqual(alone.links, [{ label: '#698', url: PR }])
    const host = stepNote('open_pull_request', 'AltharIDE/althar:branch', {}, `Opened ${PR}`)
    assert.strictEqual(host.title, 'Opened #698')
    const plain = stepNote('open_pull_request', 'AltharIDE/althar:branch', {}, 'Opened https://example.test/a/b.')
    assert.strictEqual(plain.title, 'Opened b.')
    assert.deepStrictEqual(plain.links, [{ label: 'b', url: 'https://example.test/a/b' }])
  })

  it('a failed step keeps what the person should read, and folds what was said to the agent', () => {
    const toAgent = failedNote(
      'merge_pull_request',
      PR,
      {},
      'Call merge_pull_request again. The person’s word is needed. It waits for the person’s fresh word.',
      false,
    )
    assert.strictEqual(toAgent.title, 'Couldn’t do this: merged #698 — failed: your word is needed.')
    assert.include(toAgent.details ?? '', 'merge_pull_request')
    const plain = failedNote('merge_pull_request', PR, {}, 'The branch has conflicts.', false)
    assert.strictEqual(plain.title, 'Couldn’t do this: merged #698 — failed: The branch has conflicts.')
    const long = failedNote('merge_pull_request', PR, {}, 'x '.repeat(300), true)
    assert.isAtMost(long.title.length, TITLE_MOST + 1)
    assert.include(long.title, '…')
  })

  it('says each known tool’s step in the person’s words, from its target or its arguments', () => {
    const step = (tool: string, target = PR, request: Record<string, unknown> = {}, says?: string) => ({
      tool,
      target,
      request,
      says,
      waits: [],
    })
    assert.strictEqual(stepWords(step('merge_pull_request', 'AltharIDE/althar:branch')), 'Merge the pull request')
    assert.strictEqual(stepWords(step('merge_pull_request')), 'Merge #698')
    assert.strictEqual(stepWords(step('push_tag', 'v0.9.0')), 'Tag v0.9.0')
    assert.strictEqual(stepWords(step('push_tag', 'branch', { tag: 'v1.0.0' })), 'Tag v1.0.0')
    assert.strictEqual(stepWords(step('push_tag', 'branch')), 'Push the tag')
    assert.strictEqual(stepWords(step('publish_release', RELEASE)), 'Publish the v0.9.0 release')
    assert.strictEqual(stepWords(step('publish_release', 'v0.9.0')), 'Publish the v0.9.0 release')
    assert.strictEqual(stepWords(step('publish_release', 'branch')), 'Publish the release')
    assert.strictEqual(stepWords(step('approve_release_run', 'v0.9.0')), 'Approve the v0.9.0 release run')
    assert.strictEqual(stepWords(step('approve_release_run', 'branch')), 'Approve the release run')
    assert.strictEqual(stepWords(step('mcp__github__create_issue', 'owner/repo')), 'Create issue')
    assert.strictEqual(stepWords(step('save_linear_resource', 'conn:thing', {}, '  keep it  ')), 'Keep it')
  })

  it('says what a step waits for, by its own words, each known kind, or the kind made plain', () => {
    const waits = (kind: string, says?: string) => waitsWords({ tool: 'merge_pull_request', target: PR, waits: [{ kind, says }] })
    assert.strictEqual(waits('task_pull_request'), 'once its pull request is ready')
    assert.strictEqual(waits('review_settled'), 'once its review is settled')
    assert.strictEqual(waits('lead_done'), 'once its lead finishes')
    assert.strictEqual(waits('post_merge'), 'once the checks after the merge pass')
    assert.strictEqual(waits('run'), 'once its run asks for approval')
    assert.strictEqual(waits('draft'), 'once its draft is ready')
    assert.strictEqual(waits('checks_pass'), 'once its checks pass')
    assert.strictEqual(waits('approved'), 'once it’s approved')
    assert.strictEqual(waits('merge_queue'), 'once its turn to merge comes')
    assert.strictEqual(waits('merged'), 'once it’s merged')
    assert.strictEqual(waits('opened'), 'once it’s open')
    assert.strictEqual(waits('published'), 'once it’s published')
    assert.strictEqual(waits('something_new'), 'once something new')
    assert.strictEqual(waits('anything', 'once the host answers'), 'once the host answers')
    assert.strictEqual(waitsWords({ tool: 'merge_pull_request', target: PR, waits: [] }), '')
    assert.strictEqual(
      waitsWords({ tool: 'merge_pull_request', target: PR, waits: [{ kind: 'merged' }, { kind: 'merged' }] }),
      'once it’s merged',
    )
  })

  it('lists only an errand that is merges, naming each by its label, task or words', () => {
    const step = (target: string, says?: string) => ({
      step: { tool: 'merge_pull_request', target, says, waits: [] },
      done: false,
      task: null,
    })
    assert.isNull(mergesLeft([]))
    assert.isNull(mergesLeft([{ step: { tool: 'push_tag', target: 'v1', waits: [] }, done: false, task: null }]))
    const left = mergesLeft([
      { ...step(PR), task: { id: 'task_1', title: 'The retry' } },
      { ...step('AltharIDE/althar:branch'), task: { id: 'task_2', title: 'The other' } },
      { ...step('AltharIDE/althar:branch', 'merge it'), task: null },
      { ...step(PR), done: true, task: null },
    ])
    assert.deepStrictEqual(left, [
      { label: '#698', url: PR, task: 'task_1', once: '' },
      { label: 'The other', url: null, task: 'task_2', once: '' },
      { label: 'it', url: null, task: null, once: '' },
    ])
  })

  it('keeps, holds and calls off an errand in one line, and says what happens after its step', () => {
    const first = { tool: 'merge_pull_request', target: PR, says: 'Merge the retry', waits: [{ kind: 'checks_pass' }] }
    const second = { tool: 'push_tag', target: 'v1.0.0', waits: [] }
    const third = { tool: 'publish_release', target: 'v1.0.0', waits: [] }
    const fourth = { tool: 'approve_release_run', target: 'v1.0.0', waits: [] }
    const kept = keptNote('  do it  ', [first, second, third, fourth])
    assert.include(
      kept.title,
      'Kept your errand: merge the retry once its checks pass, then tag v1.0.0, then publish the v1.0.0 release, then 1 more step',
    )
    assert.include(kept.details ?? '', 'You said: “do it”')
    assert.strictEqual(keptNote('anything', []).title, 'Kept your errand')
    const after = afterStep({ title: 'Merged #698', links: [{ label: '#698', url: PR }] }, second)
    assert.strictEqual(after.title, 'Merged #698. Next: tag v1.0.0')
    assert.strictEqual(afterStep({ title: 'Merged #698.', links: [] }, undefined).title, 'Merged #698. Errand done')
    const held = heldNote([first], 'A new objection needs the person’s word again.', undefined, 'Errand paused')
    assert.strictEqual(held.title, 'Errand paused: merge the retry — there was a new objection. Say go ahead to continue.')
    const calledOff = calledOffNote([first], 'Stopped.', false)
    assert.strictEqual(calledOff.title, 'Errand called off: merge the retry — stopped')
    assert.strictEqual(calledOffNote([first], null, true).title, 'Errand called off: merge the retry')
  })

  it('says a held errand that settled by itself, and one whose next step was never watched', () => {
    const done = [{ said: '#698 is merged', links: [{ label: '#698', url: PR }] }]
    assert.strictEqual(settledNote(done).title, 'Errand done: #698 is merged')
    assert.deepStrictEqual(settledNote(done).links, [{ label: '#698', url: PR }])
    const left = {
      steps: [{ tool: 'push_tag', target: 'v1.0.0', waits: [] }],
      happened: { said: 'v1.0.0 is tagged', links: [] },
    }
    assert.strictEqual(
      settledNote(done, left).title,
      'Errand closed: #698 is merged; v1.0.0 is tagged, which Althar couldn’t watch for. Ask again to tag v1.0.0.',
    )
    assert.strictEqual(
      settledNote([{ said: '#698 is merged already', links: [] }], { ...left, happened: { said: '#698 is merged', links: [] } }).title,
      'Errand closed: #698 is merged already, which Althar couldn’t watch for. Ask again to tag v1.0.0.',
    )
    const next = { tool: 'merge_pull_request', target: PR, says: 'Merge the retry', waits: [{ kind: 'checks_pass' }] }
    assert.strictEqual(resumedNote([next]).title, 'Errand resumed: merge the retry once its checks pass')
    assert.strictEqual(stillNote(true, null, [next]).title, 'Errand still on hold: merge the retry. Say go ahead to continue.')
    assert.strictEqual(stillNote(false, null, []).title, 'Errand still waits')
    const still = stillNote(false, null, [next])
    assert.strictEqual(still.title, 'Errand still waits to merge the retry once its checks pass')
  })

  it('says an unwatched wait in words, and one it cannot name at all', () => {
    assert.isUndefined(unwatched([{ tool: 'push_tag', target: 'v1', waits: [] }], []))
    assert.deepStrictEqual(unwatched([{ tool: 'push_tag', target: 'v1', waits: [{ kind: 'checks_pass' }] }], []), {
      why: 'Althar can’t tell when its checks pass',
      can: 'Ask for it again to keep it another way.',
    })
    assert.deepStrictEqual(unwatched([{ tool: 'push_tag', target: 'v1', waits: [{ kind: 'odd_wait' }] }], []), {
      why: 'Althar can’t tell what it waits for',
      can: 'Ask for it again to keep it another way.',
    })
  })

  it('says a review’s verdict in words, and a tool with no phrase as a failure', () => {
    const answer = JSON.stringify({ status: 200, body: {} })
    const review = (request: Record<string, unknown>) => stepNote('post_review', PR, request, answer).title
    assert.strictEqual(review({ verdict: 'APPROVE' }), 'Approved #698')
    assert.strictEqual(review({ verdict: 'REQUEST_CHANGES' }), 'Asked for changes on #698')
    assert.strictEqual(review({ verdict: 'COMMENT' }), 'Posted a review on #698')
    assert.strictEqual(review({}), 'Posted a review on #698')
    assert.strictEqual(review({ verdict: 7 }), 'Posted a review on #698')
    const refused = stepNote('save_linear_resource', 'conn:issue:DEV-1', {}, JSON.stringify({ status: 422, body: {} }))
    assert.strictEqual(refused.title, 'save linear resource: issue:DEV-1 — failed: the host refused it (HTTP 422)')
  })

  it('says an uncertain failure with no readable reason, and one the person can read', () => {
    assert.strictEqual(
      failedNote('merge_pull_request', PR, {}, 'Call merge_pull_request again.', true).title,
      'Not sure this went through: merged #698 — it is not known whether it happened',
    )
    assert.strictEqual(
      failedNote('merge_pull_request', PR, {}, 'Call merge_pull_request again.', false).title,
      'Couldn’t do this: merged #698 — failed: it did not go through',
    )
  })

  it('links the same address once, and shortens an address whose last part is too long to be a name', () => {
    const twice = stepNote('open_pull_request', 'AltharIDE/althar:branch', {}, `Opened ${PR} and ${PR}`)
    assert.strictEqual(twice.title, 'Opened #698 and #698')
    assert.lengthOf(twice.links, 1)
    const longPart = stepNote('open_pull_request', 'AltharIDE/althar:branch', {}, `Opened https://example.test/${'a'.repeat(50)}`)
    assert.include(longPart.title, 'example.test/')
    assert.deepStrictEqual(longPart.links, [{ label: `example.test/${'a'.repeat(27)}`, url: `https://example.test/${'a'.repeat(50)}` }])
  })

  it('names a tool without a phrase by an address it knows, and cuts a held errand that has no room', () => {
    assert.strictEqual(stepWords({ tool: 'save_linear_resource', target: PR, waits: [] }), 'Save linear resource #698')
    const held = heldNote(
      [{ tool: 'merge_pull_request', target: PR, says: 'Merge the retry and its long list of things', waits: [] }],
      'The branch has conflicts with main, and the person must choose what to keep. '.repeat(3),
      undefined,
      'Errand on hold',
    )
    assert.isAtMost(held.title.length, TITLE_MOST + 1)
    assert.include(held.title, '…')
    assert.isDefined(held.details)
    assert.include(held.details ?? '', 'The branch has conflicts with main')
  })

  it('says a still-waiting errand cut short, with its whole line folded', () => {
    const long = stillNote(false, null, [
      { tool: 'merge_pull_request', target: PR, says: 'Merge the retry '.repeat(20), waits: [{ kind: 'checks_pass' }] },
    ])
    assert.isAtMost(long.title.length, TITLE_MOST + 1)
    assert.include(long.title, '…')
    assert.isDefined(long.details)
    const one = settledNote([
      { said: '#698 is merged', links: [{ label: '#698', url: PR }] },
      { said: '#698 is merged again', links: [{ label: '#698', url: PR }] },
    ])
    assert.deepStrictEqual(one.links, [{ label: '#698', url: PR }])
  })

  it('cuts a long errand with no reason, and one with no steps but a long reason, keeping both whole under Details', () => {
    const many = resumedNote([
      { tool: 'merge_pull_request', target: PR, says: 'Merge the retry that waited a long while for its checks', waits: [] },
      { tool: 'push_tag', target: 'v1.0.0', says: 'Tag the release after the merge landed', waits: [] },
      { tool: 'publish_release', target: 'v1.0.0', says: 'Publish it where everyone can see the notes', waits: [] },
      { tool: 'approve_release_run', target: 'v1.0.0', says: 'Approve the run that makes the download', waits: [] },
    ])
    assert.isAtMost(many.title.length, TITLE_MOST + 1)
    const noSteps = heldNote([], 'A reason long enough to be cut on its own, said again and again. '.repeat(4))
    assert.isAtMost(noSteps.title.length, TITLE_MOST + 1)
    assert.include(noSteps.title, '…')
    assert.isDefined(noSteps.details)
    assert.include(noSteps.details ?? '', 'A reason long enough')
  })

  it('keeps a reason in the person’s words, and drops what was written to the agent', () => {
    assert.strictEqual(plainReason('Call merge_pull_request. The branch has conflicts.'), 'the branch has conflicts')
    assert.strictEqual(plainReason('The person’s word is needed. Say it again.'), 'your word is needed')
    assert.strictEqual(plainReason('A new objection needs the person’s word again.'), 'there was a new objection')
    assert.strictEqual(plainReason(null), '')
    assert.isBelow(stepNote('publish_release', 'v1', {}, 'x'.repeat(DETAILS_MOST + 100)).details!.length, DETAILS_MOST + 80)
  })
})
