import { Fragment, type KeyboardEvent, type ReactNode, useId, useLayoutEffect, useRef } from 'react'

import { Light } from '../../foundations/Light/Light'
import { ProjectMark } from '../../foundations/ProjectMark/ProjectMark'
import type { TaskStatus } from '../../foundations/vocabulary'
import { NeedList } from '../../home/NeedLine/NeedLine'
import { type ProjectListItem, ProjectList, type ProjectListText } from '../../home/ProjectList/ProjectList'
import type { ProjectRef } from '../../home/ProjectWord/ProjectWord'
import { SinceRow, type SinceRowProps } from '../../home/SinceRow/SinceRow'
import { cx } from '../../lib/dom/cx'
import { overlaid } from '../../lib/dom/overlay'
import { ListMotion } from '../../lib/motion/ListMotion'
import { reducedMotion } from '../../lib/motion/motion'
import { Caret, Disclosure, DisclosureTrigger, Fold } from '../../primitives/Fold/Fold'
import { Heading } from '../../primitives/Heading/Heading'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import { arrive } from '../Launch/Launch'
import { ChatBar, type HomeOpenChat } from './ChatBar'
import s from './Home.module.css'

/*
 * The window you come back to, once there are projects. Its middle is a
 * place to ask: what the window stands there (`ask`: an idea of what to
 * ask over the composer) in the middle of the page, a little above it as
 * the eye has it, and Althar's light standing at the foot of the middle,
 * always; the page scrolls over it. Under the composer, what needs you,
 * across every project: the calls gathered under the project each is from,
 * a line each, answered where it is when a click will do and opened as its
 * task when it needs reading, and under them what the loop did since you
 * looked, as one line that opens. When nothing waits on you, nothing is
 * under the composer: the light and the place to ask are the home at rest.
 *
 * Beside it, every project as a list, its mark large enough to see, with
 * the work in progress as still grey ticks: running asks nothing of you, so
 * it takes no room in the middle. Under the projects, what the window puts
 * there (`chats`: the person's chats on this computer).
 *
 * A chat open (`open`) takes the middle's place, under its bar (ChatBar):
 * the way back home, which Escape takes too once nothing in the chat has,
 * its title (`openChat`) and what can be done with it; the side stays.
 *
 * Over the middle, where the window gives it, what waits on the person in
 * their other homes (`elsewhere`, the home area's OtherHomes): a line at
 * the top that scrolls away with the page, and moves nothing under it.
 *
 * As the window opens, each piece arrives on its own, top to bottom
 * (`data-arrive-each`, see screens/Launch), and so do the calls when the
 * first comes to a home at rest. After, a line given its call's key as
 * `data-move` comes in, moves up as one above it goes, and fades once
 * answered and gone (ListMotion). The window's bar is the consumer's.
 */

export interface HomeText {
  /** The page's name, for its outline. */
  title: string
  /** Over the calls that wait on you. */
  needs: string
  /** The line that opens what the loop did: how many things, since when you last looked (3 h ago). */
  since: (n: number, when: string) => string
  /** The projects' list. */
  projects: Partial<ProjectListText>
  /** Where the way back from an open chat goes. */
  back: string
  /** The key that goes back, said in the way back's tooltip. */
  backKey: string
}

export const homeText: HomeText = {
  title: 'Home',
  needs: 'Needs you',
  since: (n, when) => `${n === 1 ? '1 thing' : `${n} things`} since you looked, ${when}`,
  projects: {},
  back: 'Home',
  backKey: 'Esc',
}

/** A task in progress, as the home is given it: a tick in its project's row; still, when held or waiting. */
export interface HomeRun {
  id: string
  project: ProjectRef
  title: string
  status?: TaskStatus
}

/** Something that waits on you, as the home is given it: its line, and whose it is, to gather it under. */
export interface HomeNeed {
  key: string
  project: ProjectRef
  /** A NeedLine, settled where it was for a call just answered. */
  line: ReactNode
  /** Just answered: it stays where it was, but no longer counts as waiting. */
  answered?: boolean
}

/** Something the loop did, as its line is given it. */
export type HomeEvent = Omit<SinceRowProps, 'onOpen' | 'text'> & { id: string }

/** A project, as the home is given it. */
export interface HomeProject {
  id: string
  project: ProjectRef
  /** Calls in it that wait on you. */
  yours: number
  /** What a quiet project says instead: Last task Friday. */
  note?: string
  /** No task has been made in it yet. Not read since the home stopped resting apart: its row's note says so. */
  fresh?: boolean
}

