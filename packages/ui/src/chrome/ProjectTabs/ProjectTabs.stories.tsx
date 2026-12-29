import type { Meta, StoryObj } from '@storybook/react-vite'
import { type CSSProperties, useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { LOAD_BUSY, LOAD_SLOTS } from '../../fixtures/home/load'
import { MARKED } from '../../fixtures/world/marks'
import { CLAUDE_PLENTY, CODEX_PLENTY } from '../../fixtures/home/plan'
import { States, statesOn } from '../../storybook/States'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { ChromeButton } from '../ChromeButton/ChromeButton'
import { LoadMeter } from '../LoadMeter/LoadMeter'
import { Offline } from '../Offline/Offline'
import { PlanGauge } from '../PlanGauge/PlanGauge'
import { SignInEnds } from '../SignInEnds/SignInEnds'
import { UpdateReady } from '../UpdateReady/UpdateReady'
import { type ProjectTab, ProjectTabs, type ProjectTabsProps } from './ProjectTabs'

/* The projects on this Mac (marks.ts), with how many calls wait in each. */
const YOURS: Readonly<Record<string, number>> = { kestrel: 2, tessera: 1 }
const ALL: ProjectTab[] = MARKED.map((p) => ({
  id: p.id,
  name: p.name,
  seed: p.id,
  ink: p.ink,
  running: p.running,
  yours: YOURS[p.id] ?? 0,
}))
const byId = (id: string) => ALL.find((p) => p.id === id) ?? ALL[0]!

/* Many open, with a name too long for its tab. */
const MANY: ProjectTab[] = [
  ...ALL,
  ...['ledger', 'billing-web', 'infra', 'mobile-and-the-long-tail-of-platform-work'].map((id, i) => ({
    id,
    name: id,
    seed: id,
    ink: ALL[i % ALL.length]!.ink,
    running: i === 1,
    yours: i === 2 ? 3 : 0,
  })),
]

/* Twenty open, a few with work or calls: more than any window holds at full width. */
const TWENTY: ProjectTab[] = Array.from({ length: 20 }, (_, i) => {
  const base = ALL[i % ALL.length] ?? ALL[0]!
  const id = i < ALL.length ? base.id : `${base.id}-${i}`
  return { ...base, id, seed: id, name: i < ALL.length ? base.name : `${base.name} ${i}`, running: i % 5 === 1, yours: i % 7 === 3 ? 1 : 0 }
})

/*
 * The bar at the top of a window, with what the app keeps at its end: the machine's load, the plans' gauge and the quick
 * settings (the screen's own controls are its header's, under the bar); with `withSettings`, Althar's settings open in their
 * tab; `offline`, the computer offline, as the app's line says before them; `notices`, every line the window's bar can hold
 * at once: offline, an update ready and a sign-in that ends soon.
 */
function Window({
  initial,
  current: start = 'kestrel',
  withSettings = false,
  offline = false,
  notices = false,
  withAlthar = false,
  ...props
}: Partial<ProjectTabsProps> & {
  initial?: readonly ProjectTab[]
  withSettings?: boolean
  offline?: boolean
  notices?: boolean
  /** Althar's own tab, with its dot for an update not yet looked at. */
  withAlthar?: boolean
}) {
  const [open, setOpen] = useState<readonly ProjectTab[]>(initial ?? ALL.slice(0, 3))
  const [current, setCurrent] = useState<string | null>(start)
  const [settings, setSettings] = useState<'none' | 'open' | 'current'>(withSettings ? 'current' : 'none')
  const [althar, setAlthar] = useState<'none' | 'news' | 'open' | 'current'>(withAlthar ? 'news' : 'none')
  const others = ALL.filter((p) => !open.some((tab) => tab.id === p.id))
  return (
    <div>
      <ProjectTabs
        lights="drawn"
        tabs={open}
        current={current}
        yours={ALL.reduce((sum, p) => sum + p.yours, 0)}
        others={others}
        {...(settings === 'none'
          ? {}
          : {
              settings: {
                current: settings === 'current',
                onSelect: () => setSettings('current'),
                onClose: () => setSettings('none'),
              },
            })}
        {...(althar === 'none'
          ? {}
          : {
              althar: {
                current: althar === 'current',
                news: althar === 'news',
                onSelect: () => setAlthar('current'),
                onClose: () => setAlthar('none'),
              },
            })}
        onSelect={(id) => {
          setCurrent(id)
          if (settings === 'current') setSettings('open')
          if (althar === 'current') setAlthar('open')
        }}
        onClose={(id) => {
          const at = open.findIndex((tab) => tab.id === id)
          const rest = open.filter((tab) => tab.id !== id)
          setOpen(rest)
          if (id === current) setCurrent(rest[Math.min(at, rest.length - 1)]?.id ?? null)
        }}
        onReorder={(id, beforeId) => {
          const moved = open.find((tab) => tab.id === id)
          if (moved === undefined) return
          const rest = open.filter((tab) => tab.id !== id)
          const at = rest.findIndex((tab) => tab.id === beforeId)
          setOpen(at < 0 ? [...rest, moved] : [...rest.slice(0, at), moved, ...rest.slice(at)])
        }}
        onOpen={(id) => {
          setOpen([...open, byId(id)])
          setCurrent(id)
        }}
        onNewProject={fn()}
        end={
          <>
            <LoadMeter load={LOAD_BUSY} slots={LOAD_SLOTS} />
            <PlanGauge agents={[CLAUDE_PLENTY, CODEX_PLENTY]} />
            {(offline || notices) && <Offline />}
            {notices && (
              <>
                <UpdateReady version="0.1.1" onRestart={fn()} />
                <SignInEnds whose="Claude Code (work)" when="Mon 14:00" onSignIn={fn()} onDismiss={fn()} />
              </>
            )}
            <IconButton icon="gear" label="Settings" size="small" onClick={fn()} />
          </>
        }
        {...props}
      />
    </div>
  )
}

const meta = {
  title: 'Chrome/ProjectTabs',
  component: Window,
  parameters: { layout: 'fullscreen' },
} satisfies Meta<typeof Window>
export default meta
type Story = StoryObj<typeof meta>

/** Three projects open, one with the window: work runs in Kestrel and two calls wait there. */
export const InAProject: Story = {}
/** The home has the window; its tab counts what waits across every project. */
export const AtHome: Story = { args: { current: null } }
/** The computer is offline: one quiet line for the whole app, before the settings. */
export const WhileOffline: Story = { args: { offline: true } }

/**
 * Every line the bar can hold at once, offline, an update ready and a sign-in that ends soon: in a window narrower than
 * 1100px the sign-in's line goes short, its account left to its tooltip, so the bar never crowds.
 */
export const EveryLine: Story = { args: { notices: true } }
/** More open than fit: each tab gives way down to its mark and a few letters, and the tabs scroll. */
export const ManyOpen: Story = { args: { initial: MANY, current: 'billing-web' } }
/** Twenty open: every tab gives way down to its mark, and the tabs scroll, by wheel too. */
export const TwentyOpen: Story = { args: { initial: TWENTY, current: 'tessera-14' } }
/** Nothing open yet but the home. */
export const OnlyHome: Story = { args: { initial: [], current: null } }

/** Home has a close button where there is somewhere else to go: a project's tab, or the settings'. */
export const HomeClosable: Story = { args: { current: null, onCloseHome: fn() } }

/** Home dismissed: its mark at the bar's end reopens it, with the dot while calls wait in any project. */
export const HomeDismissed: Story = {
  args: { home: false, onOpenHome: fn() },
  play: async ({ canvasElement, args }) => {
    const bar = within(canvasElement)
    await expect(bar.queryByRole('button', { name: 'Close Home' })).toBeNull()
    await userEvent.click(bar.getByRole('button', { name: /^Home/ }))
    await expect(args.onOpenHome).toHaveBeenCalled()
  },
}
/** Every project open: the + starts a new project at once. */
export const EveryProjectOpen: Story = { args: { initial: ALL } }
/** In the app the system draws the lights; the bar keeps their space. */
export const NativeLights: Story = { args: { lights: 'space' } }
/** On GNOME: its buttons at the bar's end, close alone, as GNOME has it out of the box (ADR-098). */
export const OnGnome: Story = { args: { controls: { look: 'gnome', tone: 'adwaita', start: [], end: ['close'] } } }
/** On GNOME, in the dark, with minimize and maximize as the person's button-layout asks. */
export const OnGnomeDark: Story = {
  args: { controls: { look: 'gnome', tone: 'adwaita', start: [], end: ['minimize', 'maximize', 'close'] } },
  globals: { theme: 'dark' },
}
/** On Windows: caption buttons at the bar's end, its full height. */
export const OnWindows: Story = { args: { controls: { look: 'windows', start: [], end: ['minimize', 'maximize', 'close'] } } }
/** Where KWin, xfwm4 or Marco draws the frame, or a tiling compositor none: the bar draws no buttons. */
export const UnderTheSystemFrame: Story = { args: { lights: 'none' } }

export const SwitchingOpeningAndClosing: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const nav = within(c.getByRole('navigation', { name: 'Projects' }))
    await userEvent.click(nav.getByRole('button', { name: /^Halyard/ }))
    await expect(nav.getByRole('button', { name: /^Halyard/ })).toHaveAttribute('aria-current', 'page')
    // Closing the tab with the window gives it to the next.
    await userEvent.click(nav.getByRole('button', { name: 'Close Halyard' }))
    await expect(nav.queryByRole('button', { name: /^Halyard/ })).toBeNull()
    await expect(nav.getByRole('button', { name: /^Tessera, 1 call waits on you/ })).toHaveAttribute('aria-current', 'page')
    // The + offers the projects without a tab.
    await userEvent.click(nav.getByRole('button', { name: 'Open a project' }))
    const menu = within(await within(document.body).findByRole('menu'))
    await userEvent.click(menu.getByRole('menuitem', { name: 'Halyard' }))
    await expect(nav.getByRole('button', { name: /^Halyard/ })).toHaveAttribute('aria-current', 'page')
    await userEvent.click(nav.getByRole('button', { name: /^Home, 3 calls wait on you/ }))
    await expect(nav.getByRole('button', { name: /^Home/ })).toHaveAttribute('aria-current', 'page')
  },
}

