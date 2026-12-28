import type { Scenario } from '../src/index'

/** What the person sets for every project, from their window and from their phone: each only its own rows. */
export const settings: ReadonlyArray<Scenario> = [
  {
    name: 'the person’s settings, each set, set again and taken back',
    seed: 'opened',
    steps: [
      { call: 'SetCoAuthor', with: { on: false } },
      { call: 'SetCoAuthor', with: { on: false }, command: 'credit' },
      { call: 'SetCoAuthor', with: { on: false }, command: 'credit' },
      { call: 'SetCoAuthor', with: { on: true }, command: 'credit', refused: true },
      { call: 'SetReviewSeal', with: { on: false }, command: 'credit', refused: true },
      { call: 'SetCoAuthor', with: { on: false }, command: 'credit', as: 'device', refused: true },
      { call: 'SetCoAuthor', with: { on: true }, as: 'device' },
      { call: 'SetReviewSeal', with: { on: false } },
      { call: 'SetReviewSealStyle', with: { style: 'wax' } },
      { call: 'SetReviewSealStyle', with: { style: 'ring' } },
      { do: 'advance', ms: 60_000 },
      { call: 'SetPlansAndReviews', with: { countdown: 60, rounds: 3, roundsOut: 'ask' } },
      { call: 'SetPlansAndReviews', with: { countdown: 25 } },
      { call: 'SetPlansAndReviews', with: {} },
      { call: 'SetPostTeamReviews', with: { on: true } },
      { call: 'SetPostTeamReviews', with: { on: true }, as: 'actor', refused: true },
      { call: 'SetSendMidTurn', with: { to: 'steer' } },
      { call: 'SetShipRoute', with: { route: { far: 'ready', review: false } } },
      { call: 'SetShipRoute', with: { route: { far: 'merge', review: true } }, as: 'device' },
      { call: 'SetShipRoute', with: { route: null } },
      { call: 'SetRunOutside', with: { to: 'safe' } },
    ],
  },
  {
    name: 'what new projects start with',
    seed: 'opened',
    steps: [
      {
        call: 'SetNewProjectDefaults',
        with: { accountStrategy: 'first', end: 'ready', pushCommits: false, postScreenshots: true, moveIssues: true },
      },
      { call: 'SetNewProjectDefaults', with: { rotateAccounts: true, usageLimit: 'wait', afterMergeReview: 'none' } },
      { call: 'SetNewProjectDefaults', with: { rotateAccounts: false } },
      { call: 'SetNewProjectDefaults', with: { resolveConflicts: false, moveIssues: false, end: 'draft' } },
      { call: 'SetNewProjectDefaults', with: { accountStrategy: 'most_room', afterMergeReview: 'major' } },
    ],
  },
  {
    name: 'the person’s instructions, for every project and for one',
    seed: 'opened',
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      { call: 'SetInstructions', with: { body: '  Say it \r\nplainly — “so”, not 🙂.\r ' }, command: 'said' },
      { call: 'SetInstructions', with: { body: '  Say it \r\nplainly — “so”, not 🙂.\r ' }, command: 'said' },
      { call: 'SetInstructions', with: { body: 'Say it \nplainly — “so”, not 🙂.' } },
      { call: 'SetInstructions', with: { projectId: '$listed.projects.0.id', body: 'Run the tests with bun.' }, as: 'device' },
      { call: 'GetInstructions', with: { projectId: '$listed.projects.0.id' } },
      { call: 'SetInstructions', with: { projectId: 'proj_00000000000000000000000000000000', body: 'Nowhere' }, refused: true },
      { call: 'SetInstructions', with: { projectId: '$listed.projects.0.id', body: 'a'.repeat(4_001) }, refused: true },
      { call: 'SetInstructions', with: { body: 'Not theirs to say.' }, as: 'actor', refused: true },
      { call: 'SetInstructions', with: { body: '' } },
      { call: 'GetInstructions' },
    ],
  },
]
