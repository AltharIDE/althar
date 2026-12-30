import type { Scenario } from '../src/index'
import type { Put } from '../src/scenario/tables'
import { goesBy, opened, said } from './turns'

const at = '2026-01-01T00:00:00.000Z'
const project = '$listed.projects.1.id'
const noted = `note_${'1'.repeat(32)}`

/** A note the person made, by an id the coordinator's script can name. */
const note: Put = {
  into: 'project_notes',
  row: { id: noted, project_id: project, body: 'No weekend releases.', created_by_actor_id: { lastOf: 'actors' }, created_at: at },
}

/** What the coordinator does of its project with Althar's tools, each answer or refusal kept in its thread. */
export const coordinatorsTools: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator that keeps and drops the project’s notes',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'keep_note', input: { note: '  Amounts are whole cents. ' } },
          { call: 'keep_note', input: { note: 'Amounts are whole cents.' } },
          { call: 'keep_note', input: { note: '   ' }, refused: true },
          { call: 'keep_note', input: { note: 'é'.repeat(301) }, refused: true },
          { call: 'keep_note', input: {}, refused: true },
          { call: 'drop_note', input: { id: noted } },
          { call: 'drop_note', input: { id: noted } },
          { call: 'drop_note', input: { id: 'note_gone' }, refused: true },
          { call: 'list_notes' },
          { say: 'Kept.' },
        ],
      ],
    },
    steps: [
      ...opened,
      { beside: [note] },
      said('Amounts are whole cents, and weekends are fine now.'),
      goesBy,
      { call: 'GetProjectNotes', with: { projectId: project } },
    ],
  },
  {
    name: 'a coordinator that reads its project, what can lead a task, and its own conversation',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ say: 'The ledger is in cents.' }],
        [
          { call: 'project_overview' },
          { call: 'list_presets' },
          { call: 'list_models' },
          { call: 'read_thread' },
          { call: 'read_thread', input: { coordinator: true, before: 2 } },
          { call: 'read_thread', input: { coordinator: true, task: 'no-such-task' } },
          { call: 'read_thread', input: { task: 'no-such-task' }, refused: true },
          { call: 'read_task_diff', input: { task: 'no-such-task' }, refused: true },
          { say: 'That is all of it.' },
        ],
      ],
    },
    steps: [...opened, said('What is the ledger in?'), goesBy, said('Read it all.'), goesBy],
  },
  {
    name: 'a coordinator that lists, finds and reads the project’s tasks',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'list_tasks' },
          { call: 'find_tasks', input: { text: 'amounts' } },
          { call: 'find_tasks', input: { text: 'nothing of the kind' } },
          { call: 'find_tasks', input: { text: '  ' }, refused: true },
          { call: 'read_task', input: { task: 'round-the-amounts' } },
          { call: 'read_task', input: { task: 'no-such-task' }, refused: true },
          { say: 'One drafted, and nothing planned.' },
        ],
      ],
    },
    steps: [
      ...opened,
      {
        call: 'CreateTask',
        with: { projectId: project, title: 'Round the amounts', description: 'To whole cents.', repositories: ['ledger'] },
      },
      { call: 'CreateTask', with: { projectId: project, title: 'Name the months', repositories: ['reports', 'ledger'] } },
      said('What is there to do?'),
      goesBy,
    ],
  },
]
