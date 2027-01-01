import type { Scenario } from '../src/index'
import { atWork, commits, folders, models, ran, reached, started } from './pushes'
import type { Step } from './turns'

const worktree = '$worktrees/api/retry-checkout/api'
const its = { taskId: '$task.id' }
const looks: ReadonlyArray<Step> = [
  { do: 'advance', ms: 60_000 },
  { call: 'RefreshTask', with: its },
  { call: 'GetThread', with: { threadId: '$task.threadId' } },
]
const shown = (kind: string): Step => ({
  beside: [{ refuses: 'INSERT', of: 'thread_items', when: `NEW.kind = 'arrival' AND NEW.content LIKE '%"kind":"${kind}"%'` }],
})
const takes = (of: string): Step => ({ beside: [{ takes: of }] })

const opened: ReadonlyArray<Step> = [
  ...atWork,
  { byHand: [...started, reached, ...commits('a.txt', 'one')] },
  models,
  { beside: ran },
  { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } },
  { do: 'advance', ms: 60_000 },
  { call: 'OpenChange', with: its },
]
/** Its lead's turns: begun, then once more where it is `told` something. */
const turns = (told: boolean) => ({ lead: [[{ say: 'I have read it.' }], ...(told ? [[{ say: 'I see.' }]] : [])] }) as const
/** What is kept of it, whichever look kept it. */
const compared = ['answers', 'database › thread_items ', 'database › user_inputs ']

/** What is heard of a pull request, each but for one write, and heard again by the next look. */
export const cutHeard: ReadonlyArray<Scenario> = [
  ...(
    [
      ['review', { act: 'review', number: 1, author: 'ada', verdict: 'changes_requested', body: 'It rounds twice.' }],
      ['comment', { act: 'comment', number: 1, author: 'lee', body: 'Why up?' }],
      ['checks', { act: 'checks', number: 1, checks: [{ name: 'verify', state: 'passed' }] }],
      ['merged', { act: 'merge', number: 1 }],
    ] as const
  ).map(([kind, act]): Scenario => ({
    name: `a pull request’s ${kind} that couldn’t be shown as it was heard: the next look shows it, once`,
    seed: 'fresh',
    folders,
    compared,
    turns: turns(kind === 'review' || kind === 'comment'),
    steps: [...opened, shown(kind), { host: [act] }, ...looks, takes('thread_items'), ...looks, ...looks],
  })),
  {
    name: 'a merge shown as it was heard, and then not kept: it is shown once',
    seed: 'fresh',
    folders,
    compared,
    turns: turns(false),
    steps: [
      ...opened,
      { beside: [{ refuses: 'UPDATE', of: 'external_links', when: `NEW.state = 'merged'` }] },
      { host: [{ act: 'merge', number: 1 }] },
      ...looks,
      takes('external_links'),
      ...looks,
    ],
  },
  {
    name: 'what someone else pushed to a pull request, whose lead couldn’t be told of it: the next look tells it, once',
    seed: 'fresh',
    folders,
    compared,
    turns: turns(true),
    steps: [
      ...opened,
      { byHand: commits('b.txt', 'theirs') },
      { commitAt: worktree, keep: 'theirs' },
      {
        byHand: [
          { git: ['push', '-q', '$made.kestrel', 'HEAD:althar/retry-checkout'], at: worktree },
          { git: ['reset', '-q', '--hard', 'HEAD~1'], at: worktree },
        ],
      },
      { beside: [{ refuses: 'INSERT', of: 'user_inputs' }] },
      { host: [{ act: 'push', number: 1, head: '$theirs' }] },
      ...looks,
      takes('user_inputs'),
      ...looks,
      ...looks,
    ],
  },
]
