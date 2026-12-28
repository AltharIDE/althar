import type { Scenario } from '../src/index'

/** What the person lets a project's agents do, one rule at a time: no session has a part in it. */
export const rules: ReadonlyArray<Scenario> = [
  {
    name: 'what a usage limit does in a project, and which accounts its agents use',
    seed: 'opened',
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      { call: 'SetUsageLimit', with: { projectId: '$listed.projects.0.id', policy: 'wait' } },
      { call: 'SetUsageLimit', with: { projectId: '$listed.projects.0.id', policy: 'wait' } },
      { do: 'advance', ms: 60_000 },
      { call: 'SetUsageLimit', with: { projectId: '$listed.projects.0.id', policy: 'ask' }, as: 'device' },
      { call: 'SetUsageLimit', with: { projectId: '$listed.projects.0.id', policy: 'move' }, command: 'moved' },
      { call: 'SetUsageLimit', with: { projectId: '$listed.projects.0.id', policy: 'move' }, command: 'moved' },
      { call: 'SetUsageLimit', with: { projectId: 'proj_00000000000000000000000000000000', policy: 'wait' }, refused: true },
      { call: 'SetUsageLimit', with: { projectId: '$listed.projects.0.id', policy: 'wait' }, as: 'actor' },
      { call: 'SetProjectAccounts', with: { projectId: '$listed.projects.0.id', rotate: true, only: null } },
      { call: 'SetProjectAccounts', with: { projectId: '$listed.projects.0.id', rotate: false, only: null } },
      {
        call: 'SetProjectAccounts',
        with: { projectId: '$listed.projects.0.id', rotate: true, only: { another: [], fake: ['acct_work', 'acct_own'] } },
      },
      {
        call: 'SetProjectAccounts',
        with: { projectId: '$listed.projects.0.id', rotate: true, only: { another: [], fake: ['acct_work', 'acct_own'] } },
        as: 'device',
      },
      { call: 'SetProjectAccounts', with: { projectId: '$listed.projects.1.id', rotate: true, only: {} } },
      {
        call: 'SetProjectAccounts',
        with: { projectId: 'proj_00000000000000000000000000000000', rotate: true, only: null },
        refused: true,
      },
      { call: 'ListProjects' },
    ],
  },
  {
    name: 'a task allowed everything, and that taken back',
    seed: 'opened',
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      { call: 'GetBoard', with: { projectId: '$listed.projects.1.id' }, keep: 'board' },
      { call: 'SetTaskAllowEverything', with: { taskId: '$board.tasks.0.taskId', allowEverything: false } },
      { call: 'SetTaskAllowEverything', with: { taskId: '$board.tasks.0.taskId', allowEverything: true }, command: 'allowed' },
      { call: 'SetTaskAllowEverything', with: { taskId: '$board.tasks.0.taskId', allowEverything: true }, command: 'allowed' },
      { do: 'advance', ms: 60_000 },
      { call: 'SetTaskAllowEverything', with: { taskId: '$board.tasks.1.taskId', allowEverything: true }, as: 'device' },
      { call: 'SetTaskAllowEverything', with: { taskId: '$board.tasks.0.taskId', allowEverything: false } },
      { call: 'SetTaskAllowEverything', with: { taskId: 'task_missing', allowEverything: true }, refused: true },
      { call: 'GetBoard', with: { projectId: '$listed.projects.1.id' } },
    ],
  },
]
