import {
  Board,
  BoardCard,
  BoardColumn,
  type BoardFolds,
  BoardList,
  BranchChip,
  Fact,
  NextRow,
  PullChip,
  SettledRow,
} from '@althar/ui/board'
import { ProjectHeader } from '@althar/ui/chrome'
import { ModelPick } from '@althar/ui/composer'
import { type LaunchPick, type LaunchStep, TaskLaunch, TaskMark } from '@althar/ui/coordinator'
import { BoardLane, HalftoneMark, Outcome, Room, TaskKind, TaskStatus, Wait } from '@althar/ui/foundations'
import { IconButton, type ModelInfo, NextStep, trackOf } from '@althar/ui/primitives'
import { Prose, Turn, WorkedFor, You } from '@althar/ui/thread'
import { useRef } from 'react'

import { useMarks } from '../bodies/kit/loop'
import { button, Pointer } from '../bodies/kit/Pointer'
import { PHONE_WINDOW, Shot } from '../bodies/kit/Shot'
import { Tabs } from '../bodies/kit/Tabs'
import { Typed, typing, Typing, typed, useGlide } from '../bodies/kit/Typing'
import { CODEX, MARKED, OPUS, READY_TWO_REPOS, SETTLED } from '../bodies/kit/world'
import s from './CalmProject.module.css'

/*
 * PROTOTYPE (heroLab): a project's home at work, quieter than the carousel's
 * (bodies/desktop/AtWork), drawn as the app draws it now: the window's tabs
 * and the project's header, the coordinator's conversation, and the board
 * beside it with Up next folded to its rail. One thing moves. You ask, the
 * coordinator answers with a plan (no estimate, no countdown: Start), you
 * start it, and the task is the only card running; it goes on to review,
 * comes to you ready to merge, is merged, and settles. Each move between
 * lanes is the board's own (ListMotion travels a card by its `data-move`).
 * Then it fades and starts over (kit/loop.ts).
 *
 * `lead` and `reviewer`: who the plan puts on the work, so the hero can let
 * the reader pick the agent.
 */

const none = () => {}

const TASK = '432'
const TITLE = 'Fix the VAT rate on EU invoice PDFs'
const ASK = 'EU customers see the wrong VAT rate on their invoice PDFs. Can you fix it?'
const said = (lead: ModelInfo, reviewer: ModelInfo) =>
  `One task. ${lead.short} fixes the rate lookup and adds a test for each EU country, and ${reviewer.short} reviews it.`

const ASK_RATE = 64
const REPLY_RATE = 90
const GLIDE = 600
const PRESSING = 150

/** When each thing happens, in ms into the story. */
const TYPE_FROM = 500
const SEND_GO = TYPE_FROM + typing(ASK, ASK_RATE) + 200
const SEND = SEND_GO + GLIDE
const SENT = SEND + PRESSING
const REPLY = SENT + 450
/** The reply's words are the longest the agents' names make them, so the plan comes at the same moment whoever leads. */
const PLAN = REPLY + typing(said(OPUS, CODEX), REPLY_RATE) + 500
const START_GO = PLAN + 1700
const START = START_GO + GLIDE
const STARTED = START + PRESSING
const REVIEW = STARTED + 2700
const READY = REVIEW + 2700
const MERGE_GO = READY + 1400
const MERGE = MERGE_GO + GLIDE
const MERGING = MERGE + PRESSING
const MERGED = MERGING + 900
const SETTLE = MERGED + 700
export const CALM_STORY = SETTLE + 1900
/** Still (motion reduced, or `?t=`): the task in review, the one card running. */
const STILL = REVIEW + 400

const MARKS = [SEND_GO, SEND, SENT, REPLY, PLAN, START_GO, START, STARTED, REVIEW, READY, MERGE_GO, MERGE, MERGING, MERGED, SETTLE]

const FOLDS: BoardFolds = { collapsed: [BoardLane.Next], opened: [] }

/** What waits in Up next, folded to its rail: only its count shows. */
const NEXT = [
  { title: 'Upgrade the Stripe SDK to v18', reason: 'Starts when an agent is free' },
  { title: 'Paginate the customers endpoint', reason: 'Starts when an agent is free' },
]

