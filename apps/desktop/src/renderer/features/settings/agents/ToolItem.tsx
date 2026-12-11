import { type ReactNode, type RefObject, useEffect, useRef } from 'react'

import { type Brand, BrandMark, Icon, type IconName } from '@althar/ui/foundations'
import { IconButton, Switch } from '@althar/ui/primitives'
import { SettingInfo, SettingItem, SettingNote, type ToolAgentView, type ToolHereState, toolWordsText } from '@althar/ui/setup'

import c from './ToolSections.module.css'

/*
 * A server or a skill on its page, as a module: its mark (a product's, else its first letter) or what it is, its name,
 * one fact under it (what waits first, else who gets it where that differs and what it runs or says), which of the
 * person's agents have it at its end, Remove… on hover where it is the person's own, and its switch, which gives it to
 * every role or none. Pressed, it opens in place of the page. With none yet, one quiet line, and where each agent keeps
 * its own under its ⓘ.
 */

export const toolText = {
  servers: {
    title: 'Your servers',
    add: 'Add a server',
    none: 'No MCP servers yet',
    where: 'Add one here, or to any of your agents: Althar reads each one’s own file.',
    whereLabel: 'Where your agents keep their servers',
    file: '.mcp.json',
    fileNote: 'Read from the .mcp.json at its root.',
    back: 'MCP servers',
    starters: 'Often added',
    startersNote: 'Each fills the form in; you choose which agents get it.',
    another: 'Another server',
    addOne: 'Add',
    sameNote:
      'Althar writes each server into Claude Code’s, Codex’s and OpenCode’s own settings, so each has them when you use it on its own. A server you add to one later goes to the others.',
  },
  skills: {
    title: 'Your skills',
    add: 'Add from GitHub',
    none: 'No skills yet',
    where: 'Add one from GitHub, or put a folder with a SKILL.md in any of your agents’ skill folders.',
    whereLabel: 'Where your agents keep their skills',
    fileNote: 'Read from its .claude/skills folder.',
    back: 'Skills',
    sameNote:
      'Althar links each skill into Claude Code’s, Codex’s and OpenCode’s skill folders, so each has them when you use it on its own. A skill you add to one later goes to the others.',
  },
  outside: 'Outside Althar',
  /** Every agent the person has, at a module's end. */
  every: 'Every agent',
  remove: (name: string) => `Remove ${name}…`,
  show: 'Show',
}

const and = toolWordsText.and

/** What a server runs or calls, short: its address without the scheme, or its command. */
export const shortRuns = (runs: string) => runs.replace(/^https?:\/\//, '').replace(/\/$/, '')

/** Whether an agent has it, as it stands there: set up by the person, added by Althar, or run its own way. */
const HAS: ReadonlySet<ToolHereState> = new Set(['in', 'added', 'differs'])

/** The person's agents that have it, by name. */
export const holdersOf = (here: Readonly<Record<string, ToolHereState>>, agents: readonly ToolAgentView[]) =>
  agents.filter((agent) => HAS.has(here[agent.id] ?? 'missing')).map((agent) => agent.name)

/** Which agents have it, as a module's end says it: every one, or them by name; nothing where none has. */
const asideOf = (holders: readonly string[], agents: readonly ToolAgentView[]) =>
  holders.length === 0 ? undefined : holders.length === agents.length && holders.length > 1 ? toolText.every : and(holders)

/** What waits first, under a module's name: it failed, in the danger colour; the person's to act on, in violet. */
export function Waits({ tone, children }: { tone: 'failed' | 'yours'; children: ReactNode }) {
  return <span className={tone === 'failed' ? c.failed : c.yours}>{children}</span>
}

/** Who gets it, where that differs, before what it runs: Leads only · mcp.linear.app/mcp. */
export function Fact({ reach, code, words }: { reach: string; code?: string; words?: string }) {
  if (code !== undefined)
    return (
      <>
        {reach !== '' && `${reach} · `}
        <code className={c.code}>{code}</code>
      </>
    )
  return <>{[reach, words ?? ''].filter((one) => one !== '').join(' · ')}</>
}

/** A module's picture: the product's mark, else the name's first letter, both on paper; or what it is, on ink. */
export function toolPicture(name: string, brand: Brand | undefined): { mark: ReactNode } {
  return {
    mark: brand === undefined ? <span className={c.letter}>{name.slice(0, 1).toUpperCase()}</span> : <BrandMark brand={brand} size={16} />,
  }
}

export interface ToolItemProps {
  /** Its key, which focus finds again on the way back from it opened. */
  id: string
  name: string
  picture: { mark: ReactNode } | { icon: IconName }
  /** One fact under its name. */
  detail: ReactNode
  /** The fact is only code. */
  mono?: boolean
  /** The agents that have it, by name. */
  holders: readonly string[]
  agents: readonly ToolAgentView[]
  /** Given to any role. */
  on: boolean
  onSwitch: (on: boolean) => void
  onOpen?: (() => void) | undefined
  /** Asks before it takes it out; only for the person's own. */
  onRemove?: (() => void) | undefined
}

/** A server or skill: opened by its name, given to every role or none by its switch, removed on hover where it may be. */
export function ToolItem({ id, name, picture, detail, mono = false, holders, agents, on, onSwitch, onOpen, onRemove }: ToolItemProps) {
  const aside = asideOf(holders, agents)
  return (
    <SettingItem
      {...picture}
      name={<span data-back={id}>{name}</span>}
      detail={detail}
      mono={mono}
      {...(aside === undefined ? {} : { aside })}
      {...(onOpen === undefined ? {} : { onOpen })}
      {...(onRemove === undefined
        ? {}
        : { actions: <IconButton icon="close" size="small" label={toolText.remove(name)} onClick={onRemove} /> })}
      control={<Switch checked={on} onChange={onSwitch} label={name} />}
    />
  )
}

/** None yet: one quiet line, and under its ⓘ how they get here and where each agent keeps its own. */
export function ToolsNone({
  words,
  about,
  label,
  agents,
  place,
}: {
  words: string
  about: string
  label: string
  agents: readonly ToolAgentView[]
  /** Where an agent keeps its own: its file, or its folder. */
  place: (agent: ToolAgentView) => string
}) {
  const places = agents.filter((agent) => place(agent) !== '')
  return (
    <SettingNote>
      {words}{' '}
      <SettingInfo text={{ label }}>
        {about}
        {places.length > 0 && (
          <dl className={c.places}>
            {places.map((agent) => (
              <div key={agent.id} className={c.place}>
                <dt>
                  {agent.brand === undefined ? <Icon name="plug" size={12} /> : <BrandMark brand={agent.brand} size={12} />}
                  {agent.name}
                </dt>
                <dd>{place(agent)}</dd>
              </div>
            ))}
          </dl>
        )}
      </SettingInfo>
    </SettingNote>
  )
}

/**
 * Back from one opened, focus goes to the module it came from, to its name, which opened it, where focus went with what
 * closed. `open` is the opened one's key, or null while the page shows; what opens one carries `data-back` with its key.
 */
export function useBackFocus(root: RefObject<HTMLElement | null>, open: string | null) {
  const was = useRef(open)
  useEffect(() => {
    const from = was.current
    was.current = open
    if (from === null || open !== null || root.current === null) return
    if (document.activeElement !== null && document.activeElement !== document.body) return
    const found = [...root.current.querySelectorAll<HTMLElement>('[data-back]')].find((one) => one.dataset.back === from)
    found?.closest('button')?.focus()
  }, [open, root])
}
