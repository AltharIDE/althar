import type { Scenario } from '../src/index'
import { reports } from './finishing'
import { type Step, works } from './turns'

const looked: ReadonlyArray<Step> = [{ call: 'GetThread', with: { threadId: '$task.threadId' }, during: true }]

/** A request of a lead's that no rule answers, which the project's coordinator judges in a turn with no tools (ADR-019). */
export const judging: ReadonlyArray<Scenario> = [
  {
    name: 'a command no rule answers, judged by the project’s coordinator',
    seed: 'opened',
    folders: { books: {}, 'books/ledger': { git: 'committed', files: { 'one.ts': 'export {}\n' } } },
    turns: {
      lead: [[{ run: 'touch rounded.txt' }, { commit: 'one.ts', message: 'Round the amounts' }, reports(), { say: 'All of it is in.' }]],
    },
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
      {
        call: 'SetProjectRules',
        with: { projectId: '$project.id', expectedRevision: 1, permissions: 'coordinator', allowEverything: false },
      },
      {
        call: 'StartTask',
        with: {
          projectId: '$project.id',
          title: 'Round the amounts',
          steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
          repositories: ['ledger'],
        },
        keep: 'task',
        during: true,
      },
      ...Array.from({ length: 3 }, () => works),
      ...looked,
      { do: 'advance', ms: 5_000, during: true },
      { app: 'told', during: true },
    ],
  },
]
