import type { Scenario } from '../src/scenario/scenario'
import { MADE, reports, under } from './finishing'
import { coordinator, goesBy, opened, said, usageTold } from './turns'

/*
 * What reaches the person outside the window (`WatchAttention`): how many things wait and whether work runs, as a watch
 * begins; a nudge as something comes to need them, said once; and both again as they change.
 */

/** Listened to from here on, until it says this. */
const hears = (until: string, name: string) => ({ call: 'WatchAttention', until, unanswered: name }) as const
const NUDGE = '"_tag":"Nudge"'

/** How things stand, as a watch that begins now is told. */
const stands = (count: number, working: boolean) =>
  [
    { call: 'WatchAttention', until: `"count":${count}`, during: true },
    { call: 'WatchAttention', until: `"working":${working}`, during: true },
  ] as const

export const attention: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator’s question, told to the person outside the window once, with how many things wait and whether work runs',
    seed: 'opened',
    turns: { coordinator: [[{ question: true }, { say: 'As you say.' }], [{ question: true }]] },
    steps: [
      ...opened,
      ...stands(0, false),
      said('Which database?'),
      hears(NUDGE, 'nudge'),
      hears('"count":1', 'waits'),
      hears('"working":true', 'works'),
      goesBy,
      { answered: 'nudge' },
      { answered: 'waits' },
      { answered: 'works' },
      ...stands(1, true),
      hears('"count":0', 'answered'),
      hears('"working":false', 'rests'),
      { call: 'AnswerQuestion', with: { attentionId: '$last.asking', answers: { database: { values: ['sqlite'] } } } },
      { answered: 'answered' },
      { answered: 'rests' },
      // Another like it is a thing of its own.
      said('And for the tests?'),
      hears(NUDGE, 'again'),
      goesBy,
      { answered: 'again' },
      { call: 'StopSession', with: { threadId: coordinator } },
      // Stopped, the agent's question is still the person's to see.
      ...stands(1, false),
    ],
  },
  {
    name: 'a task that asks to run a command and is then ready, each told to the person outside the window as it comes',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ run: 'npm publish --tag made-up-for-a-test' }, reports(), { say: 'All of it is in.' }]] },
    steps: [
      ...under(['ledger']).slice(0, 2),
      hears(NUDGE, 'asks'),
      ...under(['ledger']).slice(2),
      { answered: 'asks' },
      ...stands(1, true),
      hears(NUDGE, 'ready'),
      { call: 'Answer', with: { attentionId: '$last.asked', decision: 'allow' }, during: true },
      { answered: 'ready' },
      ...stands(1, false),
      { call: 'GetHome' },
      ...usageTold,
    ],
  },
]
