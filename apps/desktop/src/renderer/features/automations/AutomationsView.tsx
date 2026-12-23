import { words } from '@althar/words'
import { Problem } from '@althar/ui/primitives'
import { useEffect, useState } from 'react'

import type {
  AgentStatus,
  AutomationDefinition,
  AutomationStep,
  HeardAutomationDefinition,
  HeardAutomationSummary,
} from '@althar/contracts'
import { type AutomationLimit, AutomationPage, Automations, type AutomationTile } from '@althar/ui/screens'

import { platform } from '../../shared/words/device'
import { PartPending } from '../../shared/window/Pending'
import { usePreferences } from '../../shared/window/usePreferences'
import { useNow } from '../../shared/words/time'
import { farText, WorkspaceHolds, type Unshown } from '../workspaces/WorkspaceHolds'
import { AutomationCardOf } from './AutomationCardOf'
import {
  type AutomationModel,
  type AutomationsModel,
  reviewOptions,
  reviewWork,
  useAutomation,
  useAutomations,
  useNewAutomation,
} from './useAutomations'
import {
  activeRun,
  comesIn,
  endsInPullRequest,
  inOrder,
  knownDefinition,
  LATE,
  limitWords,
  markOf,
  minuteChoices,
  REVIEW_SCOPE,
  scopedOn,
  type Starter,
  STARTERS,
  standingOf,
  text as automationText,
  timePassed,
  triggerOf,
  whenShort,
  whenWords,
} from './words'
import s from './Automations.module.css'

/*
 * A project's Automations room: the tab, with its automations as cards,
 * or, opened from it, one automation as its own page, which is how it is
 * changed; or a new one, blank or from one of the starters the tab offers
 * while there are none, which saving it or turning it on makes.
 * Which one is open is the address's, so it is open again after a reload.
 * Where they run is said while Althar doesn't open at login, with the way
 * to have it so, where the system can.
 */

export const text = words.app.projects.automationsView

/** The system lets Althar open at login: a Mac, and Windows. */
const opensAtLogin = platform === 'darwin' || platform === 'win32'

/** One automation as its card on the tab. */
const tileOf = (one: HeardAutomationSummary, allPaused: boolean, now: Date): AutomationTile => {
  const standing = standingOf(one, allPaused, now)
  return {
    id: one.id,
    name: one.name,
    when: whenShort(one.schedule),
    trigger: triggerOf(one.schedule),
    standing: standing.words,
    tone: standing.tone,
    paused: standing.paused,
    ...(one.finished === true ? { finished: true } : {}),
    prompt: one.prompt,
    ...(one.state === 'paused' && one.pausedBy === 'itself' ? { why: one.pauseReason ?? text.why } : {}),
    runs: one.latest.map((run) => markOf(run, now)),
  }
}

/** Whether its reviews post themselves, and the way to say so. */
interface Posts {
  readonly on: boolean
  readonly set: (on: boolean) => void
}

/** Its reviews posting themselves: a switch of its own, not a change to its definition. */
const postsLimit = (posts: Posts): AutomationLimit => ({
  id: 'posts',
  kind: 'switch',
  title: automationText.postsReviews,
  note: automationText.postsReviewsNote,
  on: posts.on,
  onChange: posts.set,
})

