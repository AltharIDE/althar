import type { Scenario } from '../src/index'
import { goesBy, opened, said, type Step } from './turns'

const project = '$listed.projects.1.id'

type Input = Readonly<Record<string, unknown>>

const refused = { refused: true } as const
const read = (section: string) => ({ call: 'read_settings', input: { section } }) as const
const change = (section: string, to: Input, more: Input = {}) =>
  ({ call: 'change_settings', input: { section, change: to, ...more } }) as const
/** Asked in words no message of the person's in the turn stands for, so it waits for their card on both runtimes. */
const asks = (section: string, to: Input, more: Input = {}) => change(section, to, { message_id: 'inpt_none', ...more })
const undo = (id: string) => ({ call: 'change_settings', input: { undo: id } }) as const

const answer = (yes: boolean, more: Input = {}): Step =>
  ({ call: 'AnswerSettingChange', with: { itemId: '$last.setting', yes }, ...more }) as Step
const undoes = (more: Input = {}): Step => ({ call: 'UndoSettingChange', with: { itemId: '$last.setting' }, ...more }) as Step

/** What Settings says agents changed that still stands, the project's and Althar's own. */
const changed: ReadonlyArray<Step> = [
  { call: 'GetSettingChanges', with: { projectId: project } },
  { call: 'GetSettingChanges', with: { projectId: null } },
]

/** The settings as an agent reads and changes them, and what the person answers of it. */
export const coordinatorsSettings: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator that reads settings, and changes those that let agents do no more',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          read('project/general'),
          read('project/notes'),
          read('althar/code-hosts'),
          { ...read('althar/nothing'), ...refused },
          { ...change('project/general', { size: 3 }), ...refused },
          { ...change('project/notes', { notes: [] }), ...refused },
          { call: 'change_settings', input: { section: 'project/general' }, ...refused },
          { ...undo('item_none'), ...refused },
          change('project/general', { name: 'Ledgers', ink: 'olive' }),
          change('project/general', { name: 'Ledgers' }),
          change('althar/pull-requests', { coAuthor: false, reviewSealStyle: 'wax' }),
          change('project/tasks', { branchPattern: 'work/{task}', moveIssues: false }),
          change('althar/tasks', { sendMidTurn: 'steer', countdown: 60 }),
          { say: 'Done.' },
        ],
      ],
    },
    steps: [...opened, said('Tidy the settings.'), goesBy, ...changed, { call: 'GetSettings' }],
  },
  {
    name: 'a coordinator’s changes undone, by itself and by the person, and left where they changed since',
    seed: 'opened',
    turns: {
      coordinator: [
        [change('project/general', { name: 'Ledgers' }), { say: 'Renamed.' }],
        [undo('$last.setting'), { ...undo('$last.setting'), ...refused }, { say: 'As it was.' }],
        [change('project/rules', { never: ['force-push', 'deploy'], leadsReachWeb: false }), { say: 'Never.' }],
        [change('althar/pull-requests', { coAuthor: false }), { say: 'Off.' }],
      ],
    },
    steps: [
      ...opened,
      said('Call it Ledgers.'),
      goesBy,
      ...changed,
      said('No, put it back.'),
      goesBy,
      undoes(),
      said('Nobody pushes.'),
      goesBy,
      ...changed,
      undoes({ command: 'undone' }),
      undoes({ command: 'undone' }),
      undoes(),
      ...changed,
      said('And no co-author.'),
      goesBy,
      { call: 'SetCoAuthor', with: { on: true } },
      ...changed,
      undoes(),
      { call: 'UndoSettingChange', with: { itemId: 'item_none' } },
    ],
  },
  {
    name: 'a coordinator’s changes that let agents do more, each made only as the person answers its card yes, and only what it said',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          change('project/rules', { allowEverything: false }),
          asks('project/rules', { allowEverything: true }, { why: '  So nothing waits. ' }),
          { say: 'It waits for you.' },
        ],
        [asks('project/rules', { sandboxHosts: ['registry.example.test'] }), { say: 'And this.' }],
        [asks('althar/pull-requests', { postTeamReviews: true }), { say: 'And this.' }],
        [asks('project/rules', { permissions: 'rules' }), { say: 'And this.' }],
      ],
    },
    steps: [
      ...opened,
      said('Can nothing wait?'),
      goesBy,
      ...changed,
      answer(true, { command: 'yes' }),
      answer(true, { command: 'yes' }),
      answer(false),
      ...changed,
      undoes(),
      said('And the registry?'),
      goesBy,
      answer(false, { as: 'device' }),
      answer(true),
      said('And the team’s reviews?'),
      goesBy,
      { call: 'SetPostTeamReviews', with: { on: true } },
      answer(true),
      said('And the rules?'),
      goesBy,
      answer(true),
      ...changed,
      { call: 'GetProjectRules', with: { projectId: project } },
    ],
  },
]
