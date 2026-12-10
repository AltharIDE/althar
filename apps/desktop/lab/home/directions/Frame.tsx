import { Fragment, type ReactNode, useEffect, useId, useRef, useState } from 'react'

import { ModelPick, Composer } from '@althar/ui/composer'
import { Brand, Icon, ProjectMark } from '@althar/ui/foundations'
import { NeedList, ProjectList, type ProjectListItem, type ProjectRef } from '@althar/ui/home'
import { Button, Heading, IconButton, LiveDot, Menu, MenuItem, type ModelInfo } from '@althar/ui/primitives'
import type { HomeNeed, HomeProps } from '@althar/ui/screens'

import { TaskView } from '../../../src/renderer/features/task/TaskView'
import { useTask } from '../../../src/renderer/features/task/useTask'
import { ago } from '../../../src/renderer/shared/words/time'
import { type Chat, KEEP_DAYS } from './chats/engine'
import s from './Frame.module.css'

/*
 * What the directions share: the home's frame (a middle that scrolls, the projects at the side, as today), what needs
 * you as today's lines gathered by project, the composer a new chat starts from, and a chat open on the real
 * conversation (TaskView, as an aside shows it).
 */

/** The projects' list, as the home makes it from what it's given. */
export const projectListOf = (props: HomeProps): ProjectListItem[] =>
  props.projects.map((p) => ({
    id: p.id,
    project: p.project,
    yours: p.yours,
    tasks: props.running
      .filter((run) => run.project.seed === p.project.seed)
      .map((run) => ({ id: run.id, ...(run.status === undefined ? {} : { status: run.status }) })),
    ...(p.note === undefined ? {} : { note: p.note }),
  }))

/** The home's frame: its middle, and beside it the projects (or what a direction puts there). */
export function Frame({ props, children, side, wide }: { props: HomeProps; children: ReactNode; side?: ReactNode; wide?: boolean }) {
  return (
    <div className={s.home}>
      <main className={s.stream}>
        <div className={wide === true ? s.wideColumn : s.column}>{children}</div>
      </main>
      <aside className={s.side}>
        <ProjectList
          projects={projectListOf(props)}
          {...(props.onOpenProject ? { onOpenProject: props.onOpenProject } : {})}
          {...(props.onNewProject ? { onNewProject: props.onNewProject } : {})}
          {...(props.onTalk ? { onTalk: props.onTalk } : {})}
          {...(props.onProjectSettings ? { onProjectSettings: props.onProjectSettings } : {})}
        />
        {side}
      </aside>
    </div>
  )
}

/** The needs gathered by project, each where its first one is. */
const groupsOf = (needs: readonly HomeNeed[]) => {
  const groups = new Map<string, { project: ProjectRef; lines: HomeNeed[] }>()
  for (const need of needs) {
    const group = groups.get(need.project.seed) ?? { project: need.project, lines: [] }
    group.lines.push(need)
    groups.set(need.project.seed, group)
  }
  return [...groups.values()]
}

/** What needs you, as today's home gathers it, under a section's heading rather than the page's. */
export function Needs({ needs, title = 'Needs you' }: { needs: readonly HomeNeed[]; title?: string }) {
  const id = useId()
  if (needs.length === 0) return null
  return (
    <section aria-labelledby={id} className={s.needs}>
      <Heading level={2} id={id} className={s.section}>
        {title}
      </Heading>
      {groupsOf(needs).map(({ project, lines }) => (
        <div key={project.seed} className={s.group}>
          <Heading level={3} className={s.groupHead}>
            <ProjectMark seed={project.seed} ink={project.ink} size={18} />
            {project.name}
          </Heading>
          <NeedList whose={false} headingLevel={4}>
            {lines.map((need) => (
              <Fragment key={need.key}>{need.line}</Fragment>
            ))}
          </NeedList>
        </div>
      ))}
    </section>
  )
}

/** A section's heading, as the directions title what they add. */
export function Section({ title, children, end, className }: { title: string; children: ReactNode; end?: ReactNode; className?: string }) {
  const id = useId()
  return (
    <section aria-labelledby={id} className={className ?? s.block}>
      <div className={s.sectionRow}>
        <Heading level={2} id={id} className={s.section}>
          {title}
        </Heading>
        {end}
      </div>
      {children}
    </section>
  )
}