/** Its limits, as its page shows them: each change is the whole definition again; its reviews posting themselves only once it is made. */
const limitsOf = (
  definition: AutomationDefinition,
  change: (definition: AutomationDefinition) => void,
  posts?: Posts,
): ReadonlyArray<AutomationLimit> => [
  // Which pull requests a review takes, and again on new pushes, only at a time or as each opens.
  ...(definition.work.kind === 'review' && scopedOn(definition.schedule)
    ? [
        {
          id: 'reviewScope',
          kind: 'select' as const,
          title: automationText.reviewScope,
          value: definition.work.reviewRequested ? 'requested' : 'all',
          options: REVIEW_SCOPE,
          onChange: (value: string) =>
            change({ ...definition, work: reviewWork({ ...reviewOptions(definition.work), requested: value === 'requested' }) }),
        },
        {
          id: 'newPushes',
          kind: 'switch' as const,
          title: automationText.newPushes,
          on: definition.work.newPushes === true,
          onChange: (on: boolean) => change({ ...definition, work: reviewWork({ ...reviewOptions(definition.work), pushes: on }) }),
        },
      ]
    : []),
  {
    id: 'allow',
    kind: 'switch',
    title: automationText.allowEverything,
    note: automationText.allowEverythingNote,
    on: definition.allowEverything,
    onChange: (on) => change({ ...definition, allowEverything: on }),
  },
  ...(definition.work.kind === 'review' && posts !== undefined ? [postsLimit(posts)] : []),
  {
    id: 'minutes',
    kind: 'select',
    title: automationText.stopsAfter,
    value: String(definition.minutes),
    options: minuteChoices(definition.minutes),
    onChange: (value) => change({ ...definition, minutes: Number(value) }),
  },
  // One that runs as something happens finds what happened while the computer slept once it wakes: nothing to choose.
  ...(comesIn(definition.schedule)
    ? []
    : [
        {
          id: 'late',
          kind: 'select' as const,
          title: automationText.asleep,
          note: automationText.asleepNote,
          value: definition.late,
          options: LATE,
          onChange: (value: string) => change({ ...definition, late: value === 'skip' ? 'skip' : 'once' }),
        },
      ]),
  { id: 'places', kind: 'words', title: automationText.places, words: automationText.placesWords },
  { id: 'fails', kind: 'words', title: automationText.fails, words: automationText.failsWords },
  ...(endsInPullRequest(definition.work)
    ? [{ id: 'pullRequests', kind: 'words' as const, title: automationText.pullRequests, words: automationText.pullRequestsWords }]
    : []),
]

/**
 * Its limits where none of them can be changed here, on a schedule this window doesn't know: each said as the card's
 * foldout says it, and its reviews posting themselves, which still can, right after Allow everything as above.
 */
const limitsSaid = (definition: HeardAutomationDefinition, posts: Posts): ReadonlyArray<AutomationLimit> =>
  limitWords(definition).flatMap(([title, said]): ReadonlyArray<AutomationLimit> => [
    { id: title, kind: 'words', title, words: said },
    ...(title === automationText.allowEverything && definition.work.kind === 'review' ? [postsLimit(posts)] : []),
  ])

/** The tab: its automations as cards, the one that paused itself first; pausing them all; where they run. */
function Tab({ model, onOpen, onNew }: { model: AutomationsModel; onOpen: (id: string) => void; onNew: (starter?: string) => void }) {
  const { preferences, read, set } = usePreferences()
  // What it says of when each runs next moves on with the clock, a minute at a time.
  const now = new Date(useNow(true, 60_000))
  const snapshot = model.snapshot
  if (snapshot === null)
    return model.error === null ? (
      <div className={s.pending}>
        <PartPending label={text.reading} />
      </div>
    ) : (
      <Problem className={s.failure}>{model.error}</Problem>
    )
  return (
    <Automations
      automations={inOrder(snapshot.automations).map((one) => tileOf(one, snapshot.allPaused, now))}
      onOpen={onOpen}
      onNew={onNew}
      starters={STARTERS.map(({ id, name, prompt, schedule }) => ({
        id,
        name,
        prompt,
        when: whenWords(schedule),
        trigger: triggerOf(schedule),
      }))}
      allPaused={snapshot.allPaused}
      onPauseAll={model.setAllPaused}
      where={read && !preferences.openAtLogin}
      {...(opensAtLogin ? { onOpenAtLogin: () => set('openAtLogin', true) } : {})}
      {...(model.error === null ? {} : { error: model.error })}
      text={{ where: text.where }}
    />
  )
}

