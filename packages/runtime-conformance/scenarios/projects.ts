import type { Scenario } from '../src/index'

/** What the person changes of a project that is there already, each only its own rows. */
export const projects: ReadonlyArray<Scenario> = [
  {
    name: 'a project renamed, inked, without a tracker and without one of its repositories',
    seed: 'opened',
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      { call: 'GetHome' },
      { call: 'RenameProject', with: { projectId: '$listed.projects.1.id', name: ' The ledger ' }, command: 'named' },
      { call: 'RenameProject', with: { projectId: '$listed.projects.1.id', name: ' The ledger ' }, command: 'named' },
      { call: 'RenameProject', with: { projectId: '$listed.projects.1.id', name: 'The ledger' }, command: 'named', refused: true },
      { call: 'RenameProject', with: { projectId: '$listed.projects.1.id', name: 'The ledger' }, as: 'device' },
      { call: 'RenameProject', with: { projectId: '$listed.projects.1.id', name: '  ' }, refused: true },
      { call: 'RenameProject', with: { projectId: 'proj_missing', name: 'Nowhere' }, refused: true },
      { call: 'SetProjectInk', with: { projectId: '$listed.projects.1.id', ink: 'plum' } },
      { call: 'SetProjectInk', with: { projectId: '$listed.projects.1.id', ink: 'plum' }, as: 'actor' },
      { call: 'SetProjectInk', with: { projectId: 'proj_missing', ink: 'plum' }, refused: true },
      { call: 'SetProjectTracker', with: { projectId: '$listed.projects.1.id', tracker: null } },
      {
        call: 'SetProjectTracker',
        with: { projectId: '$listed.projects.1.id', tracker: { connectionId: 'conn_missing', container: null } },
        refused: true,
      },
      { call: 'GetProjectTracker', with: { projectId: '$listed.projects.1.id' } },
      { call: 'LeaveOutRepository', with: { projectId: '$listed.projects.0.id', repositoryId: '$binding.reports' }, refused: true },
      { call: 'LeaveOutRepository', with: { projectId: '$listed.projects.1.id', repositoryId: '$binding.reports' }, command: 'left' },
      { call: 'LeaveOutRepository', with: { projectId: '$listed.projects.1.id', repositoryId: '$binding.reports' }, command: 'left' },
      { call: 'LeaveOutRepository', with: { projectId: '$listed.projects.1.id', repositoryId: '$binding.reports' }, refused: true },
      { call: 'LeaveOutRepository', with: { projectId: '$listed.projects.1.id', repositoryId: '$binding.ledger' }, refused: true },
      { call: 'ListProjects' },
      { call: 'GetHome' },
    ],
  },
  {
    name: 'a project’s notes, said again and dropped',
    seed: 'opened',
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      { call: 'GetProjectNotes', with: { projectId: '$listed.projects.1.id' }, keep: 'notes' },
      {
        call: 'EditProjectNote',
        with: { projectId: '$listed.projects.1.id', noteId: '$notes.0.id', body: '  Amounts are\n in  whole cents. ' },
      },
      { call: 'EditProjectNote', with: { projectId: '$listed.projects.1.id', noteId: '$notes.0.id', body: 'Amounts are in whole cents.' } },
      { call: 'EditProjectNote', with: { projectId: '$listed.projects.1.id', noteId: '$notes.0.id', body: '  ' }, refused: true },
      {
        call: 'EditProjectNote',
        with: { projectId: '$listed.projects.1.id', noteId: '$notes.0.id', body: '🙂'.repeat(151) },
        refused: true,
      },
      { call: 'EditProjectNote', with: { projectId: '$listed.projects.0.id', noteId: '$notes.0.id', body: 'Elsewhere.' }, refused: true },
      { call: 'DropProjectNote', with: { projectId: '$listed.projects.1.id', noteId: '$notes.0.id' }, as: 'device' },
      { call: 'DropProjectNote', with: { projectId: '$listed.projects.1.id', noteId: '$notes.0.id' } },
      { call: 'EditProjectNote', with: { projectId: '$listed.projects.1.id', noteId: '$notes.0.id', body: 'Again.' }, refused: true },
      { call: 'GetProjectNotes', with: { projectId: '$listed.projects.1.id' } },
    ],
  },
]
