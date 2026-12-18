import type { Meta, StoryObj } from '@storybook/react-vite'
import { cloneElement, isValidElement, type ReactNode, useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { ProjectTabs } from '../../chrome/ProjectTabs/ProjectTabs'
import { ChatOpen, HomeAsk } from '../../fixtures/home/HomeAsk'
import { CHATS, CHATS_ARCHIVED } from '../../fixtures/home/chats'
import {
  DECISION,
  HALYARD,
  KESTREL,
  PROJECT_LIST,
  PROJECTS_QUIET,
  PUBLISH,
  READY,
  RUNNING,
  RUNNING_QUIET,
  SIGNED_OUT,
  SINCE,
  SINCE_QUIET,
  STUCK,
  TESSERA,
} from '../../fixtures/home/home'
import { MARKED, SEEDS } from '../../fixtures/world/marks'
import { ProjectInk } from '../../foundations/ProjectMark/drawing'
import { TaskStatus } from '../../foundations/vocabulary'
import { ChatList, type ChatListItem } from '../../home/ChatList/ChatList'
import { NeedLine, type NeedLineProps } from '../../home/NeedLine/NeedLine'
import { OtherWorkspaces } from '../../home/OtherWorkspaces/OtherWorkspaces'
import type { ProjectRef } from '../../home/ProjectWord/ProjectWord'
import { Button } from '../../primitives/Button/Button'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { States } from '../../storybook/States'
import { Home, type HomeNeed, type WorkspaceProject, type HomeProps, type HomeRun } from './Home'
import s from './Home.stories.module.css'

const meta = {
  title: 'Screens/Home',
  component: Home,
  parameters: { layout: 'fullscreen' },
  args: {
    running: RUNNING,
    since: SINCE,
    looked: '3 h ago',
    projects: PROJECT_LIST,
    onOpenEvent: fn(),
    onOpenProject: fn(),
    onTalk: fn(),
    onNewProject: fn(),
  },
} satisfies Meta<typeof Home>
export default meta
type Story = StoryObj<typeof meta>

/* ---- the window around the home: its one bar, as the app draws it ---- */

/* `open`: the projects whose tabs are open, when not all of them; `still`: nothing running in any of them. */
function Window({
  waiting,
  open,
  still = false,
  children,
}: {
  waiting: number
  open?: readonly string[]
  still?: boolean
  children: ReactNode
}) {
  return (
    <div className={s.window}>
      <ProjectTabs
        lights="drawn"
        tabs={MARKED.filter((p) => open === undefined || open.includes(p.id)).map((p) => ({
          id: p.id,
          name: p.name,
          seed: p.id,
          ink: p.ink,
          running: p.running && !still,
          yours: 0,
        }))}
        current={null}
        yours={waiting}
        onSelect={fn()}
        onClose={fn()}
        end={<IconButton icon="gear" label="Settings" kbd="⌘," size="small" />}
      />
      <div className={s.body}>{children}</div>
    </div>
  )
}

/* ---- the home as the window fills it: the place to ask, the chats, and a chat open in the middle ---- */

/** A chat opened from the side, or sent back home; one open made a task, or archived. */
const openChat = fn()
const goneHome = fn()
const madeTask = fn()
const archived = fn()

/** What the window puts in the home's slots, on this Mac or a home that isn't the person's computer (`computer` null). */
interface FilledProps {
  chatItems?: readonly ChatListItem[]
  archivedItems?: readonly ChatListItem[]
  /** The chat open at first, by id. */
  opened?: string
  computer?: string | null
}

function Filled({ chatItems = CHATS, archivedItems = CHATS_ARCHIVED, opened, computer, ...props }: HomeProps & FilledProps) {
  const [open, setOpen] = useState(opened)
  // Pins and titles as the person changed them here.
  const [pins, setPins] = useState<Record<string, boolean>>({})
  const [titles, setTitles] = useState<Record<string, string>>({})
  const item = chatItems.find((chat) => chat.id === open)
  const rows = chatItems.map((chat) => ({ ...chat, title: titles[chat.id] ?? chat.title, pinned: pins[chat.id] ?? chat.pinned === true }))
  return (
    <Home
      {...props}
      ask={<HomeAsk {...(computer === undefined ? {} : { computer })} />}
      chats={
        <ChatList
          chats={rows}
          archived={archivedItems}
          {...(open === undefined ? {} : { open })}
          onOpen={(id) => {
            openChat(id)
            setOpen(id)
          }}
          onNew={() => setOpen(undefined)}
          onPin={fn()}
          onArchive={fn()}
        />
      }
      open={open === undefined ? undefined : <ChatOpen />}
      {...(open === undefined || item === undefined
        ? {}
        : {
            openChat: {
              title: titles[open] ?? item.title,
              pinned: pins[open] ?? item.pinned === true,
              onPin: (pinned) => setPins((now) => ({ ...now, [open]: pinned })),
              onRename: (title) => setTitles((now) => ({ ...now, [open]: title })),
              projects: props.projects.map(({ id, project }) => ({ id, project })),
              onMakeTask: madeTask,
              onArchive: () => {
                archived(open)
                setOpen(undefined)
              },
            },
          })}
      onBack={() => {
        goneHome()
        setOpen(undefined)
      }}
    />
  )
}

/* ---- what waits on you, answered where it is or opened as the task ---- */

/** Opens a call's task, by its call. */
const openTask = fn()

/** What was said to a call answered here: the line's kind once answered, and what stands where its answers were. */
interface Said {
  kind: string
  said: string
  note: string
  denied?: boolean
}

function Day({ troubled = false, ...props }: Omit<HomeProps, 'needs' | 'waiting'> & FilledProps & { troubled?: boolean }) {
  const [answers, setAnswers] = useState<Record<string, Said>>({})
  const answer = (id: string, said: Said) => setAnswers((now) => ({ ...now, [id]: said }))

  const cards: { id: string; project: ProjectRef; node: ReactNode }[] = [
    ...(troubled
      ? [
          {
            id: 'signin',
            project: SIGNED_OUT.project,
            node: (
              <NeedLine
                kind={SIGNED_OUT.kind}
                project={SIGNED_OUT.project}
                task={SIGNED_OUT.task}
                title={SIGNED_OUT.title}
                brief={SIGNED_OUT.because}
                actions={
                  <Button
                    size="small"
                    variant="signal"
                    icon="terminal"
                    onClick={() => answer('signin', { kind: 'Signed in', said: 'Codex', note: 'the review on 88 carries on' })}
                  >
                    Sign in to Codex
                  </Button>
                }
              />
            ),
          },
          {
            id: 'stuck',
            project: STUCK.project,
            node: (
              <NeedLine
                kind={STUCK.kind}
                project={STUCK.project}
                task={STUCK.task}
                title={STUCK.title}
                brief={STUCK.because}
                actions={
                  <>
                    <Button
                      size="small"
                      onClick={() => answer('stuck', { kind: 'Stopped', said: 'Spike C', note: 'Compare runs on A and B', denied: true })}
                    >
                      Stop the spike
                    </Button>
                    <Button
                      size="small"
                      variant="signal"
                      onClick={() => answer('stuck', { kind: 'Started afresh', said: 'On Codex', note: 'a different agent this time' })}
                    >
                      Try it on Codex
                    </Button>
                  </>
                }
              />
            ),
          },
        ]
      : []),
    {
      id: 'publish',
      project: PUBLISH.project,
      node: (
        <NeedLine
          kind={PUBLISH.kind}
          project={PUBLISH.project}
          task={PUBLISH.task}
          title={PUBLISH.title}
          command={PUBLISH.command}
          actions={
            <>
              <Button
                size="small"
                onClick={() => answer('publish', { kind: 'Denied', said: 'Once', note: 'the lead hears why at Release', denied: true })}
              >
                Deny
              </Button>
              <Button
                size="small"
                variant="signal"
                onClick={() => answer('publish', { kind: 'Allowed', said: 'Once', note: 'in Halyard' })}
              >
                Allow once
              </Button>
            </>
          }
        />
      ),
    },
    ...(troubled
      ? []
      : [
          {
            id: 'accept',
            project: READY.project,
            node: (
              <NeedLine
                kind={READY.kind}
                project={READY.project}
                task={READY.task}
                title={READY.title}
                onOpen={() => openTask('accept')}
                brief={`${READY.change.repo} #${READY.change.number} · checks passed · +${READY.change.add} −${READY.change.del}`}
                actions={
                  <Button size="small" onClick={() => openTask('accept')}>
                    Review
                  </Button>
                }
              />
            ),
          },
          {
            id: 'decision',
            project: DECISION.project,
            node: (
              <NeedLine
                kind={DECISION.kind}
                project={DECISION.project}
                task={DECISION.task}
                title={DECISION.title}
                onOpen={() => openTask('decision')}
                brief={DECISION.options.map((o) => o.label).join('  or  ')}
                actions={
                  <Button size="small" onClick={() => openTask('decision')}>
                    Decide
                  </Button>
                }
              />
            ),
          },
        ]),
  ]
  const waiting = cards.filter((c) => !answers[c.id])
  // each project's dot and count follow the calls this day shows
  const projects = props.projects.map((p) => ({ ...p, yours: waiting.filter((c) => c.project.seed === p.id).length }))

  return (
    <Window waiting={waiting.length}>
      <Filled
        {...props}
        projects={projects}
        needs={cards.map(({ id, project, node }) => {
          const said = answers[id]
          // Answered, a line stays where it was, quiet: its kind says which way, and what was said stands where its answers were.
          return said && isValidElement<NeedLineProps>(node)
            ? {
                key: id,
                project,
                answered: true,
                line: cloneElement(node, {
                  kind: said.kind,
                  actions: undefined,
                  answer: { said: said.said, note: said.note, ...(said.denied ? { denied: true } : {}) },
                  focusOnMount: true,
                }),
              }
            : { key: id, project, line: node }
        })}
      />
    </Window>
  )
}

/** Nothing waits on you: the place to ask, the light at its foot, and nothing under the composer. */
function AtRest(props: HomeProps & FilledProps) {
  return (
    <Window waiting={0}>
      <Filled {...props} needs={[]} />
    </Window>
  )
}

/** A busy afternoon: three calls across projects under the composer, five tasks running, and what the loop did in the three hours since you looked. Answer the permission where it is; Review and Decide open the task. */
export const Busy: Story = {
  render: (args) => <Day {...args} />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement)
    await expect(canvas.getByRole('heading', { name: 'Needs you', level: 2 })).toBeInTheDocument()
    await userEvent.click(canvas.getByRole('button', { name: 'Allow once' }))
    // The line stays where it was, quiet: allowed, once.
    await expect(await canvas.findByText('Allowed')).toBeInTheDocument()
    await userEvent.click(canvas.getByRole('button', { name: 'Decide' }))
    await expect(openTask).toHaveBeenCalledWith('decision')
  },
}
export const BusyDark: Story = { render: (args) => <Day {...args} />, globals: { theme: 'dark' } }

