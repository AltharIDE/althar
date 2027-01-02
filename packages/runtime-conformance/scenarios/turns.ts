import type { Scenario } from '../src/index'
import { folders as hosted, started } from './pushes'
import { programs } from './tools'

/** What is said to a project's coordinator, and what becomes of its turns. */
export const coordinator = '$listed.projects.1.coordinatorThreadId'

/** One dot, as a PNG. */
export const DOT_PICTURE = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='

export type Step = Scenario['steps'][number]

/** A project's coordinator, its thread watched. */
export const opened: ReadonlyArray<Step> = [{ call: 'ListProjects', keep: 'listed' }, { watch: [coordinator] }]

/**
 * The card of its task that was set aside, said once already as it moves: the TypeScript says one nothing moved yet once more
 * as a thread first opens on it, as it was.
 */
export const cardSaid: ReadonlyArray<Step> = [
  { call: 'GetBoard', with: { projectId: '$listed.projects.1.id' }, keep: 'board' },
  { call: 'RenameTask', with: { taskId: '$board.tasks.2.taskId', title: 'Import the old ledger' } },
]

export const said = (body: string): Step => ({ call: 'Send', with: { threadId: coordinator, body, disposition: 'after_current' } })

/** Said while a turn runs, which goes on. */
export const saidMeanwhile = (body: string, disposition: 'after_current' | 'interrupt_and_continue' = 'after_current'): Step => ({
  call: 'Send',
  with: { threadId: coordinator, body, disposition },
  during: true,
})

/** A minute goes by: what was said is a turn, and that turn ends. */
export const goesBy: Step = { do: 'advance', ms: 60_000 }

/** A minute goes by, and the turn that began waits for words. */
export const works: Step = { do: 'advance', ms: 60_000, during: true }

/** Said to the coordinator of a project of one repository on the harness's GitHub, past the time its copies are taken for fresh, and its turn. */
const saidLater = (body: string): ReadonlyArray<Step> => [
  { do: 'advance', ms: 20 * 60_000 },
  { call: 'Send', with: { threadId: '$project.coordinatorThreadId', body, disposition: 'after_current' } },
  goesBy,
]

/** The harness's GitHub, where the person's own git reaches it: a commit of theirs there. */
const theirs = (file: string): Step => ({
  byHand: [
    { write: `$made.api/${file}`, text: `${file}\n` },
    { git: ['add', '-A'], at: '$made.api' },
    { git: ['commit', '-q', '-m', file], at: '$made.api' },
    { git: ['push', '-q', 'origin', 'main'], at: '$made.api' },
  ],
})

/** What usage data the app was told of all this, once the record's last changes were read. */
export const usageTold: ReadonlyArray<Step> = [{ do: 'advance', ms: 1_000 }, { app: 'told' }]

