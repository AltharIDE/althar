import { type ReactNode, useId, useState } from 'react'

import { commandStartOf, hostOf, runsOutside } from '@althar/contracts'
import { Icon } from '@althar/ui/foundations'
import { Field, Kbd } from '@althar/ui/primitives'

import { commandGroups, domainOf, groupOfTyped, programOf, siteGroups } from './sandboxGroups'
import s from './SandboxList.module.css'

/*
 * A sandbox list, opened: a field to add to it at the top, which says where what's typed will go before it goes (or
 * that it's there already, lighting it up), and why it can't go once Enter is pressed; then its entries by what
 * they're for (sandboxGroups.ts), each a token whose program or domain stands out, so what sorts them is what the eye
 * finds. What's added lights up where it landed.
 */

export type SandboxKind = 'commands' | 'hosts'

export const sandboxListText = {
  commands: { add: 'Add a command, as it starts', unit: ['command', 'commands'] },
  hosts: { add: 'Add a site, such as registry.npmjs.org', unit: ['site', 'sites'] },
  goes: 'Goes in',
  already: 'Already in',
  remove: (value: string) => `Take out ${value}`,
  /** Why what's typed can't go in, in a line. */
  refused: {
    notASite: 'Not a site: a name such as registry.npmjs.org',
    wildSite: 'One site at a time, such as pkgs.example.com',
    bun: 'A line that starts with bun always runs in the sandbox; bunx ones can go',
    noCommand: 'How the command starts, such as vite or bunx vp test',
  },
} as const

/** How many a list has, in words. */
export const countOf = (list: SandboxKind, values: ReadonlyArray<string>) =>
  `${values.length} ${values.length === 1 ? sandboxListText[list].unit[0] : sandboxListText[list].unit[1]}`

/** What was typed, as the list keeps it; null where it can't be one of its entries. */
const entryOf = (list: SandboxKind, typed: string) =>
  typed.trim() === '' ? null : list === 'hosts' ? hostOf(typed) : commandStartOf(typed)

/** Why what was typed can't go in. */
const refusalOf = (list: SandboxKind, typed: string) => {
  const r = sandboxListText.refused
  if (list === 'hosts') return typed.includes('*') ? r.wildSite : r.notASite
  return runsOutside(typed) ? r.noCommand : r.bun
}

/** An entry with what sorts it standing out: a command's program, a site's domain. */
function Entry({ list, value }: { list: SandboxKind; value: string }): ReactNode {
  const key = list === 'commands' ? programOf(value).program : domainOf(value)
  // The program is a whole word, or the end of a path: the last `cargo` of `$HOME/.cargo/bin/cargo run`.
  const word = new RegExp(`(?:^|[\\s/])(${key.replaceAll(/[.*+?^${}()|[\]\\]/g, '\\$&')})(?=\\s|$)`).exec(value)
  const at = list === 'commands' ? (word === null ? -1 : word.index + word[0].length - key.length) : value.lastIndexOf(key)
  if (key === '' || at < 0) return <code>{value}</code>
  return (
    <code>
      {value.slice(0, at)}
      <b>{key}</b>
      {value.slice(at + key.length)}
    </code>
  )
}

export function SandboxList({
  list,
  values,
  onAdd,
  onRemove,
}: {
  list: SandboxKind
  values: ReadonlyArray<string>
  onAdd: (value: string) => void
  onRemove: (value: string) => void
}) {
  const t = sandboxListText
  const says = useId()
  const [typed, setTyped] = useState('')
  const [tried, setTried] = useState(false)
  // What was just added, or found there already: lit a moment where it is.
  const [lit, setLit] = useState<{ value: string; turn: number } | null>(null)
  const value = entryOf(list, typed)
  const there = value !== null && values.includes(value)
  const groups = list === 'commands' ? commandGroups(values) : siteGroups(values)
  const goes = value === null ? null : groupOfTyped(list, value, values)
  const refused = tried && typed.trim() !== '' && value === null
  const add = () => {
    if (typed.trim() === '') return
    setTried(true)
    if (value === null) return
    if (!there) onAdd(value)
    setLit({ value, turn: (lit?.turn ?? 0) + 1 })
    setTyped('')
    setTried(false)
  }
  return (
    <div className={s.sandbox}>
      <form
        className={s.adder}
        onSubmit={(event) => {
          event.preventDefault()
          add()
        }}
      >
        <Icon name="plus" size={13} className={s.adderIcon} />
        <Field
          value={typed}
          onChange={(event) => {
            setTyped(event.target.value)
            setTried(false)
          }}
          onKeyDown={(event) => {
            if (event.key === 'Escape' && typed !== '') {
              event.stopPropagation()
              setTyped('')
              setTried(false)
            }
          }}
          placeholder={t[list].add}
          aria-label={t[list].add}
          aria-describedby={says}
          invalid={refused}
          spellCheck={false}
          autoComplete="off"
          className={s.adderField}
        />
        <span id={says} className={s.adderSays} data-problem={refused || undefined} aria-live="polite">
          {refused ? (
            refusalOf(list, typed)
          ) : goes === null ? null : there ? (
            <>
              {t.already} <b>{goes}</b>
            </>
          ) : (
            <>
              {t.goes} <b>{goes}</b> <Kbd className={s.adderKey}>↵</Kbd>
            </>
          )}
        </span>
      </form>
      {groups.length > 0 && (
        <div className={s.groups}>
          {groups.map((group) => (
            <section key={group.name} className={s.group} aria-label={group.name} data-goes={goes === group.name || undefined}>
              <span className={s.groupName} aria-hidden="true">
                {group.name} <span className={s.count}>{group.items.length}</span>
              </span>
              <ul className={s.list}>
                {group.items.map((one) => (
                  <li
                    key={lit?.value === one ? `${one}:${lit.turn}` : one}
                    className={s.token}
                    data-lit={lit?.value === one || undefined}
                    data-match={(value !== null && value === one) || undefined}
                  >
                    <Entry list={list} value={one} />
                    <button type="button" className={s.remove} aria-label={t.remove(one)} onClick={() => onRemove(one)}>
                      <Icon name="close" size={9} />
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          ))}
        </div>
      )}
    </div>
  )
}