/* The projects' tabs in order, by name. */
const order = (nav: ReturnType<typeof within>) =>
  nav
    .getAllByRole('button')
    .flatMap((button: HTMLElement) =>
      (/^(Kestrel|Halyard|Tessera|Ferrous)/.exec(button.getAttribute('aria-label') ?? button.textContent ?? '') ?? []).slice(1),
    )

/** A project's tab is dragged along the bar and the others give way; let go, it lands there. A press that doesn't move still switches to it, and the home's tab stays first. */
export const Reordering: Story = {
  args: { initial: ALL.slice(0, 4), current: 'kestrel' },
  play: async ({ canvasElement }) => {
    const nav = within(within(canvasElement).getByRole('navigation', { name: 'Projects' }))
    const tab = (name: string) => nav.getByRole('button', { name: new RegExp(`^${name}`) })
    await expect(order(nav)).toEqual(['Kestrel', 'Halyard', 'Tessera', 'Ferrous'])
    const from = tab('Kestrel').getBoundingClientRect()
    const to = tab('Ferrous').getBoundingClientRect()
    const y = from.top + 10
    await userEvent.pointer([
      { keys: '[MouseLeft>]', target: tab('Kestrel'), coords: { clientX: from.left + 20, clientY: y } },
      { coords: { clientX: from.left + 60, clientY: y } },
      { coords: { clientX: to.right - 10, clientY: y } },
      { keys: '[/MouseLeft]' },
    ])
    await expect(order(nav)).toEqual(['Halyard', 'Tessera', 'Ferrous', 'Kestrel'])
    // The home's tab is still first.
    await expect(nav.getAllByRole('button')[0]).toHaveAccessibleName(/^Home/)
    // By key: ⌥⇧← moves the focused tab one place back.
    tab('Kestrel').focus()
    await userEvent.keyboard('{Alt>}{Shift>}{ArrowLeft}{/Shift}{/Alt}')
    await expect(order(nav)).toEqual(['Halyard', 'Tessera', 'Kestrel', 'Ferrous'])
  },
}