/** A quiet morning: nothing waits on you, one task runs. The place to ask and Althar's light are the home at rest. */
export const Quiet: Story = {
  args: { running: RUNNING_QUIET, since: SINCE_QUIET, looked: 'last night, 23:40', projects: PROJECTS_QUIET },
  render: (args) => <AtRest {...args} />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement)
    await expect(canvas.queryByRole('heading', { name: 'Needs you' })).toBeNull()
    await expect(canvas.getByRole('button', { name: /^Ask Althar to/ })).toBeInTheDocument()
  },
}
export const QuietDark: Story = { ...Quiet, globals: { theme: 'dark' } }

/** An idea pressed goes into the composer, as a sentence of its own. */
export const TakingAnIdea: Story = {
  ...Quiet,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement)
    await userEvent.click(canvas.getByRole('button', { name: 'Ask Althar to free up space on this Mac' }))
    await expect(canvas.getByRole('textbox', { name: 'Ask anything' })).toHaveValue('Free up space on this Mac')
  },
}

/**
 * A chat open takes the middle, under its bar: the way back home and its title, on the conversation's edges, and Pin and
 * its options at the end. The side stays, its row chosen. Back, or Escape, comes home.
 */
export const OpenChat: Story = {
  args: { running: RUNNING_QUIET, since: SINCE_QUIET, projects: PROJECTS_QUIET },
  render: (args) => (
    <Window waiting={0}>
      <Filled {...args} opened="c-slow" />
    </Window>
  ),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement)
    await expect(canvas.queryByRole('button', { name: /^Ask Althar to/ })).toBeNull()
    await expect(canvas.getByRole('heading', { level: 2, name: 'Why is my Mac slow' })).toBeInTheDocument()
    // Pinned from its bar, and its pin taken off again.
    const middle = within(canvas.getByRole('main'))
    await userEvent.click(middle.getByRole('button', { name: 'Pin' }))
    await userEvent.click(middle.getByRole('button', { name: 'Unpin' }))
    await expect(middle.getByRole('button', { name: 'Pin' })).toBeInTheDocument()
    await userEvent.click(canvas.getByRole('button', { name: 'Back to Home' }))
    await expect(goneHome).toHaveBeenCalled()
    await expect(canvas.getByRole('button', { name: /^Ask Althar to/ })).toBeInTheDocument()
    // Opened from the side, it is in the middle again; Escape in its composer goes home.
    await userEvent.click(canvas.getByRole('button', { name: /^Why is my Mac slow/ }))
    await expect(openChat).toHaveBeenCalledWith('c-slow')
    await userEvent.click(canvas.getByRole('textbox', { name: 'Ask Althar' }))
    await userEvent.keyboard('{Escape}')
    await expect(canvas.getByRole('button', { name: /^Ask Althar to/ })).toBeInTheDocument()
    // Open again, to be seen.
    await userEvent.click(canvas.getByRole('button', { name: /^Why is my Mac slow/ }))
  },
}
export const OpenChatDark: Story = { ...OpenChat, globals: { theme: 'dark' } }

