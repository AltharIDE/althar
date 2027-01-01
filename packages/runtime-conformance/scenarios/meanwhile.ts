import type { Scenario } from '../src/index'
import { reports } from './finishing'
import { coordinator, DOT_PICTURE, goesBy, opened, said, type Step, works, usageTold } from './turns'

const BOOKS = '$listed.projects.1.id'

const rules = (given: Readonly<Record<string, unknown>>): Step => ({ call: 'SetProjectRules', with: { projectId: BOOKS, ...given } })

/** What the project says of the command the coordinator asks to run. */
const asks = (decision: 'ask' | 'never') => ({ pattern: 'touch', decision }) as const

/** A task of the books' with a lead on it, on a repository of its own. */
const under: Step = {
  call: 'StartTask',
  with: {
    projectId: BOOKS,
    title: 'Publish the ledger',
    steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
    repositories: ['ledger'],
  },
  keep: 'task',
  during: true,
}

/** As many tasks drafted by a lead in a turn as it may, each a made copy of no repository's. */
const drafts = (...titles: ReadonlyArray<string>) =>
  titles.map((title) => ({ call: 'draft_task', input: { title, repositories: ['reports'] } }) as const)

const more = (body: string): Step => ({
  call: 'Send',
  with: { threadId: '$task.threadId', body, disposition: 'after_current' },
})

/** What changes between an agent's turns or as one waits, which its next hears of once: the time, the person's words and their rules. */
export const meanwhile: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator told the time in its brief, and again only once it is another day',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'In cents.' }], [{ say: 'Still.' }], [{ say: 'Today too.' }], [{ say: 'As before.' }]] },
    steps: [
      ...opened,
      { do: 'advance', ms: 14 * 60 * 60_000 + 50 * 60_000 },
      said('What are amounts in?'),
      goesBy,
      said('Are they still?'),
      goesBy,
      { do: 'advance', ms: 10 * 60_000 },
      said('And today?'),
      goesBy,
      said('And now?'),
      goesBy,
    ],
  },
  {
    name: 'a coordinator told the person’s instructions in its brief, and again once as they change',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'In cents.' }], [{ say: 'In whole cents.' }], [{ say: 'As before.' }], [{ say: 'Plainly.' }]] },
    steps: [
      { call: 'SetInstructions', with: { body: 'Say it plainly.' } },
      ...opened,
      said('What are amounts in?'),
      goesBy,
      { call: 'SetInstructions', with: { projectId: BOOKS, body: 'Amounts are whole.' } },
      said('And now?'),
      goesBy,
      said('Are you sure?'),
      goesBy,
      { call: 'SetInstructions', with: { body: '' } },
      said('And without?'),
      goesBy,
    ],
  },
  {
    name: 'a coordinator whose first message is /compact, which its brief comes after, and one sent with a picture',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'Shorter.' }], [{ say: 'In cents.' }], [{ say: 'A dot.' }]] },
    steps: [
      ...opened,
      said('/compact'),
      goesBy,
      said('What are amounts in?'),
      goesBy,
      {
        call: 'Send',
        with: { threadId: coordinator, body: '/compact', disposition: 'after_current', images: [{ data: DOT_PICTURE, name: 'dot.png' }] },
      },
      goesBy,
      goesBy,
      goesBy,
    ],
  },
  {
    name: 'what waits for the person’s answer as they change the project’s rules: let through, then refused, without one',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ run: 'touch noted.txt' }, { say: 'Noted.' }],
        [{ run: 'touch noted.txt', refused: true }, { say: 'Not noted.' }],
        [{ say: 'I carried on.' }],
      ],
    },
    steps: [
      ...opened,
      rules({ permissions: 'ask', allowEverything: false, commands: [asks('ask')] }),
      said('Note it'),
      goesBy,
      // What it keeps still keeps it.
      rules({ pushCommits: false }),
      { call: 'GetHome' },
      rules({ commands: [], allowEverything: true }),
      goesBy,
      { call: 'GetHome' },
      rules({ commands: [asks('ask')], allowEverything: false }),
      said('Again'),
      goesBy,
      rules({ commands: [asks('never')] }),
      goesBy,
      // Answered already, by the rules.
      { call: 'Answer', with: { attentionId: '$last.asking', decision: 'allow' }, refused: true },
      { call: 'GetHome' },
      ...usageTold,
    ],
  },
  {
    name: 'what a task’s lead waits to do, let through as the person allows its task everything, with what it does next',
    seed: 'opened',
    turns: {
      lead: [[{ run: 'touch noted.txt' }, { run: 'touch noted-too.txt' }, { steered: 'takes' }]],
    },
    leftAtWork: true,
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      rules({ permissions: 'ask', allowEverything: false }),
      under,
      works,
      works,
      // It waits on them for the first.
      { call: 'AnswerQuestion', with: { attentionId: '$last.asked', answers: {} }, refused: true, during: true },
      { call: 'SetTaskAllowEverything', with: { taskId: '$task.id', allowEverything: true }, during: true },
      works,
      // Answered already, by the switch.
      { call: 'Answer', with: { attentionId: '$last.asking', decision: 'reject' }, refused: true, during: true },
      { call: 'SetTaskAllowEverything', with: { taskId: '$task.id', allowEverything: false }, during: true },
      { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true },
      { call: 'GetBoard', with: { projectId: BOOKS }, during: true },
    ],
  },
  {
    name: 'a lead that drafts tasks turn after turn, until it has as many as a lead may',
    seed: 'opened',
    turns: {
      lead: [
        [...drafts('Name the days', 'Name the weeks', 'Name the months'), reports(), { say: 'Three.' }],
        [...drafts('Name the years', 'Name the hours', 'Name the minutes'), { say: 'Six.' }],
        [...drafts('Name the seconds', 'Name the seasons', 'Name the quarters'), { say: 'Nine.' }],
        [
          ...drafts('Name the decades'),
          { call: 'draft_task', input: { title: 'Name the centuries', repositories: ['reports'] }, refused: true },
          { say: 'Ten.' },
        ],
      ],
    },
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      under,
      works,
      goesBy,
      // So no step of a minute ends just as a draft's wait for its plan does.
      { do: 'advance', ms: 30_000 },
      ...['Go on', 'And on', 'And once more'].flatMap((body) => [more(body), goesBy]),
      // Past the moment a draft waits for its plan, whose cards say so then.
      goesBy,
      { call: 'GetBoard', with: { projectId: BOOKS } },
    ],
  },
]
