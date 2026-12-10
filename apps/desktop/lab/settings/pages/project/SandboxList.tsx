import { type ReactNode, useState } from 'react'

import { commandStartOf, hostOf } from '@althar/contracts'
import { Icon } from '@althar/ui/foundations'
import { Field } from '@althar/ui/primitives'

import { commandGroups, domainOf, groupOfTyped, programOf, siteGroups } from './sandboxGroups'
import r from './rules.module.css'

/*
 * A sandbox list, opened: a field to add to it at the top, which says where what's typed will go before it goes (or
 * that it's there already, lighting it up); then its entries by what they're for (sandboxGroups.ts), each a token whose
 * program or domain stands out, so what sorts them is what the eye finds. What's added lights up where it landed.
 */

type Kind = 'commands' | 'hosts'

const WORDS = {
  commands: { add: 'Add a command, as it starts', unit: ['command', 'commands'] },
  hosts: { add: 'Add a site, such as registry.npmjs.org', unit: ['site', 'sites'] },
} as const

/** Why what's typed can't go in, in a line. */
const refusal = (list: Kind, typed: string) =>
  list === 'hosts'
    ? 'Not a site: a name such as registry.npmjs.org'
    : /^(\S*\/)?bun(\s|$)/.test(typed.trim())
      ? 'A line that starts with bun always runs in the sandbox; bunx ones can go'
      : 'How the command starts, such as vite or bunx vp test'

/** An entry with what sorts it standing out: a command's program, a site's domain. */
function Entry({ list, value }: { list: Kind; value: string }): ReactNode {
  const key = list === 'commands' ? programOf(value).program : domainOf(value)
  // The program is a whole word, or the end of a path: the last `cargo` of `$HOME/.cargo/bin/cargo run`.
  const word = new RegExp(`(?:^|[\\s/])(${key.replaceAll(/[.*+?^${}()|[\]\\]/g, '\\$&')})(?=\\s|$)`).exec(value)
  const at = list === 'commands' ? (word === null ? -1 : word.index + word[0].length - key.length) : value.lastIndexOf(key)
  if (at < 0) return <code>{value}</code>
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
  list: Kind
  values: ReadonlyArray<string>
  onAdd: (value: string) => void
  onRemove: (value: string) => void
}) {
  const [typed, setTyped] = useState('')
  const [tried, setTried] = useState(false)
  // What was just added, or found there already: lit a moment where it is.
  const [lit, setLit] = useState<{ value: string; turn: number } | null>(null)
  const value = typed.trim() === '' ? null : list === 'hosts' ? hostOf(typed) : commandStartOf(typed)
  const there = value !== null && values.includes(value)
  const groups = list === 'commands' ? commandGroups(values) : siteGroups(values)
  const goes = value === null ? null : groupOfTyped(list, value, values)
  const add = () => {
    setTried(true)
    if (value === null) return
    if (!there) onAdd(value)
    setLit({ value, turn: (lit?.turn ?? 0) + 1 })
    setTyped('')
    setTried(false)
  }
  return (
    <div className={r.sandbox}>
      <form
        className={r.adder}
        onSubmit={(event) => {
          event.preventDefault()
          add()
        }}
      >
        <Icon name="plus" size={13} className={r.adderIcon} />
        <Field
          value={typed}
          onChange={(event) => {
            setTyped(event.target.value)
            setTried(false)
          }}
          onKeyDown={(event) => {
            if (event.key === 'Escape') setTyped('')
          }}
          placeholder={WORDS[list].add}
          aria-label={WORDS[list].add}
          invalid={tried && value === null}
          className={r.adderField}
        />
        <span className={r.adderSays} data-problem={(tried && value === null) || undefined} aria-live="polite">
          {typed.trim() === '' ? (
            ''
          ) : value === null ? (
            tried ? (
              refusal(list, typed)
            ) : (
              ''
            )
          ) : there ? (
            <>
              Already in <b>{goes}</b>
            </>
          ) : (
            <>
              Goes in <b>{goes}</b> <kbd>↵</kbd>
            </>
          )}
        </span>
      </form>
      <div className={r.groups}>
        {groups.map((group) => (
          <div key={group.name} className={r.group} data-goes={goes === group.name || undefined}>
            <span className={r.groupName}>
              {group.name} <span className={r.count}>{group.items.length}</span>
            </span>
            <span className={r.list}>
              {group.items.map((one) => (
                <span
                  key={lit?.value === one ? `${one}:${lit.turn}` : one}
                  className={r.token}
                  data-lit={lit?.value === one || undefined}
                  data-match={(value !== null && value === one) || undefined}
                >
                  <Entry list={list} value={one} />
                  <button type="button" className={r.remove} aria-label={`Take out ${one}`} onClick={() => onRemove(one)}>
                    <Icon name="close" size={9} />
                  </button>
                </span>
              ))}
            </span>
          </div>
        ))}
      </div>
    </div>
  )
}

/** How many a list has, in words. */
export const countOf = (list: Kind, values: ReadonlyArray<string>) =>
  `${values.length} ${values.length === 1 ? WORDS[list].unit[0] : WORDS[list].unit[1]}`
