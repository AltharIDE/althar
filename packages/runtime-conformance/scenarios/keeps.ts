import type { Scenario } from '../src/index'
import { cardSaid } from './turns'

/** What the person keeps of a project beside its tasks: how it runs, where its artifacts go, and what they show of its chat. */
export const keeps: ReadonlyArray<Scenario> = [
  {
    name: 'how a project runs, kept, changed, ordered and dropped',
    seed: 'opened',
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      // Its only repository, unless it has two.
      { call: 'KeepRunnable', with: { projectId: '$listed.projects.0.id', name: null, command: null }, keep: 'own' },
      {
        call: 'KeepRunnable',
        with: { projectId: '$listed.projects.1.id', name: '  Books  ', command: ' bun run dev ' },
        refused: true,
      },
      {
        call: 'KeepRunnable',
        with: { projectId: '$listed.projects.1.id', name: '  Books  ', command: ' bun run dev ', repository: ' LEDGER ' },
        command: 'books',
        keep: 'books',
      },
      {
        call: 'KeepRunnable',
        with: { projectId: '$listed.projects.1.id', name: '  Books  ', command: ' bun run dev ', repository: ' LEDGER ' },
        command: 'books',
      },
      // The same kept already is the one there is, whatever it is called.
      {
        call: 'KeepRunnable',
        with: { projectId: '$listed.projects.1.id', name: 'Again', command: 'bun run dev', repository: 'ledger' },
        as: 'device',
      },
      {
        call: 'KeepRunnable',
        with: { projectId: '$listed.projects.1.id', name: ' ', command: 'make “reports” 🙂', repository: 'reports' },
        as: 'actor',
        keep: 'reports',
      },
      {
        call: 'KeepRunnable',
        with: { projectId: '$listed.projects.1.id', name: 'Elsewhere', command: 'ls', repository: 'nowhere' },
        refused: true,
      },
      { do: 'advance', ms: 60_000 },
      { call: 'KeepRunnable', with: { projectId: '$listed.projects.1.id', id: '$books.id', name: 'The books', command: '' } },
      {
        call: 'KeepRunnable',
        with: { projectId: '$listed.projects.1.id', id: '$books.id', name: 'The books', command: 'make books', repository: 'reports' },
        as: 'actor',
      },
      { call: 'KeepRunnable', with: { projectId: '$listed.projects.1.id', id: 'rnbl_missing', name: null, command: 'ls' }, refused: true },
      { call: 'KeepRunnable', with: { projectId: '$listed.projects.0.id', id: '$books.id', name: null, command: 'ls' }, refused: true },
      { call: 'KeepRunnable', with: { projectId: 'proj_missing', name: null, command: 'ls' }, refused: true },
      { call: 'OrderRunnables', with: { projectId: '$listed.projects.1.id', ids: ['$reports.id', 'rnbl_missing', '$reports.id'] } },
      { call: 'OrderRunnables', with: { projectId: '$listed.projects.1.id', ids: [] }, as: 'device' },
      { call: 'OrderRunnables', with: { projectId: 'proj_missing', ids: [] }, refused: true },
      { call: 'DropRunnable', with: { projectId: '$listed.projects.1.id', id: '$books.id' }, command: 'dropped' },
      { call: 'DropRunnable', with: { projectId: '$listed.projects.1.id', id: '$books.id' }, command: 'dropped' },
      { call: 'DropRunnable', with: { projectId: '$listed.projects.1.id', id: '$books.id' } },
      { call: 'DropRunnable', with: { projectId: '$listed.projects.1.id', id: '$own.id' } },
      { call: 'KeepRunnable', with: { projectId: '$listed.projects.1.id', name: null, command: 'make “reports”', repository: 'reports' } },
      { call: 'ListProjects' },
    ],
  },
  {
    name: 'a canvas opened at a version, and where a project’s artifacts go',
    seed: 'opened',
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      { call: 'ListCanvases', with: { projectId: '$listed.projects.1.id' }, keep: 'canvases' },
      { call: 'SeeCanvas', with: { canvasId: '$canvases.0.id', version: 2.7 }, command: 'seen' },
      { call: 'SeeCanvas', with: { canvasId: '$canvases.0.id', version: 2.7 }, command: 'seen' },
      { call: 'ListCanvases', with: { projectId: '$listed.projects.1.id' } },
      { do: 'advance', ms: 60_000 },
      // Never back, and never past its latest.
      { call: 'SeeCanvas', with: { canvasId: '$canvases.0.id', version: -4 }, as: 'device' },
      { call: 'GetCanvas', with: { canvasId: '$canvases.0.id' } },
      { call: 'SeeCanvas', with: { canvasId: '$canvases.0.id', version: 9 }, as: 'actor' },
      { call: 'SeeCanvas', with: { canvasId: 'cnv_missing', version: 1 }, refused: true },
      { call: 'ListCanvases', with: { projectId: '$listed.projects.1.id' } },
      {
        call: 'SetArtifactsHome',
        with: {
          projectId: '$listed.projects.1.id',
          home: { repositoryId: '$binding.ledger', folder: 'design/drawn/', how: 'pr', follow: true },
        },
        command: 'home',
      },
      {
        call: 'SetArtifactsHome',
        with: {
          projectId: '$listed.projects.1.id',
          home: { repositoryId: '$binding.ledger', folder: 'design/drawn/', how: 'pr', follow: true },
        },
        command: 'home',
      },
      {
        call: 'SetArtifactsHome',
        with: { projectId: '$listed.projects.1.id', home: { repositoryId: '$binding.reports', folder: '', how: 'main', follow: false } },
        as: 'device',
      },
      ...['/', '../out', 'a//b', '.git', 'design/CON.txt', 'ends.', 'a:b', 'zero\u200bwidth'].map((folder) => ({
        call: 'SetArtifactsHome' as const,
        with: {
          projectId: '$listed.projects.1.id' as const,
          home: { repositoryId: '$binding.ledger' as const, folder, how: 'pr' as const, follow: true },
        },
        refused: true as const,
      })),
      {
        call: 'SetArtifactsHome',
        with: { projectId: '$listed.projects.0.id', home: { repositoryId: '$binding.ledger', folder: 'design', how: 'pr', follow: true } },
        refused: true,
      },
      { call: 'SetArtifactsHome', with: { projectId: 'proj_missing', home: null }, refused: true },
      { call: 'SetArtifactsHome', with: { projectId: '$listed.projects.1.id', home: null }, as: 'actor' },
    ],
  },
  {
    name: 'a project’s chat cleared from view, its earlier part shown, and brought back',
    seed: 'opened',
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      { watch: ['$listed.projects.1.coordinatorThreadId'] },
      ...cardSaid,
      { call: 'ShowEarlier', with: { threadId: '$listed.projects.1.coordinatorThreadId', open: true } },
      { call: 'ClearView', with: { threadId: '$listed.projects.1.coordinatorThreadId' }, command: 'cleared' },
      { call: 'ClearView', with: { threadId: '$listed.projects.1.coordinatorThreadId' }, command: 'cleared' },
      { call: 'GetCoordinator', with: { projectId: '$listed.projects.1.id' } },
      // Another act under the same id.
      { call: 'UndoClearView', with: { threadId: '$listed.projects.1.coordinatorThreadId' }, command: 'cleared', refused: true },
      { call: 'ClearView', with: { threadId: '$listed.projects.1.coordinatorThreadId' }, as: 'device', refused: true },
      { call: 'ShowEarlier', with: { threadId: '$listed.projects.1.coordinatorThreadId', open: true }, as: 'device' },
      { call: 'ShowEarlier', with: { threadId: '$listed.projects.1.coordinatorThreadId', open: true } },
      { call: 'GetCoordinator', with: { projectId: '$listed.projects.1.id' } },
      { call: 'ShowEarlier', with: { threadId: '$listed.projects.1.coordinatorThreadId', open: false }, as: 'actor' },
      { call: 'UndoClearView', with: { threadId: '$listed.projects.1.coordinatorThreadId' } },
      { call: 'UndoClearView', with: { threadId: '$listed.projects.1.coordinatorThreadId' } },
      // Nothing in it but what is still open, or nothing at all.
      { call: 'ClearView', with: { threadId: '$listed.projects.0.coordinatorThreadId' }, refused: true },
      { call: 'ClearView', with: { threadId: 'thr_missing' }, refused: true },
      { call: 'ShowEarlier', with: { threadId: 'thr_missing', open: true }, refused: true },
      { call: 'UndoClearView', with: { threadId: 'thr_missing' }, refused: true },
      { call: 'GetHome' },
    ],
  },
]
