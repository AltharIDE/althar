import type { Scenario } from '../src/index'
import { type Cut, cut } from './cutElsewhere'
import { goesBy, opened, said, type Step } from './turns'

const changes = (of: string): Cut => ({ refuses: 'UPDATE', of })

const setting = (section: string, change: Readonly<Record<string, unknown>>) =>
  ({ call: 'change_settings', input: { section, change, message_id: 'inpt_none' } }) as const
const settings: ReadonlyArray<Step> = [
  { call: 'GetSettings' },
  { call: 'ListProjects' },
  { call: 'GetSettingChanges', with: { projectId: '$listed.projects.1.id' } },
  { call: 'GetSettingChanges', with: { projectId: null } },
  { call: 'GetCoordinator', with: { projectId: '$listed.projects.1.id' } },
]
const answer = { call: 'AnswerSettingChange', with: { itemId: '$last.setting', yes: true } } as Step
const undoes = { call: 'UndoSettingChange', with: { itemId: '$last.setting' } } as Step

/** What was answered, and what stands of the setting and its line: the Rust says each setting of Althar's own that changed in the feed too. */
const compared = [
  'answers ›',
  'database › setting_changes ',
  'database › settings ',
  'database › thread_items ',
  'database › record_events ',
]

/** What the person answers and undoes of an agent's settings, each but for one write, and pressed again. */
export const cutCalls: ReadonlyArray<Scenario> = [
  {
    name: 'a setting an agent asked for, allowed but for its card, and allowed again',
    seed: 'opened',
    compared,
    turns: { coordinator: [[setting('althar/pull-requests', { postTeamReviews: true }), { say: 'It waits.' }]] },
    steps: [...opened, said('Post them.'), goesBy, ...cut(answer, changes('setting_changes'), settings)],
  },
  {
    name: 'a setting an agent asked for, allowed but for its line, and allowed again',
    seed: 'opened',
    compared,
    turns: { coordinator: [[setting('althar/pull-requests', { postTeamReviews: true }), { say: 'It waits.' }]] },
    steps: [...opened, said('Post them.'), goesBy, ...cut(answer, changes('thread_items'), settings)],
  },
  {
    name: 'a setting an agent changed, undone but for its card, and undone again',
    seed: 'opened',
    compared,
    turns: {
      coordinator: [
        [{ call: 'change_settings', input: { section: 'project/general', change: { name: 'Ledgers' } } }, { say: 'Renamed.' }],
        [{ call: 'change_settings', input: { section: 'althar/pull-requests', change: { coAuthor: false } } }, { say: 'Off.' }],
      ],
    },
    steps: [
      ...opened,
      said('Call it Ledgers.'),
      goesBy,
      ...cut(undoes, changes('setting_changes'), settings),
      said('And no co-author.'),
      goesBy,
      ...cut(undoes, changes('thread_items'), settings),
    ],
  },
]
