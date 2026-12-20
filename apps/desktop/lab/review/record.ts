/*
 * What the task's record holds that the change's code doesn't: what the
 * person asked, the plan, what the lead and the person said along the way,
 * what the review found and the commits that answered it. An explanation
 * cites these by id; anything it says that none of them says, it reads from
 * the code and says so.
 */

export type SourceKind = 'brief' | 'plan' | 'said' | 'review' | 'commit' | 'rules'

export interface Source {
  readonly id: string
  readonly kind: SourceKind
  /** What it is, in a few words: "Plan, step 2", "The lead, 14:20". */
  readonly label: string
  /** What it says, as it was said. */
  readonly quote: string
}

export const SOURCES: Readonly<Record<string, Source>> = {
  brief: {
    id: 'brief',
    kind: 'brief',
    label: 'What you asked',
    quote:
      'Checks stop showing up once I have more than 25 or so tasks open. I think GitHub is rate-limiting us. Can we read them in one go instead of per task?',
  },
  plan1: {
    id: 'plan1',
    kind: 'plan',
    label: 'Plan, step 1',
    quote: 'Each host adapter reads many pull requests’ checks in one call (`checksOf`), saying how many it can take (`checksPerCall`).',
  },
  plan2: {
    id: 'plan2',
    kind: 'plan',
    label: 'Plan, step 2',
    quote:
      'One loop per connected host reads every open pull request’s checks, keeps them on the link, and owes a follow-up when they go red.',
  },
  plan3: {
    id: 'plan3',
    kind: 'plan',
    label: 'Plan, step 3',
    quote: 'Take out the per-task poll and the Live listener that woke the lead.',
  },
  plan4: { id: 'plan4', kind: 'plan', label: 'Plan, step 4', quote: 'The Outputs card says when checks were last read.' },
  limit: {
    id: 'limit',
    kind: 'said',
    label: 'The lead, 14:02',
    quote:
      'It’s GitHub’s secondary limit: 30 open pull requests polled once a minute is 1,800 calls an hour from your token, on top of the leads’ own `gh` calls. One GraphQL query can read 50 heads, so a round is one call for most projects.',
  },
  every: {
    id: 'every',
    kind: 'said',
    label: 'The lead, 14:20',
    quote:
      'I kept 45 seconds rather than a minute: a round is one call now, so it costs less than before, and a failure reaches the lead sooner on average.',
  },
  webhooks: { id: 'webhooks', kind: 'said', label: 'You, 14:31', quote: 'Why not webhooks?' },
  webhooksAnswer: {
    id: 'webhooksAnswer',
    kind: 'said',
    label: 'The lead, 14:32',
    quote:
      'A host can’t reach this computer. Webhooks would need the relay to carry hosts’ events; I’ve written that down in the decision record.',
  },
  bitbucket: {
    id: 'bitbucket',
    kind: 'said',
    label: 'The lead, 15:05',
    quote:
      'Bitbucket has no way to read several commits’ statuses at once, so it stays at one call a pull request. I slowed its loop to 90 seconds so 30 pull requests stay under its 1,000 calls an hour.',
  },
  twice: {
    id: 'twice',
    kind: 'review',
    label: 'Review, finding 1 (fixed)',
    quote:
      'A head that fails, is run again and fails the same way wakes the lead twice: the follow-up was keyed by the head alone, and the round in between heard it running.',
  },
  twiceFix: {
    id: 'twiceFix',
    kind: 'commit',
    label: 'Commit 9c41e0a',
    quote: 'Key a checks follow-up by its head and failing checks; count a fail after running as the same one.',
  },
  scan: {
    id: 'scan',
    kind: 'review',
    label: 'Review, finding 2 (fixed)',
    quote: '`openHeads` reads every link on the connection, merged ones too: on althar that is 4,100 rows each round, to find 28.',
  },
  scanFix: {
    id: 'scanFix',
    kind: 'commit',
    label: 'Commit 3b07d12',
    quote: 'Index open links by connection, so a round reads only those.',
  },
  optional: {
    id: 'optional',
    kind: 'rules',
    label: 'AGENTS.md',
    quote: 'A field a call’s answer gains is optional, since a newer client reads an older workspace that doesn’t send it.',
  },
  afterRestart: {
    id: 'afterRestart',
    kind: 'rules',
    label: 'Runtime principles',
    quote:
      'Given afterRestart, only what a restart doesn’t carry on already and what is safe twice: a message it sends is keyed by what it follows.',
  },
  listeners: {
    id: 'listeners',
    kind: 'rules',
    label: 'AGENTS.md',
    quote: 'A follow-up to a change is a reaction on FollowUps, never a subscriber to Live. A new listener on Live raises a measure.',
  },
}

/** The task's conversation, as the window shows it behind the change. */
export const CONVERSATION: ReadonlyArray<{ readonly who: 'you' | 'lead'; readonly text: string; readonly ago: number }> = [
  { who: 'you', text: SOURCES.brief!.quote, ago: 26 * 60 },
  { who: 'lead', text: SOURCES.limit!.quote, ago: 26 * 60 - 18 },
  { who: 'lead', text: SOURCES.every!.quote, ago: 26 * 60 - 36 },
  { who: 'you', text: SOURCES.webhooks!.quote, ago: 26 * 60 - 47 },
  { who: 'lead', text: SOURCES.webhooksAnswer!.quote, ago: 26 * 60 - 48 },
  { who: 'lead', text: SOURCES.bitbucket!.quote, ago: 25 * 60 - 1 },
  {
    who: 'lead',
    text: 'Done, and the review’s two findings are fixed. Checks are read once per host now: one GraphQL call a round for althar’s 28 open pull requests, where it was 28 a minute. A failure wakes the lead once, through a follow-up rather than Live, and the Outputs card says when checks were last read. 25 files; the core is `checksWatcher.ts`.',
    ago: 3 * 60,
  },
]
