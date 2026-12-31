import type { Scenario } from '../src/index'

/** Work an agent does, as the script plays it. */
export const tasks: ReadonlyArray<Scenario> = [
  {
    name: 'a task done by its lead and passed by its reviewer',
    owes: 'reviews',
    repositories: ['ledger'],
    turns: {
      lead: [
        [
          { say: 'Adding the notes.' },
          { commit: 'notes.txt', message: 'Add notes' },
          {
            call: 'finish_step',
            input: {
              summary: 'Added notes.',
              built: 'A file of notes.',
              descriptions: [{ text: 'The ledger had no notes; this adds a file.' }],
            },
          },
          { say: 'Done.' },
        ],
      ],
      reviewer: [[{ call: 'report_review', input: { verdict: 'pass', summary: 'It holds.' } }]],
    },
    steps: [
      { do: 'project', path: '$repository.ledger', keep: 'project' },
      {
        call: 'StartTask',
        with: {
          projectId: '$project',
          title: 'Add notes',
          description: 'A file of notes.',
          steps: [
            { key: 'implement', agentId: 'claude-code', model: null, skipped: false },
            { key: 'review', agentId: 'codex', model: null, skipped: false },
          ],
          end: 'ready',
        },
        keep: 'task',
      },
      { watch: ['$task.threadId'] },
      { do: 'advance', ms: 60_000 },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      { call: 'GetBoard', with: { projectId: '$project' } },
      { call: 'GetFileDiff', with: { taskId: '$task.id', path: 'notes.txt' } },
      { call: 'GetTaskFindings', with: { taskId: '$task.id' } },
      { call: 'GetHome' },
    ],
  },
  {
    name: 'a note the coordinator keeps, said otherwise by the person',
    repositories: ['ledger'],
    turns: {
      coordinator: [
        [{ call: 'keep_note', input: { note: 'Amounts are in cents.' } }, { say: 'Kept.' }],
        [{ call: 'list_notes' }, { say: 'It says so.' }],
      ],
    },
    steps: [
      { do: 'project', path: '$repository.ledger', keep: 'project' },
      { call: 'GetCoordinator', with: { projectId: '$project' }, keep: 'coordinator' },
      { watch: ['$coordinator.threadId'] },
      {
        call: 'Send',
        with: { threadId: '$coordinator.threadId', body: 'Remember that amounts are in cents.', disposition: 'after_current' },
      },
      { do: 'advance', ms: 60_000 },
      { call: 'GetProjectNotes', with: { projectId: '$project' }, keep: 'notes' },
      { call: 'EditProjectNote', with: { projectId: '$project', noteId: '$notes.0.id', body: 'Amounts are in cents, never floats.' } },
      { call: 'Send', with: { threadId: '$coordinator.threadId', body: 'What do we say of amounts?', disposition: 'after_current' } },
      { do: 'advance', ms: 60_000 },
      { call: 'DropProjectNote', with: { projectId: '$project', noteId: '$notes.0.id' } },
      { call: 'GetProjectNotes', with: { projectId: '$project' } },
      { call: 'GetCoordinator', with: { projectId: '$project' } },
    ],
  },
]
