import { type ReactNode, useId, useState } from 'react'

import { commandStartOf, hostOf, runsOutside } from '@althar/contracts'
import { Icon, keys } from '@althar/ui/foundations'
import { Field, Kbd } from '@althar/ui/primitives'
import { words } from '@althar/words'

import { commandGroups, domainOf, groupName, groupOfTyped, programOf, siteGroups } from './sandboxGroups'
import s from './SandboxList.module.css'

/*
 * A sandbox list, opened: a field to add to it at the top, which says where what's typed will go before it goes (or
 * that it's there already, lighting it up), and why it can't go once Enter is pressed; then its entries by what
 * they're for (sandboxGroups.ts), each a token whose program or domain stands out, so what sorts them is what the eye
 * finds. What's added lights up where it landed. What wasn't kept is in the field again, or next there once what has been
 * typed since is done with.
 */

export type SandboxKind = 'commands' | 'hosts'

/** What the field to add holds, and what was added that wasn't kept, waiting for it while it holds something else. */
export interface Adding {
  readonly typed: string
  readonly unkept: ReadonlyArray<string>
}

export const NOTHING_ADDING: Adding = { typed: '', unkept: [] }

/** The field done with what it held: empty, or the first of what wasn't kept. */
const next = ({ unkept: [first = '', ...unkept] }: Adding): Adding => ({ typed: first, unkept })

/** `value` wasn't kept: to add again, once the field is free. */
export const notKept = (adding: Adding, value: string): Adding => {
  if (adding.typed === value || adding.unkept.includes(value)) return adding
  const waiting = { ...adding, unkept: [...adding.unkept, value] }
  return adding.typed === '' ? next(waiting) : waiting
}

export const sandboxListText = words.app.settings.sandboxList

/** How many a list has, in words. */
export const countOf = (list: SandboxKind, values: ReadonlyArray<string>) => sandboxListText[list].count(values.length)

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
  adding,
  onAdding,
  onAdd,
  onRemove,
}: {
  list: SandboxKind
  values: ReadonlyArray<string>
  adding: Adding
  onAdding: (change: (now: Adding) => Adding) => void
  onAdd: (value: string) => void
  onRemove: (value: string) => void
}) {
  const t = sandboxListText
  const says = useId()
  const { typed } = adding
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
    onAdding((now) => next({ ...now, unkept: now.unkept.filter((each) => each !== value) }))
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
            const typed = event.target.value
            onAdding((now) => ({ ...now, typed }))
            setTried(false)
          }}
          onKeyDown={(event) => {
            if (event.key === 'Escape' && typed !== '') {
              event.stopPropagation()
              onAdding(next)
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
              {t.already} <b>{groupName(goes)}</b>
            </>
          ) : (
            <>
              {t.goes} <b>{groupName(goes)}</b> <Kbd className={s.adderKey}>{keys.enter}</Kbd>
            </>
          )}
        </span>
      </form>
      {groups.length > 0 && (
        <div className={s.groups}>
          {groups.map((group) => (
            <section key={group.name} className={s.group} aria-label={groupName(group.name)} data-goes={goes === group.name || undefined}>
              <span className={s.groupName} aria-hidden="true">
                {groupName(group.name)} <span className={s.count}>{group.items.length}</span>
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