/** One automation's own page: its card, its limits and its runs, each opening its task. */
function Page({
  model,
  project,
  agents,
  onBack,
  onDelete,
  onTask,
}: {
  model: AutomationModel
  project: string
  agents: ReadonlyArray<AgentStatus>
  onBack: () => void
  /** Deletes it, and goes back to the tab, at once: where it couldn't be, the tab says why. */
  onDelete: () => void
  onTask: (threadId: string) => void
}) {
  const view = model.view
  const now = new Date(useNow(true, 60_000))
  // Deleted, here or by the coordinator, it is gone from the tab too.
  const gone = view?.state === 'deleted'
  // When it runs is half written on its card: what would run it as it is kept asks for the rest first.
  const [unfinished, setUnfinished] = useState(false)
  const [asked, setAsked] = useState(false)
  if (asked && !unfinished) setAsked(false)
  useEffect(() => {
    if (gone) onBack()
  }, [gone, onBack])
  if (view === null)
    return model.error === null ? (
      <div className={s.pending}>
        <PartPending label={text.readingOne} />
      </div>
    ) : (
      <Problem className={s.failure}>{model.error}</Problem>
    )
  const standing = standingOf(view, view.allPaused, now)
  const definition = view.definition
  // On a schedule this window doesn't know, nothing of it is changed here: each change is the whole definition again.
  const known = knownDefinition(definition)
  const posts = { on: view.postsReviews, set: model.setPostsReviews }
  const currentTask = activeRun(view.runs)?.task
  const finished = view.finished === true
  // Nothing is turned on for a time that has passed: its card says so, and offers another.
  const offersOn = view.state === 'on' || !timePassed(view.schedule)
  const said = {
    ...(known === null ? { doesNote: automationText.unknownScheduleNote } : {}),
    ...(finished ? { runNow: automationText.runAgain } : {}),
  }
  return (
    <AutomationPage
      name={view.name}
      status={standing.status}
      statusTone={standing.dot}
      tone={standing.tone}
      paused={standing.paused}
      finished={finished}
      trigger={triggerOf(definition.schedule)}
      proposed={view.state === 'proposed'}
      on={view.state === 'on'}
      {...(finished || !offersOn ? {} : { onSwitch: (on: boolean) => (on ? model.turnOn() : model.pause()) })}
      onRunNow={model.runNow}
      {...(currentTask == null ? {} : { onOpenCurrentRun: () => onTask(currentTask.threadId) })}
      check={() => {
        setAsked(unfinished)
        return !unfinished
      }}
      onTryOnce={model.runNow}
      {...(offersOn ? { onTurnOn: model.turnOn } : {})}
      text={said}
      {...(known === null ? {} : { onRename: (name: string) => model.change({ ...known, name }) })}
      onDelete={onDelete}
      onBack={onBack}
      {...(view.state === 'paused' && view.pausedBy === 'itself' ? { pausedItself: view.pauseReason ?? text.why } : {})}
      card={
        <AutomationCardOf
          definition={definition}
          project={project}
          nextAt={view.nextAt}
          fromSchedule={view.state === 'proposed'}
          finished={finished}
          on={view.state === 'on'}
          agents={agents}
          stage="kept"
          onChange={model.change}
          whenAsked={asked}
          onUnfinished={setUnfinished}
          editsPrompt
        />
      }
      limits={known === null ? limitsSaid(definition, posts) : limitsOf(known, model.change, posts)}
      runs={view.runs.map((run) => ({ ...markOf(run, now), opens: run.task !== null }))}
      onOpenRun={(id) => {
        const task = view.runs.find((run) => run.id === id)?.task
        if (task != null) onTask(task.threadId)
      }}
      {...(model.error === null ? {} : { error: model.error })}
      busy={model.pending}
    />
  )
}

function Existing(props: { automationId: string } & Omit<Parameters<typeof Page>[0], 'model'>) {
  const { automationId, ...rest } = props
  return <Page model={useAutomation(automationId)} {...rest} />
}

/**
 * A new one, blank or from a starter: its name and prompt to write, every
 * other choice at its default; saving it, off, or turning it on makes it,
 * and opens its page. What it is missing is said under its field.
 */
