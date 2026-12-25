import { useRef, useState } from 'react'

import { type Words, words } from '@althar/words'

import { Decision } from '../../foundations/vocabulary'
import { cx } from '../../lib/dom/cx'
import { halfWritten } from '../../lib/dom/halfWritten'
import type { RootProps } from '../../lib/dom/props'
import { useRefocus } from '../../lib/dom/refocus'
import { Button } from '../../primitives/Button/Button'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { Menu, MenuItem, MenuSeparator } from '../../primitives/Menu/Menu'
import { NoteForm, type NoteFormText } from '../../primitives/NoteForm/NoteForm'
import { offersFor, type PermissionAnswer, type PermissionRequest, scopeChoices } from './Permission'
import s from './Permission.module.css'

/*
 * A permission's answers in small, where a whole card won't fit, as on a
 * call on the home: Deny and Allow once as buttons, and the rest in a menu
 * beside them, the same set the card offers: always allow and never allow
 * by each scope the request carries, and deny with what to do instead,
 * which opens a note in place of the buttons.
 */

export type PermissionAnswersText = Omit<Words['kit']['thread']['permissionAnswers'], 'note'> & {
  /** The note that says what to do instead. */
  note: Partial<NoteFormText>
}

export const permissionAnswersText: PermissionAnswersText = words.kit.thread.permissionAnswers

export type PermissionAnswersProps = RootProps<
  'div',
  {
    /** What it asks, and what an "always" may keep: its prefix, kind, offers and scopes, as the card takes them. */
    request: PermissionRequest
    /** The project whose rules an "always" is kept in. */
    project: string
    /** Answered: called at once. The consumer folds the call. */
    onAnswer: (answer: PermissionAnswer) => void
    text?: Partial<PermissionAnswersText>
  }
>

export function PermissionAnswers({ request, project, onAnswer, className, text, ...rest }: PermissionAnswersProps) {
  const t = { ...permissionAnswersText, ...text }
  // What didn't go through is in the note again, until it is put away.
  const [unsent, setUnsent] = useState(request.unsent)
  const { memory } = request
  const [noting, setNoting] = useState(() => unsent !== undefined || halfWritten(memory) !== undefined)
  const more = useRefocus<HTMLButtonElement>(noting)
  /* picking the note takes focus to its field, so the menu closing doesn't hand it back to the button */
  const toField = useRef(false)
  const offers = offersFor(request)
  const { cmd } = request

  if (noting)
    return (
      <div className={cx(s.answers, s.noting, className)} {...rest}>
        <NoteForm
          text={t.note}
          {...(unsent === undefined ? {} : { unsent })}
          {...(memory === undefined ? {} : { memory })}
          onSubmit={(note) => onAnswer({ decision: Decision.Deny, cmd, note })}
          onCancel={() => {
            toField.current = false
            setUnsent(undefined)
            setNoting(false)
          }}
        />
      </div>
    )

  const scopeWords = { exact: t.exact, prefix: t.prefix }
  const always = offers.includes(Decision.AllowAlways) ? scopeChoices(request, Decision.AllowAlways, scopeWords) : []
  const never = offers.includes(Decision.DenyAlways) ? scopeChoices(request, Decision.DenyAlways, scopeWords) : []
  return (
    <div className={cx(s.answers, className)} {...rest}>
      <Button size="small" onClick={() => onAnswer({ decision: Decision.Deny, cmd, note: '' })}>
        {t.deny}
      </Button>
      <Button size="small" variant="signal" onClick={() => onAnswer({ decision: Decision.AllowOnce, cmd })}>
        {t.allowOnce}
      </Button>
      <Menu
        label={t.more}
        align="end"
        trigger={<IconButton ref={more} icon="chevronD" size="small" label={t.more} />}
        note={always.length + never.length > 0 ? t.kept(project) : undefined}
        returnFocus={() => !toField.current}
      >
        {always.map((choice) => (
          <MenuItem key={`allow-${choice.value}`} onSelect={() => onAnswer({ decision: Decision.AllowAlways, cmd, scope: choice.value })}>
            {t.alwaysAllow(choice.label)}
          </MenuItem>
        ))}
        {always.length > 0 && <MenuSeparator />}
        <MenuItem
          onSelect={() => {
            toField.current = true
            setNoting(true)
          }}
        >
          {t.denyWithNote}
        </MenuItem>
        {never.map((choice) => (
          <MenuItem key={`never-${choice.value}`} onSelect={() => onAnswer({ decision: Decision.DenyAlways, cmd, scope: choice.value })}>
            {t.neverAllow(choice.label)}
          </MenuItem>
        ))}
      </Menu>
    </div>
  )
}
