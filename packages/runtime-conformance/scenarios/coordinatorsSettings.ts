import { createHash } from 'node:crypto'

import type { Scenario } from '../src/index'
import type { Put } from '../src/scenario/tables'
import { coordinator, goesBy, opened, said, type Step } from './turns'

const at = '2026-12-01T09:00:00.000Z'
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

/** An agent's card kept in the coordinator's chat, asking for `after` where `before` stood; `whole`, what it was asked in. */
const card = (n: number, section: string, before: Input, after: Input, everywhere = false, whole = after): ReadonlyArray<Put> => {
  const id = `item_${String(n).repeat(32)}`
  const by = { kind: 'coordinator', taskId: null, title: null }
  const content = {
    changeId: null,
    section,
    title: section,
    project: null,
    moves: Object.keys(after).map((key) => ({
      key,
      label: key,
      before: 'before',
      after: 'after',
      changes: [`${key} changed`],
    })),
    by,
    loosens: true,
    words: null,
    why: null,
    state: 'asked',
    said: null,
  }
  const [created_at, updated_at] = [at, at]
  const on = { project_id: project, thread_id: coordinator }
  return [
    { into: 'thread_items', row: { id, ...on, sequence: 100 + n, kind: 'setting', content, created_at } },
    {
      into: 'setting_changes',
      row: {
        id: `item_${String(n + 4).repeat(32)}`,
        ...on,
        item_id: id,
        section,
        change: whole,
        before,
        after,
        by_kind: 'coordinator',
        loosens: 1,
        state: 'asked',
        created_at,
        updated_at,
        ...(everywhere ? { project_id: null } : {}),
      },
    },
  ]
}
const pressed = (n: number): Step => ({ call: 'AnswerSettingChange', with: { itemId: `item_${String(n).repeat(32)}`, yes: true } })

/** What Settings says agents changed that still stands, the project's and Althar's own. */
const changed: ReadonlyArray<Step> = [
  { call: 'GetSettingChanges', with: { projectId: project } },
  { call: 'GetSettingChanges', with: { projectId: null } },
]

const PLAIN = [
  'project/instructions',
  'project/notes',
  'althar/mcp-servers',
  'althar/instructions',
  'althar/code-hosts',
  'althar/notifications',
  'althar/appearance',
  'althar/editor-and-browser',
  'althar/about',
]
const ASKING = [
  'project/code',
  'project/tasks',
  'project/rules',
  'project/running',
  'althar/agents',
  'althar/skills',
  'althar/computers',
  'althar/this-mac',
  'althar/tasks',
  'althar/pull-requests',
]

const sha256 = (text: string) => createHash('sha256').update(text).digest('hex')