/** A press whose release went elsewhere (off the tab, over the page) leaves nothing behind: hovering the tabs after it moves none. */
export const MissedRelease: Story = {
  args: { initial: ALL.slice(0, 4), current: 'kestrel' },
  play: async ({ canvasElement }) => {
    const nav = within(within(canvasElement).getByRole('navigation', { name: 'Projects' }))
    const tab = (name: string) => nav.getByRole('button', { name: new RegExp(`^${name}`) })
    const at = tab('Kestrel').getBoundingClientRect()
    const event = (type: string, buttons: number, clientX: number) =>
      new PointerEvent(type, { bubbles: true, pointerId: 7, isPrimary: true, button: 0, buttons, clientX, clientY: at.top + 10 })
    tab('Kestrel').dispatchEvent(event('pointerdown', 1, at.left + 20))
    // The release never arrives; the pointer comes back over a tab further along with no button down.
    const far = tab('Ferrous').getBoundingClientRect()
    tab('Kestrel').dispatchEvent(event('pointermove', 0, far.right - 10))
    tab('Kestrel').dispatchEvent(event('pointermove', 0, far.right - 5))
    await expect(order(nav)).toEqual(['Kestrel', 'Halyard', 'Tessera', 'Ferrous'])
    await expect(canvasElement.querySelectorAll('li[style*="transform"]')).toHaveLength(0)
  },
}

