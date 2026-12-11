import { type DragEvent, useEffect, useState } from 'react'

import type { HomeCall, HomeEvent, HomeTask, ThreadSnapshot } from '@althar/contracts'
import { RemoveProject } from '@althar/ui/chrome'
import { type IconName, modKey } from '@althar/ui/foundations'
import { ChatList, OtherHomes, type ProjectRef } from '@althar/ui/home'
import { LinkButton, Problem } from '@althar/ui/primitives'
import { PermissionAnswers } from '@althar/ui/thread'
import {
  type ChatBarProject,
  Home,
  type HomeEvent as HomeLine,
  type HomeNeed,
  type HomeOpenChat,
  type HomeProject,
  type HomeRun,
} from '@althar/ui/screens'

import { canCall, messageOf } from '../../data/client'
import { keys } from '../../data/reads'
import { useAgentsOff } from '../../data/models'
import { useServices } from '../../data/Services'
import { shortFolder } from '../../shared/words/folders'
import { taskStatusOf } from '../../shared/tasks/taskStatus'
import { canPick, queuedCountWords, queuedOfWords } from '../../shared/models/agents'
import { draftKey, focusDraft } from '../../shared/composer/drafts'
import { sayToCoordinator } from '../../shared/composer/openCoordinator'
import { permissionOf, type Reply, replyOf } from '../../shared/calls/permissions'
import type { DoneHere } from '../../shared/tasks/standing'
import { ago, clock, MINUTE, useNow } from '../../shared/words/time'
import { useNewTab } from '../tabs/TabsFrame'
import type { StartModel } from '../start/useStart'
import { yoursByProject } from '../board/lanes'
import { homeGlanceOf, refOf } from './glance'
import s from './Home.module.css'
import type { HomeModel } from './useHome'
import { type AnsweredCall, needLineOf, needText } from './needs'
import { useModelNames } from '../../shared/models/modelNames'
import { useOtherHomes } from '../../shared/computers/otherHomes'
import { placeRefs, useChatPlace } from '../../shared/computers/chatPlace'
import { TITLE } from '../../shared/tasks/asideTitle'
import { ChatOpen, saidIn, taskOfChat } from './ChatOpen'
import { type OpenChat, useChats } from './useChats'
import { HomeAsk } from './HomeAsk'
import { useAsk } from './useAsk'

/*
 * The window you come back to, once there are projects: the kit's Home.
 * In its middle, the place to ask (HomeAsk): asked of a project, the words
 * go to its coordinator and the person to its conversation; asked of no
 * project, a chat on this computer starts, open in the middle at once, in
 * the place the home keeps for them (`Machine.chats`, useChats). Under it,
 * across every project, what waits on you, answered where it is when a
 * click will do and opened as its task when it needs reading, and what the
 * loop did since you last left. Beside them, the projects, each with its
 * mark, and under them the person's chats: pinned, archived, open. A chat
 * open takes the middle's place, by the address's `chat`, under its bar: the
 * way back home, its title, which renames it, Pin, and its options, Make it
 * a task and Archive; the Home tab, pressed from the home, is the way back
 * too. The
 * window's bar has nothing of the home's own, only Althar's settings, as
 * every screen has them: how much needs you is the stream's first word,
 * and which agents are signed in is for settings, not the home. A task
 * that waits on you is in what needs you, not again in what is in
 * progress; one that waits for a free agent stands still in its project's
 * row, which says what it waits for. A new project starts in a tab of its
 * own, from the projects' +, or with folders dropped on the home. Each
 * project's row has a menu, on hover: its conversation, its settings, and
 * taking it out of Althar, asked first as its settings ask it; once asked,
 * it goes from the home at once, and comes back, with why, where it didn't
 * go.
 */