export interface HomeProps {
  /** What waits on you, in order: each line, and whose it is. */
  needs?: readonly HomeNeed[]
  /** How many calls still wait on you. Not read since the middle stopped counting them: the lines are what wait. */
  waiting?: number
  /** Every task in progress, by project. */
  running: readonly HomeRun[]
  since: readonly HomeEvent[]
  /** When you last looked: 3 h ago. */
  looked: string
  projects: readonly HomeProject[]
  /**
   * What stands in the middle of the page: an idea of what to ask (Ideas) over the composer. Each of its pieces is
   * centred, as wide as the middle up to the composer's width, and a composer there is lifted a little off the page.
   */
  ask?: ReactNode
  /** Under the projects at the side: the person's chats (ChatList). */
  chats?: ReactNode
  /** A chat open: it takes the middle's place, under its bar. */
  open?: ReactNode
  /** The chat open, as its bar says it: its title, and what can be done with it. Without it, the bar is the way back alone. */
  openChat?: HomeOpenChat
  /** Back from the open chat to the home: its way back, and Escape. Without it, no way back is drawn. */
  onBack?: () => void
  /** Open what something the loop did happened to, by the event's id. */
  onOpenEvent?: (id: string) => void
  onOpenProject?: (id: string) => void
  /** Open a project's conversation with its coordinator, by the project's id, from its row's menu. */
  onTalk?: (id: string) => void
  /** Start a new project, in a tab of its own. Without it, no way to from here. */
  onNewProject?: () => void
  /** At the top of the middle, over what it holds: what waits on the person in their other homes. */
  elsewhere?: ReactNode
  /** From a project's menu in the list: its settings, and taking it out of Althar, which asks first. */
  onProjectSettings?: (id: string) => void
  onRemoveProject?: (id: string) => void
  className?: string
  text?: Partial<HomeText>
}

/** The needs gathered by project, each project where its first one is. */
const groupsOf = (needs: readonly HomeNeed[]) => {
  const groups = new Map<string, { project: ProjectRef; lines: HomeNeed[] }>()
  for (const need of needs) {
    const group = groups.get(need.project.seed) ?? { project: need.project, lines: [] }
    group.lines.push(need)
    groups.set(need.project.seed, group)
  }
  return [...groups.values()]
}

export function Home({
  needs = [],
  running,
  since,
  looked,
  projects,
  ask,
  chats,
  open,
  openChat,
  onBack,
  onOpenEvent,
  onOpenProject,
  onTalk,
  onNewProject,
  onProjectSettings,
  onRemoveProject,
  elsewhere,
  className,
  text,
}: HomeProps) {
  const t = { ...homeText, ...text }
  const list: ProjectListItem[] = projects.map((p) => ({
    id: p.id,
    project: p.project,
    yours: p.yours,
    tasks: running
      .filter((run) => run.project.seed === p.project.seed)
      .map((run) => ({ id: run.id, ...(run.status === undefined ? {} : { status: run.status }) })),
    ...(p.note === undefined ? {} : { note: p.note }),
  }))
  const chatOpen = open != null

  return (
    <div className={cx(s.home, className)}>
      <main className={s.stream}>
        <Heading level={1} className={s.title}>
          <VisuallyHidden>{t.title}</VisuallyHidden>
        </Heading>
        {chatOpen ? (
          <Open t={t} chat={openChat} {...(onBack ? { onBack } : {})}>
            {open}
          </Open>
        ) : (
          <Middle
            t={t}
            ask={ask}
            elsewhere={elsewhere}
            needs={needs}
            since={since}
            looked={looked}
            {...(onOpenEvent ? { onOpenEvent } : {})}
          />
        )}
      </main>

      <div className={s.side}>
        <ProjectList
          projects={list}
          className={s.projects}
          text={t.projects}
          {...(onOpenProject ? { onOpenProject } : {})}
          {...(onNewProject ? { onNewProject } : {})}
          {...(onTalk ? { onTalk } : {})}
          {...(onProjectSettings ? { onProjectSettings } : {})}
          {...(onRemoveProject ? { onRemoveProject } : {})}
        />
        {chats}
      </div>
    </div>
  )
}

