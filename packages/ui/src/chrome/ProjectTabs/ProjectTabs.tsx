import { type CSSProperties, type ReactNode, useEffect, useRef, useState } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { modKey } from '../../foundations/keys'
import { Logo } from '../../foundations/Logo/Logo'
import { ProjectMark } from '../../foundations/ProjectMark/ProjectMark'
import type { ProjectInk } from '../../foundations/ProjectMark/drawing'
import { cx } from '../../lib/dom/cx'
import { ListMotion } from '../../lib/motion/ListMotion'
import type { RootProps } from '../../lib/dom/props'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { Tooltip } from '../../primitives/HoverCard/HoverCard'
import { Menu, MenuGroup, MenuItem, MenuSeparator } from '../../primitives/Menu/Menu'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import { ChromeButton } from '../ChromeButton/ChromeButton'
import type { TitleBarProps } from '../TitleBar/TitleBar'
import { dotControls, type WindowControls, WindowButtons } from '../WindowButtons/WindowButtons'
import s from './ProjectTabs.module.css'
import { type Dragging, useReorder } from '../../lib/motion/useReorder'

/*
 * The top of the window, and its one bar: a tab for the home, then one for
 * each project the person keeps open, so going from one project to another
 * is one press; at the other end, what the screen under it puts there (its
 * views, what waits on you, its menu). Each project's tab carries its mark,
 * with the running arc while work runs there, and a violet dot after its
 * name while anything there waits on you; the home's has the dot while
 * anything waits in any project. How many is read out, not shown. Each tab
 * is as wide as its name; the × shows on the one pointed at, where its dot
 * was, the dot turning into it. The + opens one
 * of the other projects, or a new project in a tab of its own; with no other
 * project to open, it opens the new one at once. However many are open,
 * the home's tab stays put; the others give way together, down to their
 * marks, and past that they scroll, by wheel too, fading at the side where
 * more are, with a menu of them all. A project's tab is dragged along the
 * bar to change the order, the others giving way; the home's stays first.
 * While Althar's settings are open they
 * have a tab too, beside the home's, as the app's and no project's: a gear
 * and their name, closed by its ×. After them, Althar's own tab, its news:
 * sparks and its name, with a quiet dot while an update hasn't been looked
 * at, closed by its × until the next. On macOS the system draws the traffic
 * lights over its start, so it keeps their space; where the system draws
 * none, the same three dots are the window's own buttons (close, minimize,
 * maximize), and the app behind them does what they ask. Before the tabs,
 * the window may put what they belong to: the home it's on (`start`).
 */

/** A project as its tab shows it. */
export interface ProjectTab {
  id: string
  name: string
  /** What its mark is drawn from: what stays when it is renamed, such as its id. */
  seed: string
  ink: ProjectInk
  /** Work runs there. */
  running: boolean
  /** Calls waiting on you there. */
  yours: number
  /** It stays where it is, at the end, and nothing is dropped after it: a project still being made. */
  fixed?: boolean
}

/** A web page in a tab of its own, after the projects' (ADR-100). */
export interface PageTab {
  /** Whose page it is: the task or project it came from. */
  id: string
  /** Its page's title, or its address where it has none. */
  title: string
  /** It has the window: no other tab does. */
  current: boolean
  onSelect: () => void
  onClose: () => void
}

/** Althar's own tab: what's new in an update, and what's coming next. */
export interface AltharTab {
  /** It has the window: no other tab does. */
  current: boolean
  /** An update the person hasn't looked at yet: a quiet dot, not the violet of what waits on them. */
  news?: boolean
  onSelect: () => void
  /** Closed, it goes until the next update. */
  onClose?: () => void
}

/** Althar's settings, while they have a tab of their own. */
export interface SettingsTab {
  /** It has the window: no other tab does. */
  current: boolean
  onSelect: () => void
  onClose: () => void
}