export const text = {
  ...needText,
  lastWork: (when: string) => `Last task ${when}`,
  noWork: 'No tasks yet',
  dismiss: 'Dismiss',
  /** Before the person ever left the home here, it shows the last day. */
  firstLook: 'the last day',
  event: {
    opened: (noun: string, number: string) => `${noun.charAt(0).toUpperCase()}${noun.slice(1)} ${number} opened`,
    implemented: 'Implement finished',
    passed: 'Review passed',
    found: (n: number) => (n === 1 ? 'Review found 1 issue' : `Review found ${n} issues`),
    asked: 'Review asked for changes',
    settled: 'Review settled',
    answered: (n: number) => (n === 1 ? 'Answered 1 permission ask' : `Answered ${n} permission asks`),
    coordinatorAnswered: (n: number) => (n === 1 ? 'Coordinator answered 1 permission ask' : `Coordinator answered ${n} permission asks`),
    since: (at: string) => `since ${at}`,
  },
}

export { refOf }

/** The first line of what a step reported. */
const firstLine = (summary: string) => summary.split('\n')[0] ?? ''

/** Something the loop did, as a line of the home: what, why or what came of it, whose and when. */
export const lineOf = (
  event: HomeEvent,
  projects: ReadonlyMap<string, ProjectRef>,
  now: Date = new Date(),
): Omit<HomeLine, 'id'> | undefined => {
  const t = text.event
  if (event.kind === 'answered')
    return {
      icon: 'lock',
      what: event.by === 'coordinator' ? t.coordinatorAnswered(event.count) : t.answered(event.count),
      at: t.since(clock(event.at, now)),
    }
  const project = projects.get(event.projectId)
  if (project === undefined) return undefined
  // The task is named by its title, quieter, after what happened to it.
  const said = (icon: IconName, what: string) => ({ project, icon, what, detail: event.task.title, at: clock(event.at, now) })
  if (event.kind === 'dealt') return said(event.about === 'limit' ? 'agents' : 'clock', event.title)
  const { result } = event
  switch (result.step) {
    case 'publish':
      return said(
        'pr',
        result.change === null ? firstLine(result.summary) : t.opened(result.change.noun, `${result.change.prefix}${result.change.number}`),
      )
    case 'implement':
      return said('file', t.implemented)
    case 'settle':
      return said('check', t.settled)
    case 'review':
      // A tick only for a review that passed; one that found something, or asked for changes, says so.
      return result.verdict === 'pass'
        ? said('check', t.passed)
        : said('quote', result.findings.length > 0 ? t.found(result.findings.length) : t.asked)
  }
}

const nothing = () => undefined

