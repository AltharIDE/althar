import type { Scenario } from '../src/index'
import { atWork, commits, folders, models, ran, reached, started } from './pushes'
import { goesBy, type Step, works } from './turns'

const refused = { refused: true } as const
const does = (tool: string, input: Readonly<Record<string, unknown>> = {}, more: { readonly refused?: true } = {}) =>
  ({ call: tool, input, ...more }) as const
const readsTurn = { call: 'read_turn' } as const
const message = '$read_turn.messages.0'
const says = (body: string, during?: true): Step => ({
  call: 'Send',
  with: { threadId: '$task.threadId', body, disposition: 'after_current' },
  ...(during === undefined ? {} : { during }),
})
const tags = (...args: ReadonlyArray<string>) => ({ git: ['tag', ...args], at: '$worktrees/api/retry-checkout/api' })
/** Its session begins with a turn of its own. */
const opening = [{ say: 'I have read it.' }] as const
const starts: Step = { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } }
/** Its turn has begun, and asks the person: it waits for their answer. */
const asks = (tag: string): ReadonlyArray<Step> => [
  { do: 'advance', ms: 5_000, during: true },
  { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown', until: `git push origin refs/tags/${tag}`, during: true },
]
const answers = (decision: 'allow' | 'reject') =>
  ({ call: 'Answer', with: { attentionId: '$shown.attention.0.id', decision }, during: true }) as const

/** What a lead sends to the code host itself: its commits, to its pull request, and its tags. */
export const leadPushes: ReadonlyArray<Scenario> = [
  {
    name: 'a lead that pushes what it committed to its pull request: what the person’s turns made waits for Ship, and once merged there is nothing to push to',
    seed: 'fresh',
    folders,
    turns: {
      lead: [
        opening,
        [{ say: 'It is ready.' }],
        [
          does('push_to_pull_request', {}, refused),
          { commit: 'b.txt', message: 'two' },
          { leaves: 'c.txt' },
          does('push_to_pull_request', { pull_request: 'web#3' }, refused),
          does('push_to_pull_request'),
          { say: 'It is up, or yours to push.' },
        ],
        [does('push_to_pull_request', {}, refused), { say: 'It merged.' }],
      ],
    },
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: ran },
      starts,
      says('How does it stand?'),
      goesBy,
      { call: 'OpenChange', with: { taskId: '$task.id' } },
      says('And now?'),
      goesBy,
      goesBy,
      { host: [{ act: 'merge', number: 1 }] },
      says('Push the rest.'),
      goesBy,
    ],
  },
  {
    name: 'a lead that commits what a reviewer asked for, in a project where the person pushes: they are asked, once',
    seed: 'fresh',
    folders,
    turns: {
      lead: [
        opening,
        [
          { commit: 'b.txt', message: 'Say it tries again' },
          does('push_to_pull_request'),
          does('push_to_pull_request'),
          { say: 'It is yours to push.' },
        ],
      ],
    },
    steps: [
      ...atWork,
      { call: 'SetProjectRules', with: { projectId: '$project.id', expectedRevision: 2, resolveConflicts: false, pushCommits: false } },
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: ran },
      starts,
      goesBy,
      { call: 'OpenChange', with: { taskId: '$task.id' } },
      { host: [{ act: 'comment', number: 1, author: 'mara', body: 'Say it tries again.' }] },
      ...Array.from({ length: 4 }, () => goesBy),
    ],
  },
  {
    name: 'a lead that pushes its fix for the checks that failed on its pull request, where its commits go up by themselves',
    seed: 'fresh',
    // The feed up to its push: a card is never said again for when it moves next alone (`turnsAt`), and whether the last of the
    // step it pushes in is said before its turn ends or after is a matter of time.
    compared: ['answers ›', 'agents ›', 'database ›', 'disk ›', ...Array.from({ length: 18 }, (_, step) => `feed › ${step} `)],
    folders,
    turns: {
      lead: [
        opening,
        [
          { commit: 'b.txt', message: 'Fix the checks' },
          does('push_to_pull_request'),
          does('push_to_pull_request', {}, refused),
          { say: 'Fixed.' },
        ],
      ],
    },
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: ran },
      starts,
      goesBy,
      { call: 'OpenChange', with: { taskId: '$task.id' } },
      { host: [{ act: 'checks', number: 1, checks: [{ name: 'verify', state: 'failed' }] }] },
      ...Array.from({ length: 4 }, () => goesBy),
    ],
  },
  {
    name: 'a lead that pushes a tag it made on the person’s word, and has Althar make one on the host where it made none',
    seed: 'fresh',
    folders,
    turns: {
      lead: [
        [does('push_to_pull_request', {}, refused), { say: 'There is no pull request yet.' }],
        [
          readsTurn,
          does('push_tag', { message }, refused),
          does('push_tag', { tag: 'v0.1.0', message, move: 'yes' }, refused),
          does('push_tag', { tag: '--mirror', message }, refused),
          does('push_tag', { tag: 'v0.1.0', message: 'input_none' }, refused),
          does('push_tag', { tag: 'v0.1.0', message }),
          does('push_tag', { tag: 'v0.1.0', message }),
          does('push_tag', { tag: 'refs/tags/v0.2.0', repository: 'api', message }),
          does('push_tag', { tag: 'v0.3.0', message }),
          { say: 'Tagged.' },
        ],
        [readsTurn, does('push_tag', { tag: 'v0.1.0', message }, refused), { say: 'It stays where it is.' }],
      ],
    },
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one'), tags('v0.1.0'), tags('-a', 'v0.2.0', '-m', 'Two')] },
      models,
      starts,
      says('Tag it 0.1.0.'),
      goesBy,
      { byHand: [tags('-f', 'v0.1.0', 'HEAD~1')] },
      says('Push it again.'),
      goesBy,
    ],
  },
  {
    name: 'a lead that pushes a tag of its own accord: at once where the project allows everything, else as the person allows it on a card, or not',
    seed: 'fresh',
    folders,
    turns: {
      lead: [
        opening,
        [
          does('push_tag', { tag: 'v0.1.0' }, refused),
          does('push_tag', { tag: '-v' }, refused),
          does('push_tag', { tag: 'v0.1.0', repository: 'web' }, refused),
          does('push_tag', { tag: 3 }, refused),
          { say: 'There is none.' },
        ],
        [does('push_tag', { tag: 'v0.1.0' }), { say: 'It is up.' }],
        [does('push_tag', { tag: 'v0.1.1' }), { say: 'It is up.' }],
        [does('push_tag', { tag: 'v0.2.0' }), { say: 'It is not.' }],
      ],
    },
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      starts,
      says('Tag it.'),
      goesBy,
      { byHand: [tags('v0.1.0'), tags('v0.1.1'), tags('v0.2.0')] },
      says('And now?'),
      goesBy,
      {
        call: 'SetProjectRules',
        with: { projectId: '$project.id', expectedRevision: 2, resolveConflicts: false, permissions: 'ask', allowEverything: false },
      },
      says('And the one after?', true),
      ...asks('v0.1.1'),
      answers('allow'),
      works,
      goesBy,
      says('And the next?', true),
      ...asks('v0.2.0'),
      answers('reject'),
      works,
      goesBy,
    ],
  },
  {
    name: 'a lead whose tag went up, which its thread couldn’t be told: the lead is told it went',
    seed: 'fresh',
    folders,
    turns: { lead: [opening, [does('push_tag', { tag: 'v0.1.0' }), { say: 'It is up.' }]] },
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one'), tags('v0.1.0')] },
      models,
      starts,
      { beside: [{ refuses: 'INSERT', of: 'thread_items', when: `NEW.content LIKE '%Pushed tag v0.1.0%'` }] },
      says('Tag it.'),
      goesBy,
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
    ],
  },
]
