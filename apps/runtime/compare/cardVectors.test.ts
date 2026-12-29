import { join } from 'node:path'

import { HOSTED, newPullRequestLink } from '../../../packages/connectors/src'
import { vectors } from '@althar/testing/vectors'
import { describe, it } from '@effect/vitest'

import { mergeNeedsOf } from '../../../packages/runtime/src/connections/codeHosts/mergeNeeds'
import { knownWait, plainReason, stepWords, waitsWords } from '../../../packages/runtime/src/connections/errands/errandNotes'
import { carriesMerge, errandCardLines, notMergedWords } from '../../../packages/runtime/src/connections/errands/errandWords'

/*
 * What a task's card says in words and lists of its errands and its pull request, held where the Rust works it out itself
 * (`apps/runtime/crates/read/src/standing/vectors.rs`): `ALTHAR_WRITE_VECTORS=1` writes them.
 */

const at = (name: string) => join(import.meta.dirname, '../crates/read/tests/vectors', `${name}.json`)

/** The nth of a list, round and round: each case takes its own step through every list, so they meet in many ways. */
const nth = <A>(from: ReadonlyArray<A>, index: number): A => from[index % from.length] as A

const URL = 'https://github.com/acme/app/pull/773'
const REASONS = [
  null,
  '',
  'The person said to wait. It waits for the person’s word.',
  'Call merge_pull_request. The branch has conflicts.',
  'A new objection needs the person’s word again.',
  `Held with merge_pull_request: the person's word on ${URL}, then (acme/app main) at 1a2b3c4d5e.`,
  'PR #773 has a red check, and #7731 too. PR #773',
  'Waiting on src/app.ts main; ,: twice… and Ünïcode “quotes” 😀 that go on for longer than a card’s line can hold',
  '#773',
  '...',
  'v1.2.3 isn’t out! Say it again?',
]
const TOOLS = ['merge_pull_request', 'push_tag', 'approve_release_run', 'publish_release', 'mcp__acme__do_a_thing', 'comment_on_issue']
const TARGETS = [
  URL,
  `${URL}/`,
  'https://GitHub.com/acme/app/pull/9 thread 4',
  'task:add-retry',
  'https://gitlab.com/a/b/-/merge_requests/12',
  'https://linear.app/acme/issue/DEV-145/a%20title',
  'acme/app v0.9.0',
  'acme/app',
  '',
]
const STANDS = [
  undefined,
  'merge',
  'auto',
  'enqueue',
  'update',
  'red',
  'conflict',
  'stuck',
  'settle',
  'behind',
  'ahead',
  'queued',
  'checks',
  'automerge',
  'merging',
  'empty',
  'wait',
]
const WAITS = [
  'task_pull_request',
  'review_settled',
  'lead_done',
  'post_merge',
  'run',
  'draft',
  'Checks-passed',
  'approval',
  'merge queue',
  'merged',
  'open',
  'release_published',
  'some_other kind',
  '',
]
const SAYS = [
  undefined,
  null,
  '',
  'Tag the release.',
  'when the notes are written',
  'PR is up',
  'publish  it to\nthe store, with everything that goes along with it and more.',
]

const check = (name: string, state: string) => ({ name, state, url: null })
const CHECKS = [
  null,
  { outcome: 'none', passed: 0, failed: 0, running: 0, total: 0, failing: [], list: [] },
  { outcome: 'passed', passed: 2, failed: 0, running: 0, total: 2, failing: [], list: [check('lint', 'passed'), check('test', 'skipped')] },
  {
    outcome: 'failed',
    passed: 1,
    failed: 2,
    running: 1,
    total: 5,
    failing: ['test', 'e2e'],
    list: [check('lint', 'passed'), check('test', 'passed'), check('test', 'failed'), check('e2e', 'cancelled'), check('build', 'running')],
  },
  { outcome: 'running', passed: 1, failed: 0, running: 1, total: 2, failing: [], list: [check('lint', 'queued'), check('test', 'passed')] },
]

