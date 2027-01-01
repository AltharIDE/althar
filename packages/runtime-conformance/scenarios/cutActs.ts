import type { Scenario } from '../src/index'
import { answers as yesOrNo, card } from './asked'
import { type Cut, cut, FACTS } from './cutElsewhere'
import { goesOn, looked, MADE, reports, under } from './finishing'
import { atWork, folders } from './pushes'
import { answers, goesTo, held, reads } from './questions'
import type { Step } from './turns'

const shown: Step = { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true }
const during = (steps: ReadonlyArray<Step>): ReadonlyArray<Step> => steps.map((step) => ({ ...step, during: true }) as Step)
const factOf = (type: string): Cut => ({ ...FACTS, when: `NEW.type = '${type}'` })
const ends = [reports(), { say: 'All of it is in.' }] as const

/** What a task asks of the person and what they do with it, each but for one write, and pressed again. */
export const cutActs: ReadonlyArray<Scenario> = [
  {
    name: 'a lead’s question answered but for one write, and answered again: it carries on with the answer, once',
    seed: 'opened',
    compared: ['database › attention_requests ', 'database › decisions ', 'database › user_inputs ', 'database › node_attempts ', 'disk ›'],
    folders: MADE,
    turns: { lead: [[{ question: true }], ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Which database?'),
      ...goesOn(1),
      ...during(cut(answers(['sqlite']), FACTS, [shown])),
      ...reads('All of it is in.'),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a step held for its reset handed on but for one write, and handed on again',
    seed: 'opened',
    compared: ['answers ›', 'database ›', 'disk ›'],
    folders: MADE,
    turns: { lead: [[{ say: 'Reading.' }, { fail: 'usage-limit' }], ends] },
    steps: [
      ...held,
      ...during(cut(goesTo('codex'), factOf('node_attempt.admitted'), [shown])),
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'the coordinator’s card asking to stop a task, answered but for one write, and answered again',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { beside: [card('1', 101, '$task.id'), card('2', 102, '$task.id')] },
      ...cut({ call: 'AnswerTaskAsk', with: yesOrNo('1', false) }, FACTS, [shown]),
      ...cut({ call: 'AnswerTaskAsk', with: yesOrNo('2', true) }, FACTS, [shown]),
      { call: 'GetCoordinator', with: { projectId: '$project.id' } },
    ],
  },
]