export function HomeView({
  model,
  start,
  chat,
  onOpenChat = nothing,
  onBack = nothing,
  onLeaveChat = nothing,
  onProject,
  onTalk,
  onTask,
  onSettings,
  onSignIn,
}: {
  model: HomeModel
  start: StartModel
  /** The chat open in the middle, by its task: the address's `chat`. */
  chat?: string | undefined
  /** Opens a chat in the middle, by its task. */
  onOpenChat?: (taskId: string) => void
  /** Back to the home from the chat open. */
  onBack?: () => void
  /** The chat open let go, as the person goes elsewhere: the home is bare when they come back. */
  onLeaveChat?: () => void
  onProject: (projectId: string) => void
  /** Open a project's conversation with its coordinator. */
  onTalk: (projectId: string) => void
  onTask: (threadId: string) => void
  /** Open a project's settings. */
  onSettings?: (projectId: string) => void
  /** Opens Settings at an agent's sign-in, started: a stuck step's line whose agent is signed out offers it. */
  onSignIn?: (agentId: string) => void
}) {
  const { client, cache, host } = useServices()
  const off = useAgentsOff()
  const elsewhere = useOtherHomes(host.homes)
  // The project whose removal is being asked; those removed here, gone from the home until it is read without them.
  const [asking, setAsking] = useState<string | null>(null)
  const [removed, setRemoved] = useState<ReadonlySet<string>>(new Set())
  const [removeFailed, setRemoveFailed] = useState<string | null>(null)
  const read = model.home
  const home =
    read === null || removed.size === 0 ? read : { ...read, projects: read.projects.filter((project) => !removed.has(project.id)) }
  // The home says only minutes and times of day: it is drawn again once a minute, not each second.
  const now = useNow(true, MINUTE)
  // Calls answered here: each stays its line, quiet, where it was, until the person leaves.
  const [answered, setAnswered] = useState<ReadonlyArray<AnsweredCall>>([])
  // Ready changes merged from their lines here: each stays its line while its merge is under way, its Merge answering the press.
  const [mergedHere, setMergedHere] = useState<ReadonlySet<string>>(new Set())
  // The home's screen is kept while the person is elsewhere: leaving is when those lines go.
  useEffect(
    () => () => {
      setAnswered([])
      setMergedHere(new Set())
    },
    [],
  )
  const agents = start.status?.agents ?? []
  const pickable = agents.filter(canPick)
  const named = useModelNames()
  const name = (id: string | null) => agents.find((agent) => agent.id === id)?.name ?? id ?? ''

  const projects = home?.projects ?? []
  const refs = new Map(projects.map((project) => [project.id, refOf(project)]))
  const places: ReadonlyArray<ChatBarProject> = projects.map((project) => ({ id: project.id, project: refOf(project) }))

  // Where the person's chats on no project go: this computer's own place, where the home has one.
  const chatPlace = useChatPlace()
  const chats = useChats({ place: chatPlace?.projectId ?? null, open: chat, onOpen: onOpenChat, onBack })
  const ask = useAsk({ projects: places.map((one) => one.id), chats: chatPlace, agents: pickable, onStart: chats.start, onTalk })
  const listed = chats.listed(new Date(now))
  const opened = chats.open
  // Make it a task: the chat goes to the project's coordinator, with what the person said in it as its thread has it, and is
  // archived; its conversation opens there, and the home is bare when they come back.
  const makeTask = (chat: Extract<OpenChat, { kind: 'chat' }>, projectId: string) => {
    const thread = cache.getQueryData<ThreadSnapshot>(keys.thread(chat.threadId))
    chats.archive(chat.taskId, onLeaveChat)
    sayToCoordinator(projectId, taskOfChat(chat.title, thread === undefined ? [] : saidIn(thread)))
    onTalk(projectId)
  }
  // The chat open, as its bar says it: one starting shows what it will have, waiting; one archived only its title, renamed still.
  const openChat = ((): HomeOpenChat | undefined => {
    if (opened === null) return undefined
    if (opened.kind === 'starting') return { title: opened.title, onPin: nothing, onArchive: nothing, waiting: true }
    const renaming = { onRename: (title: string) => chats.rename(opened.taskId, title), maxLength: TITLE }
    if (opened.archived) return { title: opened.title, ...renaming }
    return {
      title: opened.title,
      ...renaming,
      pinned: opened.pinned,
      onPin: (pinned) => chats.pin(opened.taskId, pinned),
      projects: places,
      onMakeTask: (projectId) => makeTask(opened, projectId),
      onArchive: () => chats.archive(opened.taskId),
    }
  })()
  const chatFailed =
    chats.failed === null ? null : (
      <Problem as="div" className={s.chatsFailure} action={<LinkButton onClick={chats.dismiss}>{text.dismiss}</LinkButton>}>
        {chats.failed}
      </Problem>
    )
  // Each task where its board puts it: one being merged is in progress until it settles; one kept for later waits on its board.
  const { working, waiting, needs } = homeGlanceOf(home, {
    answered,
    merging: model.merging,
    mergedHere,
    places: placeRefs(chatPlace),
    agentName: name,
    modelName: (agentId, model) => named(agentId, model).name,
  })

  const newTab = useNewTab()

  const answer = (call: HomeCall, reply: Reply) => {
    setAnswered((now) => [...now, { call, reply }])
    // One whose answer didn't go through comes back, with what went wrong.
    void model.answer(call.id, reply.decision, reply.reason, reply.always).then((through) => {
      if (!through) setAnswered((now) => now.filter((one) => one.call.id !== call.id))
    })
  }

  // A ready change's next thing, done from its line when it is the person's own (merge, push), at once, at the heads they saw; the lead's it leaves to the task.
  const doNext = (task: HomeTask, next: DoneHere, bypassQueue?: boolean) => {
    if (next.kind === 'ship') return void model.ship(task.taskId)
    if (next.kind === 'fix_after_merge') return void model.fixAfterMerge(task.taskId)
    const change = task.change
    if (change === null) return
    if (next.kind === 'merge') setMergedHere((now) => new Set([...now, task.taskId]))
    return void (next.kind === 'merge'
      ? bypassQueue === true
        ? model.merge(task.taskId, change.head ?? '', change.url, true)
        : model.merge(task.taskId, change.head ?? '', change.url)
      : model.push(task.taskId, change.localHead ?? '', change.url))
  }
  const doing = (taskId: string) =>
    model.merging.has(taskId) || model.pushing.has(taskId) || model.shipping.has(taskId) || model.answeringAfterMerge.has(taskId)

  // What waits, each gathered under its project; a call answered here stays its line, quiet, until the person leaves.
  const waits: ReadonlyArray<HomeNeed> = needs.map((need) => ({
    key: need.id,
    project: need.project,
    // Answered, or merging from its line: it stays where it was, no longer waiting.
    ...(need.answer === undefined && (need.ready === undefined || !model.merging.has(need.ready.task.taskId)) ? {} : { answered: true }),
    line: needLineOf(need, {
      onOpen: onTask,
      onAnswer: (call, _project, decision) => answer(call, { decision }),
      // Every answer the call offers (ADR-018): Deny and Allow once, the rest in a menu beside them.
      answers: (call, project) => (
        <PermissionAnswers request={permissionOf(call)} project={project.name} onAnswer={(given) => answer(call, replyOf(given))} />
      ),
      onNext: doNext,
      doing,
      failed: (taskId) => model.failed[taskId],
      ...(onSignIn === undefined || off.has(need.signIn ?? '') ? {} : { onSignIn }),
    }),
  }))

  const runs: ReadonlyArray<HomeRun> = working.flatMap((task) => {
    const project = refs.get(task.projectId)
    // Where it stands, as its card on the board and its header say it: held, waiting its turn, or by its phase.
    const status = taskStatusOf(task)
    return project === undefined ? [] : [{ id: task.taskId, project, title: task.title, status }]
  })
  // What a project's waiting tasks wait for, as its row says it with how many: this computer's places, the same for each, or
  // the worker a task's plan placed it on. Where they wait for different things, only how many.
  const queuedOf = new Map(working.flatMap((task) => (task.queued === null ? [] : [[task.taskId, task.queued] as const])))
  const queuedWordsOf = (n: number, ids: ReadonlyArray<string>) => {
    const theirs = ids.flatMap((id) => {
      const queued = queuedOf.get(id)
      return queued === undefined ? [] : [queued]
    })
    const [first] = theirs
    const said = new Set(theirs.map((queued) => queued.worker ?? ''))
    return first === undefined || said.size > 1 ? queuedCountWords(n) : queuedOfWords(n, first)
  }

  const lines: ReadonlyArray<HomeLine> = (home?.events ?? []).flatMap((event) => {
    const line = lineOf(event, refs, new Date(now))
    return line === undefined ? [] : [{ ...line, id: event.id }]
  })

  // What waits in each, as its board and its tab count it.
  const yours = home === null ? new Map<string, number>() : yoursByProject(home, model.merging)
  const list: ReadonlyArray<HomeProject> = projects.map((project) => {
    return {
      id: project.id,
      project: refOf(project),
      yours: yours.get(project.id) ?? 0,
      note: project.lastWorkAt === null ? text.noWork : text.lastWork(ago(project.lastWorkAt, new Date(now))),
      fresh: project.lastWorkAt === null,
    }
  })

  const drop = {
    onDragOver: (event: DragEvent) => event.preventDefault(),
    onDrop: (event: DragEvent) => {
      event.preventDefault()
      const files = [...event.dataTransfer.files]
      if (files.length > 0) newTab.start(files)
    },
  }
  // Gone at once; read again without it, as its settings do. One that didn't go comes back, and says why.
  const remove = (projectId: string) => {
    setAsking(null)
    setRemoveFailed(null)
    setRemoved((now) => new Set([...now, projectId]))
    void client
      .removeProject({ projectId })
      .then(() =>
        Promise.all([cache.refetchQueries({ queryKey: keys.projects }), cache.refetchQueries({ queryKey: keys.home, exact: true })]),
      )
      .catch((failure: unknown) => {
        setRemoveFailed(messageOf(failure))
        setRemoved((now) => new Set([...now].filter((id) => id !== projectId)))
      })
  }
  const askedOf = asking === null ? undefined : projects.find((project) => project.id === asking)

  const error = removeFailed ?? start.error ?? model.error

  return (
    <div className={s.window} {...drop}>
      {error !== null && <Problem className={s.failure}>{error}</Problem>}
      <div className={s.body}>
        {/* Unread is not empty: nothing shows until the home is read. */}
        {home !== null && (
          <Home
            {...(ask.nowhere
              ? {}
              : {
                  ask: (
                    <HomeAsk
                      model={ask}
                      projects={places}
                      chats={chatPlace}
                      agents={pickable}
                      agentsKnown={start.status !== null}
                      notice={
                        chats.startFailed === null ? null : (
                          <Problem as="div" action={<LinkButton onClick={chats.dismissStart}>{text.dismiss}</LinkButton>}>
                            {chats.startFailed}
                          </Problem>
                        )
                      }
                    />
                  ),
                })}
            {...(chatPlace === null
              ? {}
              : {
                  chats: (
                    <>
                      <ChatList
                        chats={listed.chats}
                        archived={listed.archived}
                        {...(chat === undefined ? {} : { open: chat })}
                        onOpen={onOpenChat}
                        onNew={() => {
                          ask.pick(null)
                          onBack()
                          focusDraft(draftKey.home)
                        }}
                        onPin={chats.pin}
                        onArchive={(taskId) => chats.archive(taskId)}
                      />
                      {opened === null && chatFailed}
                    </>
                  ),
                })}
            {...(opened === null
              ? {}
              : {
                  open: <ChatOpen chat={opened} onBack={onBack} onOpenTask={onTask} notice={chatFailed} />,
                  ...(openChat === undefined ? {} : { openChat }),
                  onBack,
                })}
            waiting={waiting}
            needs={waits}
            running={runs}
            since={lines}
            looked={home === null ? '' : home.looked === null ? text.firstLook : ago(home.looked, new Date(now))}
            projects={list}
            text={{
              projects: {
                // The shortcut as this system writes it.
                newProjectKbd: modKey('N'),
                ...(queuedOf.size === 0 ? {} : { queued: queuedWordsOf }),
              },
            }}
            onOpenEvent={(id) => {
              const event = home?.events.find((one) => one.id === id)
              if (event === undefined || event.kind === 'answered') return
              onTask(event.task.threadId)
            }}
            onOpenProject={onProject}
            onTalk={onTalk}
            onNewProject={() => newTab.start()}
            // What waits on the person in their other homes, each a press away, in this window's place (features/homes).
            elsewhere={
              <OtherHomes
                homes={elsewhere.others.map((other) => ({
                  id: other.id,
                  name: other.name,
                  icon: other.local ? 'computer' : 'home',
                  yours: other.yours,
                }))}
                onOpen={(id) => {
                  const other = elsewhere.others.find((one) => one.id === id)
                  if (other !== undefined) elsewhere.go(other)
                }}
              />
            }
            {...(onSettings === undefined ? {} : { onProjectSettings: onSettings })}
            // Removed only where the home lets this window, as in the project's settings: another computer's home keeps it.
            {...(canCall(client, 'RemoveProject') ? { onRemoveProject: setAsking } : {})}
          />
        )}
      </div>
      {askedOf !== undefined && (
        <RemoveProject
          project={askedOf.name}
          working={askedOf.working}
          worktrees={askedOf.worktrees === null ? null : shortFolder(askedOf.worktrees)}
          onRemove={() => remove(askedOf.id)}
          onClose={() => setAsking(null)}
        />
      )}
    </div>
  )
}