function New({
  projectId,
  project,
  agents,
  lead,
  starter,
  onBack,
  onMade,
}: {
  projectId: string
  project: string
  agents: ReadonlyArray<AgentStatus>
  lead: AutomationStep
  starter?: Starter
  onBack: () => void
  onMade: (id: string) => void
}) {
  const draft = useNewAutomation(projectId, lead, starter)
  const [missing, setMissing] = useState(false)
  // When it runs is half written on its card: a label not named, a pattern that doesn't read.
  const [unfinished, setUnfinished] = useState(false)
  const [asked, setAsked] = useState(false)
  if (asked && !unfinished) setAsked(false)
  const definition = draft.definition
  const change = (next: AutomationDefinition) => {
    if (next.prompt.trim() !== '') setMissing(false)
    draft.change(next)
  }
  const check = () => {
    const said = definition.prompt.trim() !== ''
    setMissing(!said)
    setAsked(unfinished)
    return said && !unfinished
  }
  const make = (how: () => Promise<string | null>) => {
    void how().then((id) => {
      if (id !== null) onMade(id)
    })
  }
  const error = draft.error
  return (
    <AutomationPage
      making
      name={definition.name}
      onNameChange={(name) => change({ ...definition, name })}
      status={automationText.proposed}
      statusTone="off"
      tone="quiet"
      paused={false}
      trigger={triggerOf(definition.schedule)}
      proposed
      on={false}
      // oxlint-disable-next-line althar/press-at-once -- Opening what only the answer names: its page, by the id it is made under. The form stays, busy, so a refusal lands in it.
      onSave={() => make(draft.save)}
      // oxlint-disable-next-line althar/press-at-once -- Opening what only the answer names: its page, by the id it is made under. The form stays, busy, so a refusal lands in it.
      onTurnOn={() => make(draft.turnOn)}
      check={check}
      onBack={onBack}
      card={
        <AutomationCardOf
          definition={definition}
          project={project}
          agents={agents}
          fromSchedule
          stage="kept"
          writing
          promptMissing={missing}
          whenAsked={asked}
          onUnfinished={setUnfinished}
          onChange={change}
          editsPrompt
        />
      }
      limits={limitsOf(definition, change)}
      {...(error === null ? {} : { error })}
      busy={draft.pending}
    />
  )
}

/** A project's automations, as the window's workspace shows them: on another computer's workspace that keeps them from it, a calm line. */
export function AutomationsView(props: Parameters<typeof AutomationsRoom>[0]) {
  return (
    <WorkspaceHolds
      reads={['GetAutomations', 'GetAutomation']}
      changes={['MakeAutomation', 'ChangeAutomation', 'PauseAutomation', 'DeleteAutomation']}
      unshown={unshown}
    >
      <AutomationsRoom {...props} />
    </WorkspaceHolds>
  )
}

const unshown = {
  icon: 'automation',
  title: text.unshownTitle,
  line: text.unshownLine(farText('them')),
} satisfies Unshown

function AutomationsRoom({
  projectId,
  project,
  agents,
  lead,
  open,
  onOpen,
  onTask,
}: {
  projectId: string
  /** The project's name, as the cards say it. */
  project: string
  /** The agents a lead or reviewer can be. */
  agents: ReadonlyArray<AgentStatus>
  /** Who leads a new one's runs, to begin with: the person's usual lead. */
  lead: AutomationStep
  /** The automation open as its page, `new` for a new one, or null for the tab. */
  open: string | null
  onOpen: (id: string | null) => void
  /** Opens a run's task. */
  onTask: (threadId: string) => void
}) {
  const back = () => onOpen(null)
  // Kept by the room, not its tab: one deleted from its page is gone from the tab it goes back to, and a failure is said there.
  const automations = useAutomations(projectId)
  // The starter a new one opened from on the tab: the window's, not the address's.
  const [starter, setStarter] = useState<Starter | undefined>(undefined)
  const fresh = (id?: string) => {
    setStarter(STARTERS.find((one) => one.id === id))
    onOpen('new')
  }
  return (
    <div className={s.room}>
      {open === null ? (
        <Tab model={automations} onOpen={onOpen} onNew={fresh} />
      ) : open === 'new' ? (
        <New
          key={starter?.id ?? 'blank'}
          projectId={projectId}
          project={project}
          agents={agents}
          lead={lead}
          {...(starter === undefined ? {} : { starter })}
          onBack={back}
          onMade={onOpen}
        />
      ) : (
        <Existing
          key={open}
          automationId={open}
          project={project}
          agents={agents}
          onBack={back}
          onDelete={() => {
            automations.remove(open)
            back()
          }}
          onTask={onTask}
        />
      )}
    </div>
  )
}