/** The chat's options, from its bar: Rename, Make it a task in one of the projects, and Archive. */
export const OpenChatOptions: Story = {
  ...OpenChat,
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Chat options' }))
    const menu = await within(document.body).findByRole('menu', { name: 'Chat options' })
    await expect(within(menu).getByRole('menuitem', { name: 'Archive' })).toBeInTheDocument()
  },
}

/** The app's narrowest window, 880 by 600: the side narrows, the composer keeps the middle, the calls scroll under it. */
export const Narrowest: Story = {
  render: (args) => (
    <div className={s.narrowest}>
      <Day {...args} />
    </div>
  ),
}

/** A call comes to a home at rest: it arrives under the composer, and when it is answered and gone, the home rests again. */
function CallComing(args: HomeProps) {
  const [calling, setCalling] = useState(false)
  const needs: HomeNeed[] = calling
    ? [
        {
          key: 'publish',
          project: PUBLISH.project,
          line: (
            <NeedLine
              kind={PUBLISH.kind}
              project={PUBLISH.project}
              task={PUBLISH.task}
              title={PUBLISH.title}
              command={PUBLISH.command}
              actions={
                <Button size="small" variant="signal" onClick={() => setCalling(false)}>
                  Allow once
                </Button>
              }
            />
          ),
        },
      ]
    : []
  return (
    <Window waiting={needs.length}>
      <div className={s.toggle}>
        <Button size="small" onClick={() => setCalling((now) => !now)}>
          {calling ? 'Take the call back' : 'A call comes'}
        </Button>
      </div>
      <Filled {...args} needs={needs} />
    </Window>
  )
}
export const CallComes: Story = {
  args: { running: RUNNING_QUIET, since: SINCE_QUIET, projects: PROJECTS_QUIET },
  render: (args) => <CallComing {...args} />,
}