/** The middle: the light at its foot, the place to ask, and what needs you under it. */
function Middle({
  t,
  ask,
  elsewhere,
  needs,
  since,
  looked,
  onOpenEvent,
}: {
  t: HomeText
  ask: ReactNode
  elsewhere: ReactNode
  needs: readonly HomeNeed[]
  since: readonly HomeEvent[]
  looked: string
  onOpenEvent?: (id: string) => void
}) {
  const headingId = useId()
  const page = useRef<HTMLDivElement>(null)
  const below = useRef<HTMLDivElement>(null)
  const waits = needs.length > 0
  // The first call to come to a home at rest arrives as the window's pieces do; not those it was drawn with.
  const waited = useRef(waits)
  useLayoutEffect(() => {
    const came = waits && !waited.current
    waited.current = waits
    if (came && below.current && !reducedMotion()) arrive(below.current)
  }, [waits])

  return (
    <>
      <div className={s.light} aria-hidden="true">
        <Light height={0.7} />
      </div>
      <div ref={page} className={s.page}>
        {elsewhere != null && <div className={s.elsewhere}>{elsewhere}</div>}
        <div className={s.middle} data-arrive-each>
          {ask}
        </div>
        {waits && (
          <div ref={below} className={s.below}>
            {/* Drawn with it: its lines arrive by their own choreography first, and move as a list after. */}
            <ListMotion within={page}>
              <section aria-labelledby={headingId} className={s.needs}>
                <Heading level={2} id={headingId} className={s.needsTitle} data-arrive>
                  {t.needs}
                </Heading>
                {groupsOf(needs).map(({ project, lines }) => (
                  <Group key={project.seed} project={project}>
                    {lines.map((need) => (
                      <Fragment key={need.key}>{need.line}</Fragment>
                    ))}
                  </Group>
                ))}
              </section>
              {since.length > 0 && <Since since={since} looked={looked} t={t} {...(onOpenEvent ? { onOpenEvent } : {})} />}
            </ListMotion>
          </div>
        )}
      </div>
    </>
  )
}

/** A chat open in the middle's place, under its bar and the way back home; Escape goes back too, once nothing in it has taken it. */
function Open({ t, chat, onBack, children }: { t: HomeText; chat: HomeOpenChat | undefined; onBack?: () => void; children: ReactNode }) {
  const keys = (event: KeyboardEvent<HTMLDivElement>) => {
    if (onBack === undefined || event.key !== 'Escape' || event.defaultPrevented || event.nativeEvent.isComposing) return
    if (overlaid() || (event.target instanceof Element && event.target.closest('[data-own-escape]') !== null)) return
    event.preventDefault()
    onBack()
  }
  return (
    <div className={s.open} onKeyDown={keys}>
      {onBack && <ChatBar back={t.back} backKey={t.backKey} onBack={onBack} title={chat?.title ?? ''} {...chat} />}
      <div className={s.chat}>{children}</div>
    </div>
  )
}

/** One project's calls, under its mark and name; the lines needn't say whose again. */
function Group({ project, children }: { project: ProjectRef; children: ReactNode }) {
  const id = useId()
  return (
    <section aria-labelledby={id} className={s.group}>
      <Heading level={3} id={id} className={s.groupHead} data-arrive data-move={`group:${project.seed}`}>
        <ProjectMark seed={project.seed} ink={project.ink} size={18} />
        {project.name}
      </Heading>
      <NeedList whose={false} headingLevel={4} data-arrive-each>
        {children}
      </NeedList>
    </section>
  )
}

/** What the loop did since you looked: one line, which opens to a line each. */
function Since({
  since,
  looked,
  t,
  onOpenEvent,
}: {
  since: readonly HomeEvent[]
  looked: string
  t: HomeText
  onOpenEvent?: (id: string) => void
}) {
  return (
    <Disclosure className={s.since} data-arrive>
      <DisclosureTrigger>
        <button type="button" className={s.sinceLine}>
          <span className={s.sinceWords}>{t.since(since.length, looked)}</span>
          <Caret />
        </button>
      </DisclosureTrigger>
      <Fold bleed={false}>
        <ul className={s.events}>
          {since.map(({ id, ...event }) => (
            <li key={id}>
              <SinceRow {...event} {...(onOpenEvent ? { onOpen: () => onOpenEvent(id) } : {})} />
            </li>
          ))}
        </ul>
      </Fold>
    </Disclosure>
  )
}