export interface ProjectTabsText {
  label: string
  home: string
  /** The settings' tab, and closing it. */
  settings: string
  closeSettings: string
  /** Althar's own tab, closing it, and what its dot says. */
  althar: string
  closeAlthar: string
  news: string
  close: (name: string) => string
  /** The pages' tabs, as a list. */
  pages: string
  /** Read after a tab's count. */
  yours: (n: number) => string
  running: string
  open: string
  others: string
  newProject: string
  newProjectKbd: string
  /** The menu of every open project, when more are open than fit. */
  all: string
  /** The window's own buttons, where the system draws none. */
  closeWindow: string
  minimizeWindow: string
  maximizeWindow: string
  restoreWindow: string
}

export const projectTabsText: ProjectTabsText = {
  label: 'Projects',
  home: 'Home',
  settings: 'Settings',
  closeSettings: 'Close Settings',
  althar: 'Althar',
  closeAlthar: 'Close Althar',
  news: 'what’s new in this version',
  close: (name) => `Close ${name}`,
  pages: 'Pages',
  yours: (n) => (n === 1 ? '1 call waits on you' : `${n} calls wait on you`),
  running: 'work running',
  open: 'Open a project',
  others: 'Other projects',
  newProject: 'New project',
  newProjectKbd: modKey('N'),
  all: 'All open projects',
  closeWindow: 'Close the window',
  minimizeWindow: 'Minimize the window',
  maximizeWindow: 'Maximize the window',
  restoreWindow: 'Restore the window',
}

export type ProjectTabsProps = RootProps<
  'header',
  {
    home?: boolean
    onCloseHome?: () => void
    onOpenHome?: () => void
    tabs: readonly ProjectTab[]
    /** The tab that has the window: a project's id, or null for the home. The settings' own tab, where it has the window, says so itself. */
    current: string | null
    /** A tab was pressed: a project's id, or null for the home. */
    onSelect: (id: string | null) => void
    /** A tab was pointed at or reached by keyboard, before it is pressed, a project's or (null) the home's: what it shows can be read ahead. */
    onPreview?: (id: string | null) => void
    onClose: (id: string) => void
    /** A project's tab was moved: `id` goes before `beforeId`, or to the end where that is null. The home's tab and the settings' stay first. Without it, tabs stay where they are. */
    onReorder?: (id: string, beforeId: string | null) => void
    /** Calls waiting on you across every project, on the home's tab. */
    yours?: number
    /** The projects without a tab, which the + offers. */
    others?: readonly ProjectTab[]
    /** Althar's settings, beside the home's tab, while they are open. */
    settings?: SettingsTab
    /** Althar's own tab, after the settings'. */
    althar?: AltharTab
    /** Web pages in tabs of their own, after the projects'. */
    pages?: readonly PageTab[]
    /** Gives one of the others a tab. Without it, the + offers none of them. */
    onOpen?: (id: string) => void
    /** Starts a new project, in a tab of its own. Without it or any others to open, there is no +. */
    onNewProject?: () => void
    /** Before the tabs, after the window's buttons: what they belong to, such as the home the window is on. */
    start?: ReactNode
    /** At the far end: what the screen under the tabs puts in the bar. */
    end?: ReactNode
    /** space: reserve the Mac's traffic lights. overlay: respect the system's overlay. drawn: draw the buttons. none: no buttons. */
    lights?: TitleBarProps['lights']
    /** The window's own buttons, where the system draws none (lights='drawn'). */
    onCloseWindow?: () => void
    onMinimize?: () => void
    /** Maximizes, or restores what it maximized. */
    onToggleMaximize?: () => void
    /** The window is maximized: the third button restores it. */
    maximized?: boolean
    /** With lights='drawn': which buttons, whose manner, at which end (the desktop's, ADR-098); Althar's dots at the start where not given. */
    controls?: WindowControls
    text?: Partial<ProjectTabsText>
  }
>

