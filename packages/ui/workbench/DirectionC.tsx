import { Fragment, useEffect, useRef, useState } from 'react'

import { ProjectTabs } from '../src/chrome/ProjectTabs/ProjectTabs'
import { WindowButtons } from '../src/chrome/WindowButtons/WindowButtons'
import { Icon } from '../src/foundations/Icon/Icon'
import { Button } from '../src/primitives/Button/Button'
import { IconButton } from '../src/primitives/IconButton/IconButton'
import { cx } from '../src/lib/dom/cx'
import type { ComputerId } from './data'
import type { DirectionProps } from './DirectionA'
import { ComputerWorkspace, Into, nameOf, ProjectScreen, waitingOf } from './Parts'
import s from './workbench.module.css'

/*
 * C: computers as tab groups. The bar groups its tabs by computer: each
 * computer's group opens with its own Home tab, named by the computer (This
 * Mac, runner-1), then that computer's projects, with a quiet line between
 * groups. Pressing the Home tab of the group that has the window folds its
 * projects away to that one tab, and again brings them back. Only the group
 * with the window gives way when the bar is short; in the narrowest window
 * the others fold to their computer's tab. A workspace whose connection dropped
 * folds and dims its group, with Reconnect beside its Home tab.
 * Ctrl+1 (⌘1 on a Mac) is this computer's Home.
 */

type Where = { readonly computer: ComputerId; readonly tab: string | null }

export function DirectionC({ computers, on, links, onReconnect, answers, onAnswer, narrow }: DirectionProps) {
  const [where, setWhere] = useState<Where>({ computer: on, tab: null })
  const [open, setOpen] = useState<Readonly<Record<string, ReadonlyArray<string>>>>({})
  const [folded, setFolded] = useState<ReadonlyArray<string>>([])
  const bar = useRef<HTMLDivElement>(null)
  // The foot's `h` puts the window on another computer: its Home, from where the window was.
  const [wasOn, setWasOn] = useState(on)
  if (wasOn !== on) {
    setWasOn(on)
    setWhere({ computer: on, tab: null })
  }
  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key === '1') {
        event.preventDefault()
        setWhere({ computer: 'here', tab: null })
      }
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [])
  const openOf = (id: ComputerId) => open[id] ?? computers.find((c) => c.id === id)?.open ?? []
  const computer = computers.find((c) => c.id === where.computer) ?? computers[0]
  if (computer === undefined) return null
  return (
    <>
      <div className={s.bar} ref={bar}>
        <WindowButtons look="dots" buttons={['close', 'minimize', 'maximize']} side="start" className={s.lights} />
        {computers.map((c, i) => {
          const link = links[c.id] ?? 'up'
          const mine = openOf(c.id)
          const has = where.computer === c.id
          // In a narrow window the groups without it fold to their computer's tab, so nothing is pushed over another.
          // A workspace whose connection dropped folds too: its tabs can't open until it's back.
          const isFolded = folded.includes(c.id) || (narrow && !has) || (link === 'down' && !has)
          return (
            <Fragment key={c.id}>
              {i > 0 && <span className={s.sep} aria-hidden="true" />}
              <span
                className={cx(s.tabGroup, has && s.activeGroup, isFolded && s.foldedGroup, link === 'down' && s.groupDown)}
                data-group={c.id}
              >
                <ProjectTabs
                  lights="none"
                  aria-label={nameOf(c)}
                  className={s.groupStrip}
                  text={{ home: nameOf(c), label: `${nameOf(c)}’s projects` }}
                  tabs={
                    isFolded
                      ? []
                      : c.projects
                          .filter((p) => mine.includes(p.id))
                          .map((p) => ({
                            id: p.id,
                            name: p.ref.name,
                            seed: p.ref.seed,
                            ink: p.ref.ink,
                            running: p.running && link !== 'down',
                            yours: waitingOf(
                              c.needs.filter((n) => n.project.seed === p.id),
                              answers,
                            ),
                          }))
                  }
                  others={
                    isFolded
                      ? []
                      : c.projects
                          .filter((p) => !mine.includes(p.id))
                          .map((p) => ({ id: p.id, name: p.ref.name, seed: p.ref.seed, ink: p.ref.ink, running: false, yours: 0 }))
                  }
                  // Only the group with the window has a tab with it.
                  current={has ? where.tab : '—'}
                  yours={waitingOf(c.needs, answers)}
                  onSelect={(tab) => {
                    // The Home tab of the group with the window, pressed again: its projects fold away, or come back.
                    if (tab === null && has && where.tab === null)
                      setFolded((was) => (was.includes(c.id) ? was.filter((one) => one !== c.id) : [...was, c.id]))
                    setWhere({ computer: c.id, tab })
                  }}
                  onOpen={(id) => {
                    setOpen((was) => ({ ...was, [c.id]: [...mine, id] }))
                    setFolded((was) => was.filter((one) => one !== c.id))
                    setWhere({ computer: c.id, tab: id })
                  }}
                  {...(i === 0 && !isFolded ? { onNewProject: () => undefined } : {})}
                  onClose={(id) => {
                    setOpen((was) => ({ ...was, [c.id]: mine.filter((one) => one !== id) }))
                    if (has && where.tab === id) setWhere({ computer: c.id, tab: null })
                  }}
                />
                {isFolded && mine.length > 0 && (
                  <Button
                    size="small"
                    variant="quiet"
                    className={s.unfold}
                    aria-label={`${mine.length} more of ${nameOf(c)}’s projects`}
                    onClick={() => {
                      setFolded((was) => was.filter((one) => one !== c.id))
                      if (narrow) setWhere({ computer: c.id, tab: null })
                    }}
                  >
                    +{mine.length}
                  </Button>
                )}
                {link === 'down' && (
                  <Button size="small" className={s.reconnect} onClick={() => onReconnect(c.id)}>
                    Reconnect
                  </Button>
                )}
              </span>
            </Fragment>
          )
        })}
        <span className={s.barEnd}>
          <IconButton icon="gear" label="Settings" kbd="Ctrl+," size="small" />
        </span>
        {/* Each group's Home tab carries its computer's mark, in place of Althar's. */}
        <Into
          within={bar}
          selector="[data-group] nav > ul:first-child > li:first-child > button"
          at="start"
          keyOf={(button) => button.closest<HTMLElement>('[data-group]')?.dataset['group'] ?? null}
          render={(id) => {
            const c = computers.find((one) => one.id === id)
            if (c === undefined) return null
            return (
              <Icon
                name={c.kind === 'local' ? 'computer' : links[c.id] === 'down' ? 'unlinked' : 'home'}
                size={14}
                className={s.groupMark}
              />
            )
          }}
        />
      </div>
      <div className={cx(s.body, links[computer.id] === 'down' && s.stale)}>
        {where.tab === null ? (
          <ComputerWorkspace
            key={computer.id}
            computer={computer}
            answers={answers}
            onAnswer={onAnswer}
            onOpenProject={(id) => {
              setOpen((was) => ({
                ...was,
                [computer.id]: openOf(computer.id).includes(id) ? openOf(computer.id) : [...openOf(computer.id), id],
              }))
              setWhere({ computer: computer.id, tab: id })
            }}
            onNewProject={() => undefined}
          />
        ) : (
          <ProjectScreen
            key={`${computer.id}:${where.tab}`}
            computer={computer}
            projectId={where.tab}
            answers={answers}
            onAnswer={onAnswer}
          />
        )}
      </div>
    </>
  )
}
