import type { Scenario } from '../src/index'
import { goesOn, tells } from './finishing'
import type { Step } from './turns'

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const

const MINUTE = 60 * 1000
const DAY = 24 * 60 * MINUTE

/** A chat with no project, said to until its lead has answered. */
const chats = (title: string, keep: string): ReadonlyArray<Step> => [
  {
    call: 'StartTask',
    with: { projectId: '$computer.chats.projectId', title, description: title, steps: [lead], repositories: [], chat: true },
    keep,
    during: true,
  } as Step,
  ...goesOn(6),
]

/** What the person sees of the computer's chats. */
const looked: ReadonlyArray<Step> = [
  { call: 'GetMachine' },
  { call: 'ListProjects' },
  { call: 'GetHome' },
  { call: 'GetPins', with: { projectId: '$computer.chats.projectId' } },
  { call: 'ListTasks', with: { projectId: '$computer.chats.projectId' } },
]

/** The person's chats with no project, on their own computer. */
export const computerChats: ReadonlyArray<Scenario> = [
  {
    name: 'chats with no project: never on a board, put away once quiet a week but for one pinned, and back when written to',
    seed: 'empty',
    // Offered none of the tools a lead is known by, the fake agent plays a chat's lead as a helper.
    turns: { helper: [[{ say: 'One.' }], [{ say: 'Two.' }], [{ say: 'Three.' }], [{ say: 'Back again.' }]] },
    steps: [
      { call: 'GetMachine', keep: 'computer' },
      ...chats('Quiet', 'task'),
      ...chats('Pinned', 'pinned'),
      { call: 'PinTask', with: { taskId: '$pinned.id', pinned: true } },
      { call: 'ShelveTask', with: { taskId: '$task.id', shelf: null }, refused: true },
      {
        call: 'StartTask',
        with: { projectId: '$computer.chats.projectId', title: 'Build it', steps: [lead], repositories: [] },
        refused: true,
      },
      // Quiet for a day: neither goes.
      { do: 'advance', ms: DAY },
      { do: 'tick', loop: 'ComputerChats.archive' },
      // Nor a minute short of the week; just past it one is put away, and only then is its folder swept, each round by itself.
      { do: 'advance', ms: 6 * DAY - MINUTE },
      { do: 'advance', ms: 2 * MINUTE },
      { do: 'tick', loop: 'ComputerChats.archive' },
      { do: 'advance', ms: 5 * MINUTE },
      ...chats('Recent', 'recent'),
      { do: 'tick', loop: 'ComputerChats.archive' },
      ...looked,
      // Its agent gone, and its folder with it, the window starts one as it sends.
      tells('Still there?'),
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'claude-code' }, during: true },
      ...goesOn(6),
      { do: 'tick', loop: 'ComputerChats.archive' },
      ...looked,
      { relaunch: 'quit' },
      ...looked,
    ],
  },
]