/** Something waits on you: a violet dot beside a tab's name, and how many read out after it. */
function Yours({ n, text }: { n: number; text: ProjectTabsText }) {
  if (n === 0) return null
  return (
    <>
      <span className={s.yours} aria-hidden="true" />
      <VisuallyHidden>, {text.yours(n)}</VisuallyHidden>
    </>
  )
}

/** Where the tabs end as laid out: a tab still sliding into its place shows further on, and makes no more room to scroll. */
const laidOutEnd = (list: HTMLElement) => {
  const last = list.lastElementChild
  return last instanceof HTMLElement ? last.offsetLeft + last.offsetWidth : 0
}

/** How far a tab is from its place while one is dragged: the dragged one by the pointer, the others as they give way. */
const tabShift = (dragging: Dragging | null, id: string): CSSProperties | undefined => {
  if (dragging === null) return undefined
  const x = dragging.id === id ? dragging.offset : (dragging.shifts[id] ?? 0)
  return x === 0 ? undefined : { transform: `translateX(${x}px)` }
}

export function ProjectTabs({
  home = true,
  onCloseHome,
  onOpenHome,
  tabs,
  current: route,
  onSelect,
  onPreview,
  onClose,
  onReorder,
  yours = 0,
  others = [],
  settings,
  althar,
  pages,
  onOpen,
  onNewProject,
  start,
  end,
  lights = 'space',
  onCloseWindow,
  onMinimize,
  onToggleMaximize,
  maximized = false,
  controls = dotControls,
  className,
  text,
  ...rest
}: ProjectTabsProps) {
  const t = { ...projectTabsText, ...text }
  const onSettings = settings?.current === true
  // While the settings' tab, Althar's, or a page's, has the window, neither the home's nor a project's does.
  const elsewhere = onSettings || althar?.current === true || (pages ?? []).some((page) => page.current)
  const current = elsewhere ? undefined : route
  const offered = onOpen ? others : []
  const list = useRef<HTMLUListElement>(null)
  // Where the projects' tabs scroll to, when more are open than fit: more before, more after.
  const [more, setMore] = useState({ before: false, after: false })
  useEffect(() => {
    const element = list.current
    if (element === null) return
    const measure = () => {
      const before = element.scrollLeft > 1
      const after = element.scrollLeft + element.clientWidth < laidOutEnd(element) - 1
      setMore((was) => (was.before === before && was.after === after ? was : { before, after }))
    }
    // A wheel that turns up and down moves them across, as a trackpad does.
    const wheel = (event: WheelEvent) => {
      if (Math.abs(event.deltaY) <= Math.abs(event.deltaX) || element.scrollWidth <= element.clientWidth) return
      element.scrollLeft += event.deltaY
      event.preventDefault()
    }
    measure()
    element.addEventListener('scroll', measure, { passive: true })
    element.addEventListener('wheel', wheel, { passive: false })
    const resized = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure)
    resized?.observe(element)
    return () => {
      element.removeEventListener('scroll', measure)
      element.removeEventListener('wheel', wheel)
      resized?.disconnect()
    }
  }, [tabs.length])
  // The tab with the window is kept in sight, clear of the fading edge: by where it is laid out, not where it shows while it
  // slides there (a tab closed before it), so the bar isn't left scrolled to where the tab was.
  useEffect(() => {
    const element = list.current
    const tab = element?.querySelector<HTMLElement>('[aria-current="page"]')?.parentElement
    if (element == null || tab == null) return
    const clear = Number.parseFloat(getComputedStyle(element).scrollPaddingInlineStart) || 0
    const from = Math.max(0, tab.offsetLeft - clear)
    const to = Math.min(laidOutEnd(element) - element.clientWidth, tab.offsetLeft + tab.offsetWidth + clear - element.clientWidth)
    if (element.scrollLeft > from) element.scrollLeft = from
    else if (element.scrollLeft < to) element.scrollLeft = to
  }, [current, tabs.length])
  const movable = tabs.findIndex((tab) => tab.fixed === true)
  const { dragging, bind } = useReorder({
    ids: tabs.map((tab) => tab.id),
    movable: movable < 0 ? tabs.length : movable,
    list,
    onReorder,
  })
  const windowButtons = (side: 'start' | 'end') =>
    lights !== 'drawn' || controls[side].length === 0 ? null : (
      <WindowButtons
        look={controls.look}
        {...(controls.tone === undefined ? {} : { tone: controls.tone })}
        buttons={controls[side]}
        side={side}
        onClose={onCloseWindow}
        onMinimize={onMinimize}
        onToggleMaximize={onToggleMaximize}
        maximized={maximized}
        text={{ close: t.closeWindow, minimize: t.minimizeWindow, maximize: t.maximizeWindow, restore: t.restoreWindow }}
      />
    )
  const windowEnd = windowButtons('end')
  return (
    <header
      className={cx(s.strip, lights === 'overlay' && s.overlay, windowEnd !== null && s[`end-${controls.look}`], className)}
      data-drag=""
      {...rest}
    >
      {lights === 'drawn'
        ? windowButtons('start')
        : lights === 'space' && (
            <span className={s.lights} aria-hidden="true">
              <i />
              <i />
              <i />
            </span>
          )}
      {start !== undefined && <div className={s.start}>{start}</div>}
      <nav className={s.nav} aria-label={t.label}>
        <ul className={s.pinned}>
          {home && (
            <li className={cx(s.tab, s.home, current === null && s.current)}>
              <button
                type="button"
                className={s.select}
                aria-current={current === null ? 'page' : undefined}
                onClick={() => onSelect(null)}
                onPointerEnter={() => onPreview?.(null)}
                onFocus={() => onPreview?.(null)}
              >
                <Logo size={15} className={s.logo} />
                <span className={s.name}>{t.home}</span>
                <Yours n={yours} text={t} />
              </button>
              {onCloseHome && <IconButton icon="close" label={t.close(t.home)} size="small" className={s.close} onClick={onCloseHome} />}
            </li>
          )}
          {settings !== undefined && (
            <li className={cx(s.tab, s.project, onSettings && s.current)}>
              <button type="button" className={s.select} aria-current={onSettings ? 'page' : undefined} onClick={settings.onSelect}>
                <Icon name="gear" size={15} className={s.logo} />
                <span className={s.name}>{t.settings}</span>
              </button>
              <IconButton icon="close" label={t.closeSettings} size="small" className={s.close} onClick={settings.onClose} />
            </li>
          )}
          {althar !== undefined && (
            <li className={cx(s.tab, s.project, althar.current && s.current)}>
              <button
                type="button"
                className={s.select}
                aria-current={althar.current ? 'page' : undefined}
                // Named whole, so every reader says it as one: "Althar, what's new in this version".
                aria-label={althar.news === true ? `${t.althar}, ${t.news}` : undefined}
                onClick={althar.onSelect}
              >
                <Icon name="news" size={15} className={s.logo} />
                <span className={s.name}>{t.althar}</span>
                {althar.news === true && <span className={cx(s.yours, s.news)} aria-hidden="true" />}
              </button>
              {althar.onClose !== undefined && (
                <IconButton icon="close" label={t.closeAlthar} size="small" className={s.close} onClick={althar.onClose} />
              )}
            </li>
          )}
        </ul>
        {/* A tab opened grows in, a closed one fades, and the rest close up; dragged, the tabs are the drag's to move. */}
        <ListMotion within={list} enter="grow" still={dragging !== null}>
          <ul className={cx(s.tabs, dragging !== null && s.sorting, more.before && s.moreBefore, more.after && s.moreAfter)} ref={list}>
            {tabs.map((tab) => (
              <li
                key={tab.id}
                data-move={tab.id}
                className={cx(s.tab, s.project, tab.id === current && s.current, dragging?.id === tab.id && s.lifted)}
                style={tabShift(dragging, tab.id)}
              >
                <button
                  type="button"
                  className={s.select}
                  aria-current={tab.id === current ? 'page' : undefined}
                  onClick={() => onSelect(tab.id)}
                  onPointerEnter={() => onPreview?.(tab.id)}
                  onFocus={() => onPreview?.(tab.id)}
                  {...bind(tab.id)}
                >
                  {/* The dot after its name says what waits; the mark says only that work runs. */}
                  <ProjectMark seed={tab.seed} ink={tab.ink} size={15} running={tab.running} className={s.mark} />
                  <span className={s.name}>{tab.name}</span>
                  {tab.running && <VisuallyHidden>, {t.running}</VisuallyHidden>}
                  <Yours n={tab.yours} text={t} />
                </button>
                <IconButton icon="close" label={t.close(tab.name)} size="small" className={s.close} onClick={() => onClose(tab.id)} />
              </li>
            ))}
          </ul>
        </ListMotion>
        {pages !== undefined && pages.length > 0 && (
          <ul className={cx(s.pinned, s.pages)} aria-label={t.pages}>
            {pages.map((page) => (
              <li key={page.id} className={cx(s.tab, s.project, page.current && s.current)}>
                <button type="button" className={s.select} aria-current={page.current ? 'page' : undefined} onClick={page.onSelect}>
                  <Icon name="globe" size={15} className={s.logo} />
                  <span className={s.name}>{page.title}</span>
                </button>
                <IconButton icon="close" label={t.close(page.title)} size="small" className={s.close} onClick={page.onClose} />
              </li>
            ))}
          </ul>
        )}
        {(more.before || more.after) && (
          <Menu label={t.all} align="end" width={260} trigger={<ChromeButton icon="list" label={t.all} compact className={s.plus} />}>
            {tabs.map((tab) => (
              <MenuItem
                key={tab.id}
                lead={<ProjectMark seed={tab.seed} ink={tab.ink} size={15} running={tab.running} />}
                hint={tab.yours > 0 ? <Yours n={tab.yours} text={t} /> : undefined}
                onSelect={() => onSelect(tab.id)}
              >
                {tab.name}
              </MenuItem>
            ))}
          </Menu>
        )}
        {/* Home dismissed: its mark comes back to reopen it, with the dot while anything waits in any project. */}
        {!home && onOpenHome && (
          <Tooltip label={t.home} placement="below">
            <button type="button" className={s.reopenHome} onClick={onOpenHome}>
              <Logo size={15} className={s.logo} />
              <VisuallyHidden>{t.home}</VisuallyHidden>
              <Yours n={yours} text={t} />
            </button>
          </Tooltip>
        )}
        {offered.length === 0 && onNewProject && (
          <ChromeButton icon="plus" label={t.newProject} kbd={t.newProjectKbd} compact className={s.plus} onClick={onNewProject} />
        )}
        {offered.length > 0 && (
          <Menu label={t.open} align="start" width={260} trigger={<ChromeButton icon="plus" label={t.open} compact className={s.plus} />}>
            <MenuGroup label={t.others}>
              {offered.map((other) => (
                <MenuItem
                  key={other.id}
                  lead={<ProjectMark seed={other.seed} ink={other.ink} size={15} running={other.running} />}
                  hint={other.yours > 0 ? <Yours n={other.yours} text={t} /> : undefined}
                  onSelect={() => onOpen?.(other.id)}
                >
                  {other.name}
                </MenuItem>
              ))}
            </MenuGroup>
            {onNewProject && <MenuSeparator />}
            {onNewProject && (
              <MenuItem icon="plus" kbd={t.newProjectKbd} onSelect={onNewProject}>
                {t.newProject}
              </MenuItem>
            )}
          </Menu>
        )}
      </nav>
      {end !== undefined && <div className={s.end}>{end}</div>}
      {windowEnd}
    </header>
  )
}