const change = (index: number) => ({
  url: nth([URL, URL, `${URL}//`, 'https://github.com/acme/app/pull/9'], index),
  short: nth(['#773', 'PR', '!773'], index),
  state: nth(['open', 'open', 'open', 'merged', 'closed'], index),
  draft: index % 7 === 0,
  checks: nth(CHECKS, index),
  conflicts: nth([true, false, null], index),
  queued: index % 5 === 0,
  autoMerge: index % 6 === 0,
  localHead: nth(['abc', null], index),
  unpushed: nth([0, 1, 3], index),
  diverged: nth([null, null, null, { kind: 'rewritten', local: 1, onPullRequest: 2 }], index),
  ...(index % 4 === 0 ? {} : { pushing: nth([{ held: null }, { held: 'It was refused.' }, { held: 'Held for Ship', ship: true }], index) }),
})

const errand = (index: number) => ({
  tool: nth(TOOLS, index % 3 === 0 ? 0 : index),
  target: nth(TARGETS, index),
  paused: index % 4 === 0,
  reason: nth(REASONS, index),
  stands: nth(STANDS, index),
  why: nth(REASONS, index + 3),
  due: nth([undefined, true, false], index),
  blocked: index % 5 === 0,
  says: nth(SAYS, index),
  request: nth([{}, { tag: 'v1.0.0' }, { tag: ' ' }], index),
  waits: Array.from({ length: index % 4 }, (_, one) => ({
    kind: nth(WAITS, index + one * 5),
    target: nth(TARGETS, index + one),
    ...(nth(SAYS, index + one) == null || one === 1 ? {} : { says: nth(SAYS, index + one) as string }),
  })),
})

describe('what a card says, as the Rust works it out', () => {
  it('of its errands', () => {
    const { vector, kept } = vectors(at('cardErrands'))
    for (let index = 0; index < 200; index += 1) {
      const errands = Array.from({ length: 1 + (index % 3) }, (_, one) => errand(index + one * 11))
      const shown = index % 9 === 0 ? null : change(index + (index % 13))
      const [first] = errands
      if (first === undefined) continue
      const queueShown = index % 8 === 0
      vector(
        `errands ${index}`,
        { errands, change: shown, queueShown },
        {
          lines: errandCardLines(errands, shown as never, { queueShown }),
          carries: carriesMerge(errands, shown as never),
          notMerged: notMergedWords(first, '#773'),
          step: stepWords(first as never),
          // As a card asks it: of the waits there are words for.
          waits: waitsWords({ ...first, waits: first.waits.filter(knownWait) } as never),
        },
      )
    }
    for (const reason of REASONS) if (reason !== null) vector(`reason ${reason}`, reason, plainReason(reason))
    kept()
  })

  it('of what merging its pull request needs', () => {
    const { vector, kept } = vectors(at('mergeNeeds'))
    const needs = [
      { kind: 'approvals', state: 'waiting', have: 1, need: 2, who: ['ana'] },
      { kind: 'other', state: 'unmet', said: 'A deploy' },
      { kind: 'merge_queue', state: 'met' },
      { kind: 'conversations', state: 'unmet', have: 3 },
      { kind: 'up_to_date', state: 'unknown' },
      { kind: 'code_owners', state: 'waiting', who: [] },
    ]
    const required = ['all', null, [], ['test'], ['test', 'deploy', 'lint']]
    for (let index = 0; index < 180; index += 1) {
      const rules = { requiredChecks: nth(required, index), needs: needs.slice(index % 4, (index % 4) + (index % 5)) }
      const seen = change(index)
      vector(`needs ${index}`, { change: seen, rules }, mergeNeedsOf(seen as never, rules as never) ?? null)
    }
    kept()
  })

  it('of where a new pull request is opened', () => {
    const { vector, kept } = vectors(at('newPullPages'))
    const remotes = [
      'git@github.com:acme/app.git',
      'https://github.com/acme/app',
      'https://me:word@GitHub.com:443/acme/app.git',
      'https://bitbucket.org/acme/app',
      'http://GitLab.example.com:8080/a/b/c.git',
      'http://gitlab.example.com:80/a/b.git',
      'ssh://git@gitlab.com:22/a/b c.git',
      'git@codeberg.org:acme/app.git',
      'https://forgejo.example.com/acme/app',
      'git@code.example.com:acme/app.git',
      '/a/folder',
      '',
    ]
    for (const remote of remotes)
      for (const [branch, base] of [
        ['fix/a b', 'main'],
        ['ünï#1?', 'release/1.0'],
      ] as const)
        vector(`${remote} ${branch}`, { remote, branch, base }, newPullRequestLink(remote, branch, base, HOSTED))
    kept()
  })
})