const OPUS: ModelInfo = {
  id: 'claude-opus-5-5',
  name: 'Claude Opus 5.5',
  short: 'Opus 5.5',
  mark: Brand.Anthropic,
  runtime: 'claude-code',
  context: 1000,
  efforts: ['Low', 'Medium', 'High', 'Max'],
}
const SOL: ModelInfo = {
  id: 'gpt-6.2-sol',
  name: 'GPT-6.2 Sol',
  short: 'GPT-6.2 Sol',
  mark: Brand.OpenAI,
  runtime: 'codex',
  context: 400,
  efforts: ['Low', 'Medium', 'High', 'Extra high'],
}
const SONNET: ModelInfo = { ...OPUS, id: 'claude-sonnet-5-5', name: 'Claude Sonnet 5.5', short: 'Sonnet 5.5' }

/** Who a chat goes to: the person's pins, Opus first. */
export function ChatPicker() {
  const [model, setModel] = useState(OPUS)
  const [effort, setEffort] = useState<string | null>('Medium')
  return (
    <ModelPick
      model={model}
      pinned={[OPUS, SONNET, SOL]}
      effort={effort}
      defaultEffort="Medium"
      onChange={(id) => setModel([OPUS, SONNET, SOL].find((one) => one.id === id) ?? OPUS)}
      onEffort={setEffort}
      owner="Chat"
      variant="quiet"
      placement="below"
    />
  )
}

/** The composer a new chat starts from: the kit's own, with the person's models. */
export function ChatComposer({
  onSend,
  placeholder = 'Ask anything',
  suggestion,
  className,
  autoFocus,
  hint,
  where,
}: {
  onSend: (text: string) => void
  placeholder?: string
  suggestion?: string
  className?: string
  autoFocus?: boolean
  hint?: string
  /** Before the model: where what's asked goes (E's project picker). */
  where?: ReactNode
}) {
  const [value, setValue] = useState('')
  const field = useRef<HTMLTextAreaElement>(null)
  useEffect(() => {
    if (autoFocus === true) field.current?.focus()
  }, [autoFocus])
  return (
    <Composer
      value={value}
      onChange={setValue}
      onSubmit={(text) => {
        if (text.trim() === '') return
        setValue('')
        onSend(text.trim())
      }}
      placeholder={placeholder}
      picker={
        where === undefined ? (
          <ChatPicker />
        ) : (
          <span className={s.pickers}>
            {where}
            <span className={s.pickersRule} aria-hidden="true" />
            <ChatPicker />
          </span>
        )
      }
      {...(suggestion === undefined ? {} : { suggestion })}
      {...(hint === undefined ? {} : { hint })}
      inputRef={field}
      {...(className === undefined ? {} : { className })}
    />
  )
}

/** A chat open: its conversation and composer, the real ones, with what the direction puts over the composer. */
export function ChatPane({ threadId, onBack, bar }: { threadId: string; onBack: () => void; bar?: ReactNode }) {
  const model = useTask(threadId)
  return (
    <div className={s.pane}>
      <TaskView model={model} onBack={onBack} aside={{ bar: bar ?? null }} />
    </div>
  )
}

/** Over an open chat's composer: Make it a task in a project, and Clear, which throws it away now. */
export function ChatMoves({
  projects,
  onTask,
  onClear,
  note,
  placement = 'above',
}: {
  projects: readonly ProjectRef[]
  onTask: (project: ProjectRef) => void
  /** Without it, no Clear: where the chat's own New chat throws it away. */
  onClear?: () => void
  note?: string
  /** Where its menu of projects opens: above, over a composer; below, under a header. */
  placement?: 'above' | 'below'
}) {
  return (
    <div className={s.moves}>
      <Menu
        label="Make it a task in"
        trigger={
          <Button size="small" variant="quiet" icon="work">
            Make it a task
          </Button>
        }
        placement={placement}
      >
        {projects.map((project) => (
          <MenuItem
            key={project.seed}
            lead={<ProjectMark seed={project.seed} ink={project.ink} size={16} />}
            onSelect={() => onTask(project)}
          >
            {project.name}
          </MenuItem>
        ))}
      </Menu>
      {onClear !== undefined && (
        <Button size="small" variant="quiet" icon="close" onClick={onClear}>
          Clear
        </Button>
      )}
      {note !== undefined && <span className={s.note}>{note}</span>}
    </div>
  )
}

