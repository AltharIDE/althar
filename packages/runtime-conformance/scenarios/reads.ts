import type { Scenario, Step } from '../src/index'

/** A project opened, as its window reads it: its board, its settled tasks a page on, its coordinator, and one task's thread. */
const project = (at: number): ReadonlyArray<Step> => {
  const projectId = `$listed.projects.${at}.id` as const
  const task = `$board${at}.tasks.0` as const
  return [
    { call: 'GetBoard', with: { projectId }, keep: `board${at}` },
    // Those settled before the last it says: none, where it says them all.
    {
      call: 'GetOlderSettled',
      with: { projectId, before: `$board${at}.tasks.10.settledAt`, taskId: `$board${at}.tasks.10.taskId` },
    },
    { call: 'GetPins', with: { projectId } },
    { call: 'ListTasks', with: { projectId } },
    { call: 'GetProjectPulse', with: { projectId } },
    { call: 'GetProjectNotes', with: { projectId } },
    { call: 'GetProjectRules', with: { projectId } },
    { call: 'GetRepositories', with: { projectId } },
    { call: 'GetAutomations', with: { projectId } },
    { call: 'ListCanvases', with: { projectId } },
    {
      call: 'GetCollections',
      with: { collections: [{ key: { of: 'open', projectId } }, { key: { of: 'settled', projectId }, limit: 20 }] },
    },
    { call: 'GetThread', with: { threadId: `${task}.threadId` } },
    { call: 'GetTaskFindings', with: { taskId: `${task}.taskId` } },
    { call: 'GetSearchFiles', with: { threadId: `${task}.threadId` } },
  ]
}

/** What a window reads as it starts and moves about, which writes nothing. */
export const reads: ReadonlyArray<Scenario> = [
  {
    name: 'a window reads a profile of 1,200 tasks',
    seed: 'startup',
    steps: [
      { call: 'GetConnectionInfo' },
      { call: 'ListProjects', keep: 'listed' },
      { call: 'GetHome' },
      { call: 'GetSettings' },
      { call: 'ListPresets' },
      { call: 'GetInstructions' },
      { call: 'GetPlaces' },
      { call: 'GetMissedReports' },
      { call: 'GetModels' },
      { call: 'GetTaskFolders' },
      { call: 'GetWorkers' },
      { call: 'GetSettingChanges', with: { projectId: null } },
      ...project(0),
      ...project(23),
      { call: 'GetCollections', with: { collections: [{ key: { of: 'projects' } }] } },
      { call: 'SearchTasks', with: { text: 'Task 17' } },
      { call: 'SearchTasks', with: { text: 'task', projectId: '$listed.projects.3.id', limit: 5 } },
      { call: 'GetSearchDocuments', with: { search: { text: 'project 7' } } },
      { call: 'GetThread', with: { threadId: 'thr_missing' }, refused: true },
    ],
  },
]