/** Althar's own store of skills, with two of the person's: `alpha`, on, and `beta`, off, each kept by its files' hash. */
const store = () => {
  const skills = ['alpha', 'beta'].map((id) => {
    const text = `---\nname: ${id}\ndescription: Use when testing ${id}.\n---\nDo ${id}.\n`
    return { id, text, treeHash: sha256(`SKILL.md\0${sha256(text)}\n`) }
  })
  const installs = skills.map(({ id, treeHash }) => ({ id, source: 'local', treeHash, review: 'reviewed', active: id === 'alpha' }))
  return {
    'installs.json': JSON.stringify({ version: 1, installs }),
    ...Object.fromEntries(skills.map(({ text, treeHash }) => [`objects/${treeHash}/SKILL.md`, text])),
  }
}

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
    name: 'a coordinator that reads every section of the settings that nothing in waits for the person',
    seed: 'opened',
    turns: { coordinator: [[...PLAIN.map(read), { say: 'That is how they are.' }]] },
    steps: [...opened, said('How is Althar set?'), goesBy],
  },
  {
    name: 'a coordinator that reads the sections whose settings may wait for the person',
    seed: 'opened',
    turns: { coordinator: [[...ASKING.map(read), { say: 'That is how they are.' }]] },
    steps: [...opened, said('How is Althar set?'), goesBy],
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
        [change('althar/pull-requests', { coAuthor: false }), { say: 'Off.' }],
        // On again by the person since: their word stays.
        [{ ...undo('$last.setting'), ...refused }, { say: 'It is on, as you set it.' }],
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
      said('Off again.'),
      goesBy,
      { call: 'SetCoAuthor', with: { on: true } },
      said('Undo that.'),
      goesBy,
      { call: 'GetSettings' },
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
  {
    name: 'a coordinator’s changes to every section that let agents do less, made at once',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          change('project/code', { repositories: { ledger: { role: 'library' } } }),
          { ...change('project/code', { repositories: { books: { role: 'library' } } }), ...refused },
          change('project/tasks', {
            usageLimit: 'ask',
            rotateAccounts: false,
            accountStrategy: 'first',
            onlyAccounts: { codex: ['$work.id'] },
            titlePattern: 'ledger: {title}',
            end: 'none',
            pushCommits: false,
            resolveConflicts: false,
            linkIssues: false,
            afterMergeReview: 'all',
          }),
          change('project/rules', {
            permissions: 'coordinator',
            never: ['deploy'],
            commands: [
              { pattern: 'npm publish', decision: 'never' },
              { pattern: 'git push', decision: 'ask', match: 'exact' },
            ],
            sandboxCommands: ['ps'],
          }),
          change('althar/agents', { agentsOff: ['codex'], turnedOff: { 'claude-code': ['large'] } }),
          { ...change('althar/agents', { turnedOff: { nobody: ['gpt-6'] } }), ...refused },
          change('althar/this-mac', { agentsAtOnce: 1, folderWait: 'never' }),
          change('althar/tasks', { end: 'none', pushCommits: false, usageLimit: 'wait', roundsOut: 'ask' }),
          change('althar/pull-requests', { reviewSeal: false, shipRoute: { review: true, far: 'push' } }),
          { ...change('althar/skills', { skills: { nothing: false } }), ...refused },
          { say: 'All of it.' },
        ],
      ],
    },
    steps: [
      ...opened,
      { call: 'AddAccount', with: { agentId: 'codex', name: 'Work' }, keep: 'work' },
      said('Less of everything.'),
      goesBy,
      ...changed,
      { call: 'GetSettings' },
      { call: 'GetProjectRules', with: { projectId: project } },
    ],
  },
  {
    name: 'a coordinator that reads the workspace’s workers, and has each take fewer agents, there or away',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          read('althar/computers'),
          { ...change('althar/computers', { workersAtOnce: { wrk_none: 2, wrk_neither: 1 } }), ...refused },
          change('althar/computers', { workersAtOnce: { '$added.workerId': 4 } }),
          { say: 'Four at once.' },
        ],
        [
          read('althar/computers'),
          change('althar/computers', { workersAtOnce: { '$added.workerId': 2 } }),
          change('althar/computers', { workersAtOnce: { '$added.workerId': 2 } }),
          { say: 'Two at once.' },
        ],
      ],
    },
    steps: [
      ...opened,
      { call: 'AddWorker', with: { publicKey: '$worker.box', name: 'box' }, keep: 'added' },
      { worker: 'box', does: { granted: '$added' } },
      { call: 'SetWorkerProjects', with: { workerId: '$added.workerId', projectIds: [project] } },
      { worker: 'box', does: { connects: {}, works: true } },
      // Fewer go at once; more would wait for the person.
      { call: 'SetWorkerAgentsAtOnce', with: { workerId: '$added.workerId', count: 6 } },
      said('Four agents at once on the box.'),
      goesBy,
      ...changed,
      { call: 'GetWorkers' },
      { worker: 'box', does: 'leaves' },
      { call: 'GetWorkers', until: '"connected":false' },
      said('No, two.'),
      goesBy,
      ...changed,
      // Put back while it is away, it is four again.
      undoes(),
      ...changed,
      { worker: 'box', does: { connects: {}, works: true } },
      { call: 'GetWorkers' },
    ],
  },
  {
    name: 'an agent’s cards kept from before, answered yes: made where they are still what they said',
    seed: 'opened',
    steps: [
      ...opened,
      {
        beside: [
          ...card(
            1,
            'project/running',
            { setup: { ledger: null } },
            { setup: { ledger: { copy: ['.env'], commands: ['make'], teardown: [] } } },
          ),
          ...card(2, 'althar/this-mac', { agentsAtOnce: null }, { agentsAtOnce: 16 }, true),
          ...card(3, 'project/tasks', { end: 'here', postScreenshots: false }, { end: 'ready', postScreenshots: true }),
          ...card(4, 'project/tasks', { postScreenshots: false, end: null }, { postScreenshots: true, end: 'ready' }),
        ],
      },
      pressed(1),
      pressed(2),
      pressed(3),
      pressed(4),
      pressed(4),
      ...changed,
      { call: 'UndoSettingChange', with: { itemId: `item_${'1'.repeat(32)}` } },
      ...changed,
    ],
  },
  {
    name: 'a coordinator’s changes to the skills: off at once, and on only as the person answers yes',
    seed: 'opened',
    folders: { '~/../profile/skills': { files: store() } },
    turns: {
      coordinator: [
        [
          change('althar/skills', { skills: { alpha: false } }),
          change('althar/skills', { skills: { alpha: false, beta: false } }),
          // All of them or none.
          { ...change('althar/skills', { skills: { alpha: false, gone: false } }), ...refused },
          { ...change('althar/skills', { skills: { gone: false } }), ...refused },
          { say: 'Off.' },
        ],
      ],
    },
    steps: [
      ...opened,
      said('No skills, please.'),
      goesBy,
      ...changed,
      { call: 'ListSkills', with: {} },
      { beside: card(1, 'althar/skills', { skills: { beta: false } }, { skills: { beta: true } }, true) },
      pressed(1),
      ...changed,
      { call: 'ListSkills', with: {} },
      { call: 'UndoSettingChange', with: { itemId: `item_${'1'.repeat(32)}` } },
      { call: 'ListSkills', with: {} },
      // Asked beside one that was off already: that one isn't what the card says, and its yes turns on beta alone.
      {
        beside: card(2, 'althar/skills', { skills: { beta: false } }, { skills: { beta: true } }, true, {
          skills: { alpha: false, beta: true },
        }),
      },
      pressed(2),
      ...changed,
      { call: 'ListSkills', with: {} },
    ],
  },
  {
    name: 'a coordinator’s changes to accounts, branches, Ship and the rules, each asked on a card that says first what lets agents do more',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          change('project/tasks', { onlyAccounts: { codex: ['$work.id'] } }),
          change('project/rules', { allowEverything: false, permissions: 'ask' }),
          change('project/rules', { sandboxHosts: [], sandboxCommands: ['ps'] }),
          change('project/rules', { sandboxCommands: [] }),
          asks('project/tasks', { onlyAccounts: { codex: [] } }),
          { say: 'It waits.' },
        ],
        [asks('project/tasks', { onlyAccounts: { codex: ['gone'] } }, { why: 'It is\u202e only one.' }), { say: 'It waits.' }],
        [
          asks('project/rules', {
            never: ['deploy', 'speak', 'force-push', 'many-branches', 'delete-branch', 'outside'],
            allowEverything: true,
          }),
          { say: 'It waits.' },
        ],
        [asks('althar/pull-requests', { shipRoute: { review: true, far: 'ready' } }), { say: 'It waits.' }],
        [
          { ...asks('project/tasks', { workToward: { ledger: 'nowhere' } }), ...refused },
          asks('project/tasks', { workToward: { ledger: 'next' } }),
          { say: 'It waits.' },
        ],
      ],
    },
    steps: [
      ...opened,
      { call: 'GetRepositories', with: { projectId: project }, keep: 'all' },
      { byHand: [{ git: ['branch', 'next'], at: '$all.0.path' }] },
      { call: 'AddAccount', with: { agentId: 'codex', name: 'Work' }, keep: 'work' },
      said('Tighten it.'),
      goesBy,
      ...changed,
      { call: 'GetProjectRules', with: { projectId: project } },
      answer(true),
      said('And one of its own?'),
      goesBy,
      answer(true),
      said('And the rules?'),
      goesBy,
      answer(true),
      said('And Ship?'),
      goesBy,
      answer(true),
      said('And where?'),
      goesBy,
      answer(true),
      ...changed,
    ],
  },
  {
    name: 'a task’s lead that changes settings, each change said as its own, and asks of the person as the coordinator does',
    seed: 'opened',
    turns: {
      lead: [
        [
          read('project/general'),
          change('project/general', { ink: 'olive' }),
          asks('althar/pull-requests', { postTeamReviews: true }, { why: 'They wait.' }),
          { call: 'finish_step', input: { summary: 'Olive.', built: 'The project’s colour is olive.' } },
          { say: 'Done.' },
        ],
      ],
    },
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      {
        call: 'StartTask',
        with: {
          projectId: project,
          title: 'Colour the ledger',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          repositories: ['ledger'],
        },
      } as Step,
      goesBy,
      ...changed,
      answer(true),
      ...changed,
    ],
  },
]