/** Althar's settings open in a tab of their own, beside the home's: pressing another tab keeps it, its × closes it. */
export const WithSettings: Story = {
  args: { withSettings: true },
  play: async ({ canvasElement }) => {
    const nav = within(within(canvasElement).getByRole('navigation', { name: 'Projects' }))
    await expect(nav.getByRole('button', { name: 'Settings' })).toHaveAttribute('aria-current', 'page')
    await userEvent.click(nav.getByRole('button', { name: /^Halyard/ }))
    await expect(nav.getByRole('button', { name: 'Settings' })).not.toHaveAttribute('aria-current')
    await expect(nav.getByRole('button', { name: /^Halyard/ })).toHaveAttribute('aria-current', 'page')
    await userEvent.click(nav.getByRole('button', { name: 'Settings' }))
    await expect(nav.getByRole('button', { name: 'Settings' })).toHaveAttribute('aria-current', 'page')
    await userEvent.click(nav.getByRole('button', { name: 'Close Settings' }))
    await expect(nav.queryByRole('button', { name: 'Settings' })).toBeNull()
  },
}

/** After an update, Althar's own tab, its quiet dot saying there's something new; opened, the dot goes; its × closes it. */
export const WithAltharsTab: Story = {
  args: { withAlthar: true },
  play: async ({ canvasElement }) => {
    const nav = within(within(canvasElement).getByRole('navigation', { name: 'Projects' }))
    const tab = nav.getByRole('button', { name: /^Althar/ })
    await expect(tab).toHaveAccessibleName('Althar, what’s new in this version')
    await userEvent.click(tab)
    await expect(nav.getByRole('button', { name: 'Althar' })).toHaveAttribute('aria-current', 'page')
    await expect(nav.getByRole('button', { name: /^Halyard/ })).not.toHaveAttribute('aria-current')
    await userEvent.click(nav.getByRole('button', { name: 'Close Althar' }))
    await expect(nav.queryByRole('button', { name: /^Althar/ })).toBeNull()
  },
}
export const WithAltharsTabDark: Story = { ...WithAltharsTab, globals: { theme: 'dark' } }