/* What waits in the person's other workspaces, as the window on this one says it at the top. */
const openWorkspace = fn()
const ELSEWHERE = (
  <OtherWorkspaces
    workspaces={[
      { id: 'studio', name: 'studio', icon: 'home', yours: 2 },
      { id: 'cloud', name: 'Althar Cloud', icon: 'cloud', yours: 1 },
      { id: 'vps', name: 'vps', icon: 'home', yours: 0 },
    ]}
    onOpen={openWorkspace}
  />
)

/** The window on one of several workspaces: what waits in the others is a line at the top, each a press away; a home where nothing waits isn't named. */
export const WithOtherWorkspaces: Story = {
  args: { elsewhere: ELSEWHERE },
  render: (args) => <Day {...args} />,
  play: async ({ canvasElement }) => {
    const line = within(within(canvasElement).getByRole('navigation', { name: 'In your other workspaces' }))
    await expect(line.queryByRole('button', { name: /^vps/ })).toBeNull()
    await userEvent.click(line.getByRole('button', { name: 'studio, 2 things need you there' }))
    await expect(openWorkspace).toHaveBeenCalledWith('studio')
  },
}
export const WithOtherWorkspacesDark: Story = { ...WithOtherWorkspaces, globals: { theme: 'dark' } }

/** Nothing waits on this home, and something does in another: the line is over the place to ask. */
export const AtRestWithOtherWorkspaces: Story = {
  args: {
    running: RUNNING_QUIET,
    since: SINCE_QUIET,
    looked: 'last night, 23:40',
    projects: PROJECTS_QUIET,
    elsewhere: ELSEWHERE,
  },
  render: (args) => <AtRest {...args} />,
}

/** A home that isn't the person's own computer, as a server: no chat on no project, so what is asked goes to a project, and no chats beside. */
export const NotThisComputer: Story = {
  args: { running: RUNNING_QUIET, since: SINCE_QUIET, projects: PROJECTS_QUIET },
  render: (args) => (
    <Window waiting={0}>
      <Home {...args} ask={<HomeAsk computer={null} />} />
    </Window>
  ),
}