/** The one card in Needs you at rest: a question, said plainly, nothing to choose on the card. */
const QUESTION = {
  status: TaskStatus.Yours,
  word: 'Question',
  kind: TaskKind.Change,
  at: '4m',
  title: 'Rate-limit the public API',
  why: 'Per API key, or per account?',
} as const

const TALLY = MARKED.find((p) => p.id === 'tally') ?? MARKED[0]!
const HOST = READY_TWO_REPOS.host ? { host: READY_TWO_REPOS.host } : {}

/** A step's agent, in the composer's own picker, as the plan card shows it. */
const picker = ({ agent, owner, onOpenChange }: LaunchPick) => (
  <ModelPick
    variant="field"
    placement="below"
    owner={owner}
    model={agent}
    pinned={[]}
    effort="High"
    defaultEffort="High"
    onChange={none}
    onEffort={none}
    onOpenChange={onOpenChange}
  />
)

/** The task's card on the board at `ms`: running and implementing, in review, ready to merge, merging, merged. */
function card(ms: number) {
  const common = { 'data-move': TASK, kind: TaskKind.Change, title: TITLE } as const
  if (ms < REVIEW)
    return (
      <BoardCard
        {...common}
        status={TaskStatus.Running}
        word="Implement"
        at="1m"
        track={trackOf(['Implement', 'Review'], 0)}
        object={<BranchChip name="tally/eu-vat-rate" add={38} del={6} />}
      />
    )
  if (ms < READY)
    return (
      <BoardCard
        {...common}
        status={TaskStatus.Running}
        word="Review"
        at="4m"
        track={trackOf(['Implement', 'Review'], 1)}
        object={<PullChip {...HOST} repo="tally-api" number={1193} add={64} del={9} />}
      />
    )
  return (
    <BoardCard
      {...common}
      status={TaskStatus.Yours}
      word="Ready to merge"
      at="just now"
      object={<PullChip {...HOST} repo="tally-api" number={1193} add={64} del={9} />}
      foot={<Fact icon="check">Checks passed</Fact>}
      merge={ms >= MERGED ? 'merged' : ms >= MERGING ? 'merging' : 'ready'}
      next={
        <NextStep signal onPress={none} label="Merge">
          Merge
        </NextStep>
      }
    />
  )
}

/** Where the pointer is aimed at `ms`, and whether it presses. */
function pointerAt(ms: number) {
  const pressing = (at: number) => ms >= at && ms < at + PRESSING
  if (ms < SEND_GO) return { aim: 'textarea', press: false }
  if (ms < START_GO) return { aim: button('Send'), press: pressing(SEND) }
  if (ms < STARTED + 300) return { aim: button('Start'), press: pressing(START) }
  if (ms < MERGE_GO) return { aim: null, press: false }
  if (ms < SETTLE) return { aim: button('Merge'), press: pressing(MERGE) }
  return { aim: null, press: false }
}

/** What is in the composer at `ms`: the ask, typed, until it is sent. */
const composing = (ms: number) => (ms < SENT ? typed(ASK, ms, TYPE_FROM, ASK_RATE) : '')

const LABEL =
  'A project in Althar: asked to fix the VAT rate on EU invoices, the coordinator answers with a plan; started, the task is the one card running on the board beside it, goes to review, comes to you ready to merge, and settles merged'