/** A page in a tab of its own, after the projects': named by its title, with the window while it is pressed; its × closes it. */
export const WithAPage: Story = {
  args: {
    current: null,
    pages: [{ id: 'task_refunds', title: 'Refunds · Acme', current: true, onSelect: fn(), onClose: fn() }],
  },
  play: async ({ canvasElement }) => {
    const nav = within(within(canvasElement).getByRole('navigation', { name: 'Projects' }))
    const pages = within(nav.getByRole('list', { name: 'Pages' }))
    await expect(pages.getByRole('button', { name: 'Refunds · Acme' })).toHaveAttribute('aria-current', 'page')
    await expect(nav.getByRole('button', { name: /^Home/ })).not.toHaveAttribute('aria-current')
  },
}
export const WithAPageDark: Story = { ...WithAPage, globals: { theme: 'dark' } }

/** The window on one of several workspaces: the home leads the bar, before its tabs, as the desktop puts it there (`start`). */
export const OnAWorkspace: Story = {
  args: {
    start: <ChromeButton icon="home" label="studio" kbd="⌘⇧H" />,
  },
  play: async ({ canvasElement }) => {
    const bar = within(canvasElement)
    const home = bar.getByRole('button', { name: 'studio' })
    const nav = bar.getByRole('navigation', { name: 'Projects' })
    // Before the tabs, in reading order.
    await expect(home.compareDocumentPosition(nav) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  },
}
export const OnAWorkspaceDark: Story = { ...OnAWorkspace, globals: { theme: 'dark' } }

/** With another project to open, New project is the + menu's last item; with none, the + starts one at once. */
export const StartingANewProject: Story = {
  args: { onNewProject: fn() },
  play: async ({ args, canvasElement }) => {
    const nav = within(within(canvasElement).getByRole('navigation', { name: 'Projects' }))
    await userEvent.click(nav.getByRole('button', { name: 'Open a project' }))
    const menu = within(await within(document.body).findByRole('menu'))
    await userEvent.click(menu.getByRole('menuitem', { name: /New project/ }))
    await expect(args.onNewProject).toHaveBeenCalledOnce()
  },
}

/** Every project open: the + is New project itself. */
export const NewProjectAtOnce: Story = {
  args: { initial: ALL, onNewProject: fn() },
  play: async ({ args, canvasElement }) => {
    const nav = within(within(canvasElement).getByRole('navigation', { name: 'Projects' }))
    await userEvent.click(nav.getByRole('button', { name: 'New project' }))
    await expect(args.onNewProject).toHaveBeenCalledOnce()
  },
}

/* The bar needs a window's width, not a thread's: each cell takes the whole row. */
const WINDOW_WIDE = { '--measure': '100vw' } as CSSProperties

/* Every kind of tab with a × and a dot: the home's and a project's with calls waiting, and Althar's with its news. */
const DOTTED = <Window withAlthar onCloseHome={fn()} />

/**
 * A tab's dot and its × share one place at its end: the dot at rest, turning into the × when the tab is pointed at or
 * the × is reached by keyboard, the name where it was. Here every tab is forced into each state at once.
 */
export const DotIntoClose: Story = {
  render: () => (
    <div style={WINDOW_WIDE}>
      <States
        size="thread"
        cells={[
          { state: 'at rest', node: DOTTED },
          { state: 'hover', node: DOTTED },
          { state: 'focus', node: DOTTED },
        ]}
      />
    </div>
  ),
  parameters: statesOn({ hover: 'nav li', focus: 'nav li > button:last-child', pressed: 'nav li' }),
}
export const DotIntoCloseDark: Story = { ...DotIntoClose, globals: { theme: 'dark' } }

export const AllStates: Story = {
  render: () => (
    <div style={WINDOW_WIDE}>
      <States
        size="thread"
        cells={[
          { state: 'in a project', node: <Window /> },
          { state: 'at home', node: <Window current={null} /> },
          { state: 'many open', node: <Window initial={MANY} current="billing-web" /> },
          { state: 'only home', node: <Window initial={[]} current={null} /> },
          { state: 'hover', node: <Window /> },
          { state: 'focus', node: <Window /> },
          { state: 'pressed', node: <Window /> },
        ]}
      />
    </div>
  ),
  // On Halyard's tab, beside Kestrel's, which has the window.
  parameters: statesOn({
    hover: 'nav li:nth-child(3)',
    focus: 'nav li:nth-child(3) > button:first-child',
    pressed: 'nav li:nth-child(3) > button:first-child',
  }),
}