/* Four tasks at work, the four this Mac runs at once, and two more waiting their turn in Halyard. */
const AT_WORK: HomeRun[] = [
  { id: 't88', project: TESSERA, title: 'Tokens for the project inks' },
  { id: 'm418', project: KESTREL, title: 'Repair token refresh on privilege change' },
  { id: 'm424', project: KESTREL, title: 'Find a shape for webhook queue sharding' },
  { id: 'h207', project: HALYARD, title: 'Rate-limit the admin routes per token' },
  { id: 'h209', project: HALYARD, title: 'Retry failed upstream calls with backoff', status: TaskStatus.Queued },
  { id: 'h211', project: HALYARD, title: 'Log the retries', status: TaskStatus.Queued },
]

/** Every agent this Mac runs at once is busy: the next tasks wait their turn, and their project says why. They start on their own. */
export const WaitingForAFreeAgent: Story = {
  args: {
    running: AT_WORK,
    since: SINCE_QUIET,
    looked: 'an hour ago',
    projects: PROJECTS_QUIET,
    text: {
      projects: { queued: (n) => `${n === 1 ? 'Waiting' : `${n} waiting`}: 4 of 4 agents busy` },
    },
  },
  render: (args) => <AtRest {...args} />,
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('2 waiting: 4 of 4 agents busy')).toBeInTheDocument()
  },
}

/** Something's wrong: a task stuck and another held for a sign-in. What needs a person comes first. */
export const SomethingWrong: Story = {
  args: {
    running: RUNNING.map((run) =>
      run.id === 'm424' ? { ...run, status: TaskStatus.Yours } : run.id === 't88' ? { ...run, status: TaskStatus.Paused } : run,
    ),
  },
  render: (args) => <Day {...args} troubled />,
}

/* ---- a heavy day: many projects, many tasks in progress ---- */

const INKS = Object.values(ProjectInk)
const MANY_PROJECTS: WorkspaceProject[] = [
  ...PROJECT_LIST,
  ...SEEDS.slice(4).map((seed, i) => ({
    id: seed,
    project: { seed, ink: INKS[i % INKS.length]!, name: seed.charAt(0).toUpperCase() + seed.slice(1).replace(/-/g, ' ') },
    yours: 0,
    note: i % 3 === 0 ? 'Last task last week' : 'Last task 11 days ago',
  })),
]
/** Two tasks or so in most of the busy projects, a few held or waiting for a free agent. */
const MANY_RUNNING: HomeRun[] = MANY_PROJECTS.slice(0, 12).flatMap((p, i) =>
  Array.from({ length: (i % 3) + 1 }, (_, k) => {
    const base = RUNNING[(i + k) % RUNNING.length]!
    return {
      ...base,
      id: `${p.id}-${k}`,
      project: p.project,
      ...(i === 6 && k === 0 ? { status: TaskStatus.Paused } : {}),
      ...(i === 9 && k === 1 ? { status: TaskStatus.Queued } : {}),
    }
  }),
)

/** Sixteen projects and two dozen tasks: the middle is still only the place to ask and what needs you; the side scrolls, the quiet projects folded, the chats under them. */
export const HeavyDay: Story = {
  args: { running: MANY_RUNNING, projects: MANY_PROJECTS },
  render: (args) => <Day {...args} troubled />,
}

/** Without a way to start a project, the projects' head has no button. */
export const WithoutOpeningAFolder: Story = {
  args: { onNewProject: undefined, running: RUNNING_QUIET, since: SINCE_QUIET, projects: PROJECTS_QUIET },
  render: (args) => <AtRest {...args} />,
}

/** One project, opened today, with no task yet and no chat: the place to ask, and the chats' list saying how one gets there. */
export const FirstProject: Story = {
  args: { since: [], running: [], projects: [{ id: 'kestrel', project: KESTREL, yours: 0, note: 'No tasks yet', fresh: true }] },
  render: (args) => (
    <Window waiting={0} open={['kestrel']} still>
      <Filled {...args} needs={[]} chatItems={[]} archivedItems={[]} />
    </Window>
  ),
}

export const AllStates: Story = {
  render: (args) => (
    <States
      size="thread"
      cells={[
        {
          state: 'busy',
          node: (
            <div className={s.cell}>
              <Day {...args} />
            </div>
          ),
        },
        {
          state: 'quiet',
          node: (
            <div className={s.cell}>
              <AtRest {...args} {...Quiet.args} />
            </div>
          ),
        },
        {
          state: 'a chat open',
          node: (
            <div className={s.cell}>
              <Window waiting={0}>
                <Filled {...args} {...OpenChat.args} opened="c-slow" />
              </Window>
            </div>
          ),
        },
        {
          state: 'something wrong',
          node: (
            <div className={s.cell}>
              <Day {...args} {...SomethingWrong.args} troubled />
            </div>
          ),
        },
      ]}
    />
  ),
}
