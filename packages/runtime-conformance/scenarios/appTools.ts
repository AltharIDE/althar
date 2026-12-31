import type { Scenario } from '../src/index'
import { goesBy, opened, said, type Step } from './turns'

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const

/** One dot, as a PNG. */
const PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='

const MADE = { books: {}, 'books/ledger': { git: 'committed', files: { 'one.ts': 'export {}\n' } } } as const

const started: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
  {
    call: 'StartTask',
    with: { projectId: '$books.id', title: 'Round it', steps: [lead], repositories: ['ledger'] },
    keep: 'task',
    during: true,
  },
]

const asked: Step = { app: 'asked', during: true }
const refused = { refused: true } as const
const waits = { steered: 'takes' } as const

const page = (text: string) => ({ asked: 'page', value: { text } }) as const
const computer = (text: string) => ({ asked: 'computer', value: { text } }) as const

const WINDOW = '0b0a4c5e-0000-4000-8000-000000000001'
const LOOK = '0b0a4c5e-0000-4000-8000-000000000002'
const picture = { data: PNG, mimeType: 'image/png' } as const

/** What agents ask of the app that hosts their runtime: pages, and this computer's apps. */
export const appTools: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator that reads and drives the page beside it, and takes a picture of another',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'page_state' },
          { call: 'page_open', input: { url: ' localhost:5173/settings ' } },
          { call: 'page_open', input: {}, ...refused },
          { call: 'page_move', input: { move: 'reload' } },
          { call: 'page_viewport', input: { viewport: 'phone' } },
          { call: 'page_snapshot', input: { ref: '[ref=e12]' } },
          { call: 'page_screenshot', input: { full_page: true } },
          { call: 'page_logs', input: { since: 3.6, kind: 'network' } },
          { call: 'page_click', input: { selector: ' #save ', double: true } },
          { call: 'page_click', input: { selector: '#gone' }, ...refused },
          { call: 'page_hover', input: { ref: 'e1' } },
          { call: 'page_type', input: { ref: 'e2', text: 'Büch’er 🧾\n', submit: true } },
          { call: 'page_press', input: { key: ' Control+A ' } },
          { call: 'page_scroll', input: { by: -40.5 } },
          { call: 'page_select', input: { ref: 'e3', values: ['one', 'two'] } },
          { call: 'page_wait', input: { text: 'Saved', seconds: 90 } },
          { call: 'page_evaluate', input: { script: 'document.title' } },
          { call: 'page_dialog', input: { accept: false } },
          { call: 'page_state', ...refused },
          { call: 'screenshot', input: { url: 'localhost:5173', width: 90, full_page: true } },
          { call: 'screenshot', input: { url: 'https://example.test/a', selector: ' main ' } },
          { call: 'screenshot', input: { url: 'file:///etc/hosts' }, ...refused },
          { call: 'screenshot', input: { url: 'http://localhost:1/' }, ...refused },
          { say: 'It saves.' },
        ],
      ],
    },
    does: [
      page('Nothing is open.'),
      page('It is at http://localhost:5173/settings. Log mark 3.'),
      page('Reloaded.'),
      page('The viewport is a phone’s.'),
      page('- button "Save" [ref=e12]'),
      { asked: 'page', value: { text: 'The page.', picture: { png: PNG, width: 1, height: 1 } } },
      page('No requests failed. Mark 4.'),
      page('Clicked.'),
      { asked: 'page', error: 'Nothing on the page is #gone.' },
      ...['Hovered.', 'Typed.', 'Pressed.', 'Scrolled.', 'Chosen.', 'It shows.', '"Ledger"', 'Dismissed.'].map(page),
      // Neither what came of it nor why nothing did.
      { asked: 'page', value: undefined },
      { asked: 'screenshot', value: { png: PNG, width: 240, height: 1600, title: 'Ledger' } },
      { asked: 'screenshot', value: { png: PNG, width: 1, height: 1, title: '' } },
      { asked: 'screenshot', error: 'the page didn’t load' },
    ],
    steps: [...opened, said('Does it save?'), goesBy, { app: 'asked' }],
  },
  {
    name: 'a lead that uses this computer’s apps, and lets go of them, and the page of its task until it is over',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [
          { call: 'page_state' },
          { call: 'computer', input: {}, ...refused },
          { call: 'computer', input: { op: 'click', target: WINDOW, observation: LOOK }, ...refused },
          { call: 'computer', input: { op: 'status' } },
          { call: 'computer', input: { op: 'request', reason: 'Read today’s tasks' } },
          { call: 'computer', input: { op: 'launch', app: 'Ledger' } },
          { call: 'computer', input: { op: 'observe', target: WINDOW, screenshot: true } },
          { call: 'computer', input: { op: 'click', target: WINDOW, observation: LOOK, at: { x: 12, y: 40 } } },
          { call: 'computer', input: { op: 'type', target: WINDOW, observation: LOOK, text: 'made-up-for-a-test' }, ...refused },
          { call: 'computer', input: { op: 'evidence', target: WINDOW, caption: 'Today’s list' } },
          { call: 'computer', input: { op: 'evidence', target: WINDOW, caption: 'Not a picture' }, ...refused },
          { call: 'computer', input: { op: 'release' } },
          { call: 'computer', input: { op: 'request', reason: 'Look once more' } },
          { say: 'It is on the list.' },
          waits,
          { say: 'Done with it.' },
        ],
      ],
    },
    does: [
      page('Nothing is open.'),
      computer('Nothing is held.'),
      computer('The person allowed it.'),
      computer('Ledger has one window.'),
      { asked: 'computer', value: { text: 'A window.', picture } },
      computer('Clicked.'),
      { asked: 'computer', error: 'That field is secure. Leave it to the person.' },
      { asked: 'computer', value: { text: 'The window.', picture } },
      { asked: 'computer', value: { text: 'The window.', picture: { data: 'AAAA', mimeType: 'image/png' } } },
      computer('Let go.'),
      computer('The person allowed it again.'),
    ],
    leftAtWork: true,
    steps: [
      ...started,
      asked,
      { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true },
      // Its turn over, what it held goes.
      { call: 'StopTask', with: { taskId: '$task.id' }, during: true },
      { do: 'advance', ms: 5_000, during: true },
      asked,
    ],
  },
]