export function CalmProject({
  active = true,
  lead = OPUS,
  reviewer = CODEX,
}: {
  active?: boolean
  lead?: ModelInfo
  reviewer?: ModelInfo
}) {
  const box = useRef<HTMLDivElement>(null)
  const list = useRef<HTMLDivElement>(null)
  const [ms, read] = useMarks(box, CALM_STORY, STILL, MARKS, active)
  useGlide(list)
  const steps: LaunchStep[] = [
    { id: 'impl', label: 'Implement', agents: [lead], fixed: 'the lead' },
    { id: 'review', label: 'Review', agents: [reviewer], optional: true },
  ]
  const lane = ms < STARTED ? null : ms < READY ? BoardLane.Running : ms < SETTLE ? BoardLane.Yours : BoardLane.Settled
  const pointer = pointerAt(ms)
  const settled = SETTLED.filter((x) => x.outcome === Outcome.Merged || x.outcome === Outcome.Answered)
  return (
    <div ref={box} className={s.wrap}>
      <Shot w={1440} h={780} whole={PHONE_WINDOW} fill={{ tablet: { x: 0, y: 0, w: 1100 } }} label={LABEL} frame={s.frame}>
        <div className={s.window}>
          <Tabs current="tally" end={<IconButton icon="gear" label="Settings" size="small" />} />
          <ProjectHeader
            name="Tally"
            seed="tally"
            ink={TALLY.ink}
            yours={lane === BoardLane.Yours ? 2 : 1}
            onYours={none}
            inProgress={lane === BoardLane.Running ? 1 : 0}
            room={Room.Both}
            onRoom={none}
          />
          {/* What fades as its story starts over (loop.ts): the rooms, not the window's bars. */}
          <div className={s.rooms} data-fade="">
            <div className={s.talk}>
              <div className={s.thread}>
                <div ref={list} className={s.list}>
                  {ms >= SENT && (
                    <You className={s.sent} at="10:51">
                      {ASK}
                    </You>
                  )}
                  {ms >= REPLY && (
                    <Turn voice="Coordinator" mark={<HalftoneMark size={15} rise={false} />} at="10:51" className={s.arrive}>
                      <WorkedFor took="9s" />
                      <Prose>
                        <Typed text={said(lead, reviewer)} from={REPLY} rate={REPLY_RATE} read={read} active={active} />
                      </Prose>
                    </Turn>
                  )}
                  {ms >= PLAN && ms < STARTED && (
                    <div className={s.arrive}>
                      <TaskLaunch
                        task={TASK}
                        title={TITLE}
                        project="Tally"
                        preset="Change"
                        steps={steps}
                        picker={picker}
                        held
                        text={{ held: '' }}
                        onStart={none}
                      />
                    </div>
                  )}
                  {ms >= STARTED && (
                    <TaskMark
                      task={TASK}
                      verb="started"
                      at="10:52"
                      steps={['Implement', 'Review']}
                      step={ms < REVIEW ? 0 : 1}
                      now={ms < REVIEW ? 'Implement' : ms < READY ? 'Review' : ms < SETTLE ? 'Ready to merge' : 'Merged'}
                      last
                      onJump={none}
                    />
                  )}
                </div>
              </div>
              <div className={s.composer}>
                <Typing composing={composing} read={read} active={active} placeholder="Tell the coordinator something" />
              </div>
            </div>
            <div className={s.board}>
              <Board label="Tally’s work" folds={FOLDS} onFoldsChange={none}>
                <BoardColumn lane={BoardLane.Next} count={NEXT.length}>
                  <BoardList>
                    {NEXT.map((row, i) => (
                      <NextRow
                        key={row.title}
                        place={i + 1}
                        task=""
                        text={{ task: () => '' }}
                        title={row.title}
                        wait={Wait.Workers}
                        reason={row.reason}
                        onOpen={none}
                      />
                    ))}
                  </BoardList>
                </BoardColumn>
                <BoardColumn lane={BoardLane.Running} count={lane === BoardLane.Running ? 1 : 0} filled={lane === BoardLane.Running}>
                  {lane === BoardLane.Running && card(ms)}
                </BoardColumn>
                <BoardColumn lane={BoardLane.Yours} count={lane === BoardLane.Yours ? 2 : 1}>
                  {lane === BoardLane.Yours && card(ms)}
                  <BoardCard data-move="question" {...QUESTION} />
                </BoardColumn>
                <BoardColumn lane={BoardLane.Settled} count={settled.length + (lane === BoardLane.Settled ? 1 : 0)}>
                  <BoardList>
                    {[
                      ...(lane === BoardLane.Settled
                        ? [
                            <SettledRow
                              key={TASK}
                              data-move={TASK}
                              outcome={Outcome.Merged}
                              task={TASK}
                              title={TITLE}
                              meta="PR 1193 · 1 review round"
                              at="just now"
                            />,
                          ]
                        : []),
                      ...settled.map((x) => <SettledRow key={x.task} data-move={x.task} {...x} />),
                    ]}
                  </BoardList>
                </BoardColumn>
              </Board>
            </div>
            <Pointer aim={pointer.aim} press={pointer.press} rest={[0.62, 0.9]} ms={ms} />
          </div>
        </div>
      </Shot>
    </div>
  )
}
