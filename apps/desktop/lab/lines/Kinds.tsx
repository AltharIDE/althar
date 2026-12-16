import { LinkButton, Problem } from '@althar/ui/primitives'

import s from './Kinds.module.css'

/*
 * Every kind of small line a thread gets, and what its one line says while
 * it happens, once it is over, and where it stops on something. The words
 * are the same in every direction: a direction says where they stand.
 */

interface Said {
  readonly what: string
  /** What the runtime writes for it today: how many lines. */
  readonly today: string
  readonly now: string | null
  readonly over: string | null
  readonly stuck: readonly [words: string, ...ways: ReadonlyArray<string>] | null
}

const KINDS: ReadonlyArray<readonly [group: string, ReadonlyArray<Said>]> = [
  [
    'Getting work in',
    [
      {
        what: 'A merge',
        today: '4 lines',
        now: 'Merging #1565, its checks are running',
        over: 'Merged #1565',
        stuck: ['#1565 came back from main’s queue: 2 checks failed, and no lead is on it.', 'Have them fixed', 'Queue it again'],
      },
      {
        what: 'A release',
        today: '3 lines',
        now: 'Releasing v0.12.0, its run is building',
        over: 'Released v0.12.0',
        stuck: ['The v0.12.0 release run waits for your approval.', 'Approve'],
      },
      {
        what: 'A ship',
        today: '1 line',
        now: 'Shipping 2 commits',
        over: 'Shipped 2 commits',
        stuck: ['Couldn’t push 2 commits to #1565: the branch moved.', 'Try again'],
      },
      {
        what: 'Checks on a pull request',
        today: '4 lines',
        now: 'Fixing 2 checks on #1565',
        over: 'Fixed 2 checks',
        stuck: ['The checks on #1565 still fail after 3 fixes.', 'See them'],
      },
      {
        what: 'A conflict',
        today: '2 lines',
        now: 'Resolving a conflict with main',
        over: 'Resolved a conflict with main',
        stuck: ['The lead couldn’t resolve the conflict with main.', 'See the files'],
      },
      {
        what: 'Another errand',
        today: '2 lines',
        now: '#1566 waits for a review',
        over: 'Asked Ana to review #1566',
        stuck: ['The errand is on hold: #1566 changed since you asked.', 'Go ahead', 'Call it off'],
      },
    ],
  ],
  [
    'Keeping the agent going',
    [
      {
        what: 'A lost connection',
        today: '3 lines',
        now: 'Reconnecting to Claude, attempt 3 of 10',
        over: 'Reconnected to Claude after 2 min',
        stuck: ['Couldn’t reach Claude after 10 attempts. The work waits where it was.', 'Try again', 'Switch model'],
      },
      {
        what: 'Compacting',
        today: '1 line',
        now: 'Compacting the context',
        over: 'Compacted the context',
        stuck: ['Couldn’t compact the context, and it’s full.', 'Compact again', 'Start fresh'],
      },
      {
        what: 'A usage limit',
        today: '2 lines',
        now: 'Waiting for Claude’s limit, until 18:00',
        over: 'Waited 48 min for Claude’s limit',
        stuck: ['Every account is at its limit until 18:00.', 'Switch model'],
      },
      { what: 'A move to another model', today: '1 line', now: null, over: 'Moved to GPT-6.2 Sol at Claude’s limit', stuck: null },
      { what: 'A restart of Althar', today: '1 line', now: null, over: 'Carried on after a restart', stuck: null },
      {
        what: 'A worker',
        today: '2 lines',
        now: 'Waiting for studio to connect',
        over: 'Waited 6 min for studio',
        stuck: ['studio hasn’t connected since yesterday.', 'Run it here'],
      },
      {
        what: 'Its folder',
        today: '2 lines',
        now: 'Setting up its folder',
        over: 'Set up its folder',
        stuck: ['The setup failed: bun install exited 1.', 'See what it printed', 'Try again'],
      },
    ],
  ],
  [
    'What was changed',
    [
      { what: 'The model or effort', today: '1 line', now: null, over: 'Changed the effort to high', stuck: null },
      { what: 'A setting', today: '1 line', now: null, over: 'Set review rounds to 5', stuck: null },
      { what: 'Tasks', today: '1 line each', now: null, over: 'Started 2 tasks, held “Receipts name the bank”', stuck: null },
      { what: 'What ran without asking', today: '1 line each', now: null, over: 'Allowed 3 commands', stuck: null },
    ],
  ],
]

const STAYS: ReadonlyArray<string> = [
  'What a person wrote on a pull request, and a review’s verdict',
  'A question, a permission, a plan, or any card with a button you haven’t pressed',
  'A turn that failed, with its ways out',
  'Where you interrupted the agent',
]

export function Kinds() {
  return (
    <div className={s.sheet} data-lab-kinds>
      <div className={s.measure}>
        <h1>Every line</h1>
        <p className={s.lead}>The words are the same in every direction. A direction only says where they stand, and what they open to.</p>
        <table className={s.table}>
          <thead>
            <tr>
              <th scope="col">What it’s about</th>
              <th scope="col">While it happens</th>
              <th scope="col">Once it’s over</th>
              <th scope="col">When it hasn’t recovered, always in the open</th>
            </tr>
          </thead>
          {KINDS.map(([group, kinds]) => (
            <tbody key={group}>
              <tr>
                <th scope="rowgroup" colSpan={4} className={s.group}>
                  {group}
                </th>
              </tr>
              {kinds.map((kind) => (
                <tr key={kind.what}>
                  <th scope="row">
                    {kind.what}
                    <span>{kind.today} today</span>
                  </th>
                  <td>{kind.now}</td>
                  <td>{kind.over}</td>
                  <td>
                    {kind.stuck !== null && (
                      <>
                        <Problem as="div" size="small">
                          {kind.stuck[0]}
                        </Problem>
                        <span className={s.ways}>
                          {kind.stuck.slice(1).map((way) => (
                            <LinkButton key={way}>{way}</LinkButton>
                          ))}
                        </span>
                      </>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          ))}
        </table>
        <h2>What never folds</h2>
        <ul className={s.stays}>
          {STAYS.map((one) => (
            <li key={one}>{one}</li>
          ))}
        </ul>
      </div>
    </div>
  )
}
