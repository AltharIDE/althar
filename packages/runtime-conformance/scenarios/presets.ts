import type { Scenario } from '../src/index'

/** A preset's parts as a client may send them, their fields in any order. */
const parts = {
  brief: '  Keep “it” small 🙂 ',
  reviewer: null,
  lead: 'codex/default',
  shelf: 'board',
  checked: 'after',
  folder: 'worktree',
} as const

/** The person's presets, and which of their tools a project gets. */
export const presets: ReadonlyArray<Scenario> = [
  {
    name: 'presets saved, said again, edited, kept to a project and removed',
    seed: 'opened',
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      { call: 'GetBoard', with: { projectId: '$listed.projects.1.id' }, keep: 'board' },
      { watch: ['$listed.projects.1.coordinatorThreadId'] },
      // Each card said once as it moves, so that what is kept from its task after says it again only where it changed it.
      { call: 'RenameTask', with: { taskId: '$board.tasks.0.taskId', title: 'Round to a cent' } },
      { call: 'RenameTask', with: { taskId: '$board.tasks.1.taskId', title: 'Page when it fails' } },
      { call: 'SavePreset', with: { name: '  Mine  ', parts }, command: 'mine', keep: 'mine' },
      { call: 'SavePreset', with: { name: '  Mine  ', parts }, command: 'mine' },
      { call: 'SavePreset', with: { name: 'Another', parts }, command: 'mine', refused: true },
      // A name it has already is the same preset, its parts now these.
      {
        call: 'SavePreset',
        with: { name: 'MINE', parts: { ...parts, end: 'here', effort: null, reviewerEffort: 'high', reviews: false } },
        as: 'device',
      },
      { call: 'SavePreset', with: { name: 'mine', parts, asNew: true }, refused: true },
      { call: 'SavePreset', with: { name: 'Nothing' }, refused: true },
      { call: 'SavePreset', with: { name: 'Nothing', taskId: 'task_missing', parts }, refused: true },
      { do: 'advance', ms: 60_000 },
      { call: 'SavePreset', with: { name: ' ', taskId: '$board.tasks.0.taskId' }, as: 'actor' },
      { call: 'SavePreset', with: { name: 'Mine', taskId: '$board.tasks.0.taskId', projectOnly: true, asNew: true } },
      {
        call: 'SavePreset',
        with: { name: 'A name that goes on well past where one is cut short 🙂', taskId: '$board.tasks.1.taskId', parts },
      },
      { call: 'EditPreset', with: { id: 'pst_everywhere', name: ' KEPT ', parts, projectOnly: true }, refused: true },
      { call: 'EditPreset', with: { id: 'pst_everywhere', name: ' Ours ', parts, projectOnly: true }, command: 'edited' },
      { call: 'EditPreset', with: { id: 'pst_everywhere', name: ' Ours ', parts, projectOnly: true }, command: 'edited' },
      { call: 'EditPreset', with: { id: 'pst_kept', name: '', parts: { ...parts, lead: null, end: 'ready' }, projectOnly: true } },
      { call: 'EditPreset', with: { id: 'pst_kept', name: 'Theirs', parts }, as: 'device' },
      { call: 'EditPreset', with: { id: 'pst_kept', name: 'Theirs', parts, projectOnly: false }, as: 'actor' },
      { call: 'EditPreset', with: { id: 'pst_missing', name: 'x', parts }, refused: true },
      { call: 'EditPreset', with: { id: 'builtin:chat', name: 'x', parts }, refused: true },
      { call: 'RemovePreset', with: { id: 'pst_kept' }, command: 'removed' },
      { call: 'RemovePreset', with: { id: 'pst_kept' }, command: 'removed' },
      { call: 'RemovePreset', with: { id: 'pst_kept' } },
      { call: 'RemovePreset', with: { id: 'builtin:chat' } },
      { call: 'DeclinePresetOffer', with: { taskId: '$board.tasks.0.taskId' }, command: 'declined' },
      { call: 'DeclinePresetOffer', with: { taskId: '$board.tasks.0.taskId' }, command: 'declined' },
      { call: 'DeclinePresetOffer', with: { taskId: 'task_missing' }, refused: true },
      { call: 'GetBoard', with: { projectId: '$listed.projects.1.id' } },
    ],
  },
  {
    name: 'the presets built in tuned, set back, and left as they were',
    seed: 'opened',
    steps: [
      { watch: [] },
      {
        call: 'TunePreset',
        with: {
          id: 'builtin:change',
          tuning: { brief: ' Say why. ', reviewer: ' claude/default ', lead: 'codex/default', effort: 'high' },
        },
        command: 'tuned',
      },
      {
        call: 'TunePreset',
        with: {
          id: 'builtin:change',
          tuning: { brief: ' Say why. ', reviewer: ' claude/default ', lead: 'codex/default', effort: 'high' },
        },
        command: 'tuned',
      },
      { call: 'TunePreset', with: { id: ' small CHANGE ', tuning: { lead: ' ', reviewer: null, reviewerEffort: 'low' } }, as: 'device' },
      { call: 'TunePreset', with: { id: 'Review a PR', tuning: { brief: 'Read the tests “first” 🙂' } }, as: 'actor' },
      { do: 'advance', ms: 60_000 },
      { call: 'TunePreset', with: { id: 'builtin:review', tuning: { brief: 'Read the tests.' } } },
      // Nothing of it differs from what is built in: it is back to that.
      {
        call: 'TunePreset',
        with: { id: 'prototype', tuning: { brief: 'A prototype: show the idea working, quickly. Its effort follows its size. ' } },
      },
      { call: 'TunePreset', with: { id: 'builtin:change', tuning: { brief: '  ' } } },
      { call: 'TunePreset', with: { id: 'builtin:missing', tuning: {} }, refused: true },
      { call: 'TunePreset', with: { id: 'pst_kept', tuning: {} }, refused: true },
      { call: 'ResetPreset', with: { id: 'CHAT' } },
      { call: 'ResetPreset', with: { id: 'builtin:small-change' }, command: 'reset' },
      { call: 'ResetPreset', with: { id: 'builtin:small-change' }, command: 'reset' },
      { call: 'ResetPreset', with: { id: 'nowhere' }, refused: true },
    ],
  },
  {
    name: 'a server and a skill pressed out of a project, and back in',
    seed: 'opened',
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      {
        call: 'SetToolInProject',
        with: { kind: 'server', name: 'books', projectId: '$listed.projects.1.id', on: false },
        command: 'out',
      },
      {
        call: 'SetToolInProject',
        with: { kind: 'server', name: 'books', projectId: '$listed.projects.1.id', on: false },
        command: 'out',
      },
      { call: 'SetToolInProject', with: { kind: 'server', name: 'books', projectId: '$listed.projects.0.id', on: false }, as: 'device' },
      { do: 'advance', ms: 60_000 },
      { call: 'SetToolInProject', with: { kind: 'skill', name: 'the “notes”', projectId: '$listed.projects.0.id', on: false } },
      { call: 'SetToolInProject', with: { kind: 'server', name: 'books', projectId: '$listed.projects.1.id', on: true }, as: 'actor' },
      { call: 'SetToolInProject', with: { kind: 'skill', name: 'never pressed', projectId: 'proj_missing', on: true } },
    ],
  },
  {
    name: 'which roles get a server, everywhere and in one project',
    seed: 'opened',
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      { call: 'SetToolRoles', with: { kind: 'server', name: 'books', roles: ['lead', 'reviewer'], projectId: null }, command: 'both' },
      { call: 'SetToolRoles', with: { kind: 'server', name: 'books', roles: ['lead', 'reviewer'], projectId: null }, command: 'both' },
      {
        call: 'SetToolRoles',
        with: { kind: 'server', name: 'books', roles: ['coordinator'], projectId: '$listed.projects.1.id' },
        as: 'device',
      },
      { do: 'advance', ms: 60_000 },
      { call: 'SetToolRoles', with: { kind: 'server', name: 'books', roles: [], projectId: null, repository: 'ledger' } },
      { call: 'SetToolRoles', with: { kind: 'server', name: 'books', roles: ['lead'], projectId: null, repository: null } },
      { call: 'SetToolInProject', with: { kind: 'server', name: 'books', projectId: '$listed.projects.1.id', on: true } },
    ],
  },
]