/** A person's messages, an agent's turns and what stops one, on the thread every project has. */
export const turns: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator told something, which answers',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'Amounts are in cents.' }], [{ uses: 'Read ledger.md' }, { say: 'They still are.' }]] },
    steps: [
      ...opened,
      said('What are amounts in?'),
      goesBy,
      said('Are they still?'),
      goesBy,
      { call: 'StopSession', with: { threadId: coordinator } },
      { call: 'StopSession', with: { threadId: coordinator }, refused: true },
    ],
  },
  {
    name: 'an undo of a coordinator’s turn, and of a message that isn’t there, refused',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'Amounts are in cents.' }], [{ say: 'They still are.' }]] },
    steps: [
      ...opened,
      said('What are amounts in?'),
      goesBy,
      { call: 'UndoTurn', with: { itemId: '$last.said' }, refused: true },
      { call: 'UndoTurn', with: { itemId: 'item_missing' }, refused: true },
      said('Are they still?'),
      goesBy,
    ],
  },
  {
    name: 'how hard this computer works, and whose work an agent on it is',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'Reading.' }, { steered: 'takes' }]] },
    steps: [
      { call: 'GetLoad' },
      ...opened,
      said('Look at the ledger'),
      works,
      { call: 'GetLoad', during: true },
      { call: 'Interrupt', with: { threadId: coordinator } },
      goesBy,
    ],
  },
  {
    name: 'what is said while an agent works, queued, taken back and said now',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'Reading.' }, { steered: 'takes' }, { say: 'And the tests.' }], [{ say: 'Rounded.' }]] },
    steps: [
      ...opened,
      said('Look at the ledger'),
      works,
      saidMeanwhile('Then round it'),
      saidMeanwhile('Forget the tests'),
      { call: 'TakeBack', with: { itemId: '$last.said' }, during: true },
      saidMeanwhile('Look at the tests too', 'interrupt_and_continue'),
      goesBy,
    ],
  },
  {
    name: 'what is said now to an agent that takes no words in a turn, which stops it for the next',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'Reading.' }, { steered: 'refuses' }, { say: 'And on.' }], [{ say: 'The tests, then.' }]] },
    steps: [...opened, said('Look at the ledger'), works, saidMeanwhile('Look at the tests', 'interrupt_and_continue'), goesBy, goesBy],
  },
  {
    name: 'a turn stopped in the middle, and its session',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ say: 'Reading.' }, { steered: 'takes' }],
        [{ say: 'The tests.' }],
        [{ say: 'Reading on.' }, { steered: 'takes' }],
        [{ say: 'Done.' }],
      ],
    },
    steps: [
      ...opened,
      { call: 'Interrupt', with: { threadId: coordinator }, refused: true },
      said('Look at the ledger'),
      works,
      saidMeanwhile('And after that, the tests'),
      { call: 'Interrupt', with: { threadId: coordinator } },
      goesBy,
      said('Go on'),
      works,
      { call: 'StopSession', with: { threadId: coordinator } },
      { call: 'TryAgain', with: { threadId: coordinator } },
      goesBy,
      said('Where were we?'),
      goesBy,
    ],
  },
  {
    name: 'a stop before the turn it is for has begun, whose words wait for the person’s next',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'Amounts are in cents.' }], [{ say: 'Rounded, and tested.' }]] },
    steps: [
      ...opened,
      said('What are amounts in?'),
      goesBy,
      said('Round them'),
      { call: 'Interrupt', with: { threadId: coordinator } },
      goesBy,
      goesBy,
      said('And test it'),
      goesBy,
    ],
  },
  {
    name: 'what a coordinator asks to run, allowed once, refused with a reason, and refused for good',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ run: 'npm publish' }, { say: 'Published.' }],
        [{ run: 'npm publish', refused: true }, { say: 'Not published.' }],
        [{ run: 'npm publish', refused: true }, { say: 'Not this time either.' }],
        [{ run: 'npm publish', refused: true }, { say: 'Never.' }],
        [{ say: 'I carried on.' }],
      ],
    },
    steps: [
      ...opened,
      said('Publish it'),
      goesBy,
      { call: 'GetHome' },
      { call: 'Answer', with: { attentionId: '$last.asked', decision: 'allow' }, keep: 'answered' },
      said('Again'),
      goesBy,
      { call: 'Answer', with: { attentionId: '$last.asked', decision: 'reject', reason: 'The notes are not written.' } },
      said('And again'),
      goesBy,
      { call: 'Answer', with: { attentionId: '$last.asked', decision: 'reject', always: 'exact' } },
      said('Once more'),
      goesBy,
      { call: 'Answer', with: { attentionId: 'attn_missing', decision: 'allow' }, refused: true },
    ],
  },
  {
    name: 'a stop while an agent waits for an answer, which takes the question back',
    seed: 'opened',
    turns: { coordinator: [[{ run: 'npm publish', refused: true }], [{ say: 'As you say.' }]] },
    steps: [...opened, said('Publish it'), goesBy, { call: 'Interrupt', with: { threadId: coordinator } }, said('Leave it'), goesBy],
  },
  {
    name: 'a quit between turns and in one, each carried on by the next launch',
    seed: 'opened',
    turns: {
      coordinator: [[{ say: 'Amounts are in cents.' }], [{ say: 'Reading.' }, { steered: 'takes' }], [{ say: 'As I was saying.' }]],
    },
    steps: [
      ...opened,
      said('What are amounts in?'),
      goesBy,
      { relaunch: 'quit' },
      said('Read it again'),
      works,
      saidMeanwhile('Then the tests'),
      { relaunch: 'quit' },
      goesBy,
      goesBy,
    ],
  },
  {
    name: 'a crash in the middle of a turn, whose words go once',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'Reading.' }, { steered: 'takes' }], [{ say: 'The tests.' }], [{ say: 'The ledger again.' }]] },
    steps: [
      ...opened,
      said('Look at the ledger'),
      works,
      saidMeanwhile('Then the tests'),
      { relaunch: 'crash' },
      goesBy,
      goesBy,
      said('And the ledger'),
      goesBy,
    ],
  },
  {
    // It says nothing first: whether words were written once or twice as it dies is a matter of time, on either runtime.
    name: 'an agent that dies in a turn, tried again',
    seed: 'opened',
    turns: { coordinator: [[{ fail: 'gone' }], [{ say: 'Back.' }], [{ fail: 'service' }], [{ say: 'It answers.' }]] },
    steps: [
      ...opened,
      said('Look at the ledger'),
      goesBy,
      { call: 'TryAgain', with: { threadId: coordinator } },
      goesBy,
      { call: 'TryAgain', with: { threadId: coordinator }, refused: true },
      said('And the tests'),
      goesBy,
      { call: 'TryAgain', with: { threadId: coordinator } },
      goesBy,
    ],
  },
  {
    name: 'an agent signed out, which the person tries again once it is signed in',
    seed: 'opened',
    turns: { coordinator: [[{ fail: 'signed-out' }], [{ say: 'Signed in.' }]] },
    steps: [...opened, said('Look at the ledger'), goesBy, { call: 'TryAgain', with: { threadId: coordinator } }, goesBy],
  },
  {
    name: 'a coordinator started by hand on an agent, its context compacted',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'Here.' }], [{ say: 'Shorter.' }]] },
    steps: [
      ...opened,
      { call: 'CompactContext', with: { threadId: coordinator }, refused: true },
      { call: 'StartSession', with: { threadId: coordinator, agentId: 'no-such-agent' }, refused: true },
      { call: 'StartSession', with: { threadId: coordinator, agentId: 'codex' } },
      { call: 'StartSession', with: { threadId: coordinator, agentId: 'claude-code' }, refused: true },
      goesBy,
      said('Are you there?'),
      goesBy,
      { call: 'CompactContext', with: { threadId: coordinator } },
      goesBy,
    ],
  },
  {
    name: 'a coordinator let go of as it rests, which starts again on what is said next',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'Amounts are in cents.' }], [{ say: 'They still are.' }]] },
    steps: [
      ...opened,
      said('What are amounts in?'),
      goesBy,
      { do: 'advance', ms: 29 * 60_000 },
      { call: 'GetHome' },
      { do: 'advance', ms: 3 * 60_000 },
      { call: 'GetHome' },
      said('Are they still?'),
      goesBy,
    ],
  },
  {
    name: 'a coordinator that shows no sign of work, told to carry on',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'Reading.' }, { steered: 'takes' }], [{ say: 'They are in cents.' }]] },
    // Looked at as time goes: a clock moved on at once reads as a computer that slept, when nothing stalls.
    steps: [...opened, said('What are amounts in?'), works, ...Array.from({ length: 11 }, () => works), goesBy, { call: 'GetHome' }],
  },
  {
    name: 'a command a coordinator leaves running past its turn, which goes with its session',
    seed: 'opened',
    turns: { coordinator: [[{ serve: true }, { say: 'It runs.' }], [{ say: 'It still does.' }]] },
    steps: [...opened, said('Serve it'), goesBy, said('Does it run?'), goesBy, { call: 'StopSession', with: { threadId: coordinator } }],
  },
  {
    name: 'a command a coordinator left running, read and stopped by the person',
    seed: 'opened',
    turns: { coordinator: [[{ serve: true }, { say: 'It runs.' }]] },
    steps: [
      ...opened,
      ...cardSaid,
      said('Serve it'),
      goesBy,
      { call: 'ReadBackgroundOutput', with: { threadId: coordinator, id: 'bg-1' } },
      { call: 'ReadBackgroundOutput', with: { threadId: coordinator, id: 'bg-2' }, refused: true },
      { call: 'GetCoordinator', with: { projectId: '$listed.projects.1.id' } },
      // Only one that ended is cleared.
      { call: 'ClearBackground', with: { threadId: coordinator, id: 'bg-1' } },
      { call: 'ReadBackgroundOutput', with: { threadId: coordinator, id: 'bg-1' } },
      { call: 'StopBackground', with: { threadId: coordinator, id: 'bg-1' } },
      { call: 'ReadBackgroundOutput', with: { threadId: coordinator, id: 'bg-1' }, refused: true },
      { call: 'StopBackground', with: { threadId: coordinator, id: 'bg-1' } },
      { call: 'StopBackground', with: { threadId: 'thr_missing', id: 'bg-1' } },
      { call: 'GetCoordinator', with: { projectId: '$listed.projects.1.id' } },
    ],
  },
  {
    name: 'a coordinator’s conversation forgotten, with its session, and with what waits for the next',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'Amounts are in cents.' }], [{ say: 'Good morning.' }]] },
    steps: [
      ...opened,
      ...cardSaid,
      { call: 'ListAgentCommands', with: { threadId: coordinator, agentId: 'codex' } },
      // Nothing said, there is nothing to forget.
      { call: 'ForgetConversation', with: { threadId: coordinator } },
      said('What are amounts in?'),
      goesBy,
      { call: 'GetCoordinator', with: { projectId: '$listed.projects.1.id' } },
      { call: 'ForgetConversation', with: { threadId: coordinator } },
      { call: 'GetCoordinator', with: { projectId: '$listed.projects.1.id' } },
      said('Hello'),
      goesBy,
      { call: 'GetCoordinator', with: { projectId: '$listed.projects.1.id', limit: 2 } },
      { call: 'GetCoordinator', with: { projectId: 'proj_missing' }, refused: true },
      { call: 'ListAgentCommands', with: { threadId: coordinator, agentId: 'codex' } },
      { call: 'ListAgentCommands', with: { threadId: coordinator, agentId: 'claude-code' } },
      { call: 'ForgetConversation', with: { threadId: '$listed.projects.0.coordinatorThreadId' } },
      { call: 'ForgetConversation', with: { threadId: 'thr_missing' }, refused: true },
    ],
  },
  {
    // With no turns written, the fake plays the scenario its prompt names.
    name: 'what a coordinator asks the person, answered as it waits, and once it has gone',
    seed: 'opened',
    steps: [
      ...opened,
      said('Hello'),
      goesBy,
      said('question'),
      goesBy,
      { call: 'GetHome' },
      { call: 'AnswerQuestion', with: { attentionId: '$last.asked', answers: {} }, refused: true },
      {
        call: 'AnswerQuestion',
        with: { attentionId: '$last.asked', answers: { database: { values: ['sqlite'], words: 'One file is enough.' } } },
      },
      goesBy,
      said('question'),
      goesBy,
      { relaunch: 'quit' },
      { call: 'AnswerQuestion', with: { attentionId: '$last.asked', answers: { database: { values: ['postgres'] } } } },
      goesBy,
      { call: 'AnswerQuestion', with: { attentionId: 'attn_missing', answers: {} }, refused: true },
    ],
  },
  {
    name: 'pictures, files and folders sent to a coordinator, with words and without',
    seed: 'opened',
    folders: { plans: { files: { 'one.md': 'One\n', 'deep/two.md': 'Two\n' } } },
    turns: { coordinator: [[{ say: 'A small picture.' }], [{ say: 'Two plans.' }]] },
    steps: [
      ...opened,
      {
        call: 'Send',
        with: {
          threadId: coordinator,
          body: 'What is this?',
          disposition: 'after_current',
          images: [{ data: DOT_PICTURE, name: 'dot.png' }],
          dictated: true,
        },
      },
      goesBy,
      { call: 'GrantWorkspaceFolder', with: { path: '$made.plans' }, keep: 'plans' },
      { call: 'Send', with: { threadId: coordinator, body: '', disposition: 'after_current', files: [{ grant: '$plans.grant' }] } },
      goesBy,
      {
        call: 'Send',
        with: {
          threadId: coordinator,
          body: 'Not a picture',
          disposition: 'after_current',
          images: [{ data: 'bm90IG9uZQ==', name: null }],
        },
        refused: true,
      },
      {
        call: 'Send',
        with: { threadId: coordinator, body: 'Nor a file', disposition: 'after_current', files: [{ grant: 'grant_no_such' }] },
        refused: true,
      },
    ],
  },
  {
    name: 'a coordinator that calls Althar’s tools, each answered or refused, and kept in its thread',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'read_turn' },
          { call: 'list_notes' },
          { call: 'list_automations' },
          { call: 'canvas_list', input: { archived: true } },
          { call: 'canvas_read', input: { name: 'no-such-canvas' }, refused: true },
          { call: 'canvas_read', input: {}, refused: true },
          { say: 'That is all there is.' },
        ],
      ],
    },
    steps: [...opened, said('What do you know?'), goesBy],
  },
  {
    name: 'a coordinator given the server ticked for it, which goes as its project is removed',
    seed: 'opened',
    folders: {
      ...programs,
      '~': {
        files: { '.claude.json': `${JSON.stringify({ mcpServers: { docs: { type: 'http', url: 'https://docs.example/mcp' } } })}\n` },
      },
    },
    turns: { coordinator: [[{ say: 'I have your docs.' }], [{ say: 'Reading.' }, { steered: 'takes' }]] },
    steps: [
      ...opened,
      { call: 'CheckSetup', with: {} },
      { call: 'SetToolRoles', with: { kind: 'server', name: 'docs', roles: ['coordinator'], projectId: null } },
      said('What are you given?'),
      goesBy,
      said('Look at the ledger'),
      works,
      { call: 'RemoveProject', with: { projectId: '$listed.projects.1.id' } },
      { do: 'advance', ms: 6000 },
      { call: 'GetHome' },
    ],
  },
  {
    name: 'a coordinator whose copy’s host answers, then the person’s git alone not, then never, then again: told once as of when it is',
    folders: hosted,
    turns: { coordinator: Array.from({ length: 6 }, () => [{ say: 'Read.' }]) },
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
      { watch: ['$project.coordinatorThreadId'] },
      {
        byHand: [
          ...started,
          { git: ['config', 'include.path', 'reached'], at: '$made.api' },
          { write: '$made.api/.git/reached', text: '[url "<run>/folders/kestrel"]\n\tinsteadOf = https://github.test/kestrel/api.git\n' },
        ],
      },
      { call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' } },
      ...saidLater('Hello.'),
      theirs('one.txt'),
      ...saidLater('Is one there?'),
      // The person's git reaches it no more, and Althar's own sign-in does.
      theirs('two.txt'),
      { byHand: [{ erase: '$made.api/.git/reached' }] },
      ...saidLater('Is two there?'),
      // Nor does that.
      { byHand: [{ move: '$made.kestrel', to: '$made.api/../away' }] },
      ...saidLater('And now?'),
      ...saidLater('And still?'),
      { byHand: [{ move: '$made.api/../away', to: '$made.kestrel' }] },
      ...saidLater('And again?'),
    ],
  },
]