/** A chat's row in a list of them: its title, a still live dot while its agent is at it, and when it was last said to. */
export function ChatRow({ chat, current, onOpen, now }: { chat: Chat; current?: boolean; onOpen: () => void; now: string }) {
  return (
    <button type="button" className={s.chatRow} aria-current={current === true ? 'true' : undefined} onClick={onOpen}>
      <Icon name="comment" size={14} className={s.chatIcon} />
      <span className={s.chatTitle}>{chat.title}</span>
      {chat.running ? <LiveDot /> : <span className={s.chatAgo}>{ago(chat.latestAt, new Date(now))}</span>}
    </button>
  )
}

/** Where a chat that became a task went, said once. */
export const movedWords = (title: string, project: string) => `“${title}” is a task in ${project} now.`

const DAY_MS = 86_400_000

/** The day a chat clears itself: a week after its last word. */
export const clearsOn = (chat: Chat) =>
  new Date(new Date(chat.latestAt).getTime() + KEEP_DAYS * DAY_MS).toLocaleDateString('en-GB', { weekday: 'long' })

/** What its agent last said, as one plain line: no marks, no table. */
export const previewOf = (chat: Chat): string | undefined => {
  for (let i = chat.items.length - 1; i >= 0; i -= 1) {
    const item = chat.items[i]!
    if (item.kind !== 'agent_message') continue
    const lines = item.content.text
      .split('\n')
      .map((line) => line.trim())
      .filter((line) => line !== '' && !line.startsWith('|'))
    const line = lines.at(-1)
    if (line !== undefined) return line.replace(/\*\*|`|\*/g, '')
  }
  return undefined
}

/** Over an open chat: the way back home, its title, and the day it clears. */
export function ChatHead({ chat, onBack, end }: { chat: Chat; onBack: () => void; end?: ReactNode }) {
  return (
    <header className={s.head}>
      <button type="button" className={s.back} onClick={onBack}>
        <Icon name="chevronL" size={14} />
        Home
      </button>
      <span className={s.headRule} aria-hidden="true" />
      <Heading level={1} className={s.headTitle}>
        {chat.title}
      </Heading>
      <span className={s.headClears}>Clears {clearsOn(chat)}</span>
      {end !== undefined && <span className={s.headEnd}>{end}</span>}
    </header>
  )
}

/** A chat open over the whole middle: its head, the conversation, and over its composer Make it a task and Clear. */
export function OpenChat({
  chat,
  projects,
  onBack,
  onMoved,
  onClear,
}: {
  chat: Chat
  projects: readonly ProjectRef[]
  onBack: () => void
  onMoved: (project: ProjectRef) => void
  onClear: () => void
}) {
  return (
    <div className={s.fill}>
      <ChatHead chat={chat} onBack={onBack} />
      <div className={s.fillPane}>
        <ChatPane threadId={chat.threadId} onBack={onBack} bar={<ChatMoves projects={projects} onTask={onMoved} onClear={onClear} />} />
      </div>
    </div>
  )
}

/** This Mac's chats, under the projects: the latest first, New chat, and where one made a task went. */
export function ChatList({
  chats,
  open,
  now,
  onOpen,
  onNew,
  moved,
}: {
  chats: readonly Chat[]
  open: string | null
  now: string
  onOpen: (threadId: string) => void
  onNew: () => void
  moved: string | null
}) {
  const id = useId()
  return (
    <section className={s.chats} aria-labelledby={id}>
      <div className={s.chatsHead}>
        <Heading level={2} id={id} className={s.chatsTitle}>
          Chats
        </Heading>
        <IconButton icon="plus" size="small" label="New chat" onClick={onNew} />
      </div>
      <div className={s.rows}>
        {chats.map((one) => (
          <ChatRow key={one.threadId} chat={one} now={now} current={one.threadId === open} onOpen={() => onOpen(one.threadId)} />
        ))}
      </div>
      {moved !== null && <p className={s.moved}>{moved}</p>}
      <p className={s.foot}>A chat clears itself after {KEEP_DAYS} days of quiet.</p>
    </section>
  )
}
