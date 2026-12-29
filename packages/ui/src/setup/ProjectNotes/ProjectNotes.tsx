import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'

import { type Words, words } from '@althar/words'

import { cx } from '../../lib/dom/cx'
import { fitToWords } from '../../lib/dom/fitToWords'
import { focusIsIdle } from '../../lib/dom/focusQuietly'
import type { RootProps } from '../../lib/dom/props'
import { Button } from '../../primitives/Button/Button'
import { FieldArea, FieldError } from '../../primitives/Field/Field'
import type { HeadingLevel } from '../../primitives/Heading/Heading'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { Markdown } from '../../thread/Markdown/Markdown'
import { EmptyState } from '../EmptyState/EmptyState'
import s from './ProjectNotes.module.css'

/*
 * A project's notes, in its settings: the decisions the person made in
 * conversation with the coordinator that the code doesn't show, each a
 * card as tall as its words, set to be read (its code, links and emphasis
 * as markdown has them), and under it who kept it and when. They come in
 * the order they are given, as many across as the width holds. Every
 * session of the coordinator starts with them, so one is said in other
 * words where it is, with its pencil (Enter keeps it, Escape puts it back),
 * its field open again on them where that didn't hold (`unsent`), and one that no longer holds is taken out with its ×; focus goes on to
 * the next one's ×, or to what says there are none: what will be here, and
 * that the coordinator keeps one as the person decides. Nothing here adds
 * one.
 */

export type ProjectNotesText = Words['kit']['setup']['projectNotes']

export const projectNotesText: ProjectNotesText = words.kit.setup.projectNotes

/** A note as it is shown: its id, what it says, and who kept it and when. */
export interface KeptNote {
  id: string
  body: string
  /** Who kept it and when, in a line under it: Kept by the coordinator · 12 Oct. */
  kept?: string
}

export type ProjectNotesProps = RootProps<
  'div',
  {
    notes: ReadonlyArray<KeptNote>
    /** Says a note in other words, the person's, on one line. Without it, notes aren't changed here. */
    onEdit?: (id: string, body: string) => void
    /** What the person said of notes that didn't hold, by id: each is open to change, on those words, until it is said again or put back. */
    unsent?: ReadonlyMap<string, string>
    /** One open to change is put back as it was. */
    onPutBack?: (id: string) => void
    /** Takes a note out: it no longer holds. */
    onRemove: (id: string) => void
    /** How long a note may be, in characters. */
    limit?: number
    /** Why the last change to one didn't hold. */
    error?: string
    /** The rank of the heading that says there are none, under the section's own. */
    headingLevel?: HeadingLevel
    text?: Partial<ProjectNotesText>
  }
>

/** How close to the limit the characters left are said. */
const NEAR = 40

/** A note's words as they are kept: on one line, without space at either end. */
const said = (draft: string) => draft.trim().replace(/\s+/g, ' ')

/** A project's notes, a card each, each changed with its pencil and taken out with its ×. */
export function ProjectNotes({
  notes,
  onEdit,
  unsent,
  onPutBack,
  onRemove,
  limit,
  error,
  headingLevel = 3,
  text,
  className,
  ...rest
}: ProjectNotesProps) {
  const t = { ...projectNotesText, ...text }
  const errorId = useId()
  const root = useRef<HTMLDivElement>(null)
  const [editing, setEditing] = useState<string | null>(null)
  // Where focus goes next: after one is taken out, the × of the one that took its place, or the last, or the line saying
  // none is left; after one is changed or put back, its own pencil.
  const refocus = useRef<{ readonly removed: number } | { readonly edited: string } | null>(null)
  useEffect(() => {
    const next = refocus.current
    if (next === null) return
    refocus.current = null
    const here = root.current
    if (here === null) return
    if ('edited' in next) {
      here.querySelector<HTMLElement>(`[data-edit="${CSS.escape(next.edited)}"]`)?.focus()
      return
    }
    const removes = here.querySelectorAll<HTMLElement>('[data-remove]')
    ;(removes[Math.min(next.removed, removes.length - 1)] ?? here.querySelector<HTMLElement>('[data-none]'))?.focus()
  })
  const done = (id: string) => {
    refocus.current = { edited: id }
    setEditing((now) => (now === id ? null : now))
  }
  return (
    <div ref={root} className={cx(s.notes, className)} {...rest}>
      {notes.length === 0 ? (
        <EmptyState tabIndex={-1} data-none="" icon="quote" title={t.none} line={t.noneLine} headingLevel={headingLevel} />
      ) : (
        <ul className={s.list}>
          {notes.map((note, index) => (
            <li key={note.id} className={s.note}>
              {(editing === note.id || unsent?.has(note.id) === true) && onEdit !== undefined ? (
                <Editor
                  body={unsent?.get(note.id) ?? note.body}
                  givenBack={unsent?.has(note.id) === true}
                  limit={limit}
                  t={t}
                  onSave={(body) => {
                    if (body !== note.body || unsent?.has(note.id) === true) onEdit(note.id, body)
                    done(note.id)
                  }}
                  onCancel={() => {
                    onPutBack?.(note.id)
                    done(note.id)
                  }}
                />
              ) : (
                <>
                  <Markdown source={note.body} className={s.body} />
                  <div className={s.foot}>
                    {note.kept !== undefined && <p className={s.kept}>{note.kept}</p>}
                    <span className={s.actions}>
                      {onEdit !== undefined && (
                        <IconButton
                          icon="pencil"
                          size="small"
                          label={t.edit(note.body)}
                          data-edit={note.id}
                          onClick={() => setEditing(note.id)}
                        />
                      )}
                      <IconButton
                        icon="close"
                        size="small"
                        label={t.remove(note.body)}
                        data-remove=""
                        onClick={() => {
                          refocus.current = { removed: index }
                          onRemove(note.id)
                        }}
                      />
                    </span>
                  </div>
                </>
              )}
            </li>
          ))}
        </ul>
      )}
      {error !== undefined && <FieldError id={errorId}>{error}</FieldError>}
    </div>
  )
}

/**
 * A note's words to change, in a field as tall as they are: Enter keeps them, Escape puts them back. Given back what didn't
 * hold, it takes focus only while nothing else has it.
 */
function Editor({
  body,
  givenBack,
  limit,
  t,
  onSave,
  onCancel,
}: {
  body: string
  givenBack: boolean
  limit: number | undefined
  t: ProjectNotesText
  onSave: (body: string) => void
  onCancel: () => void
}) {
  const [draft, setDraft] = useState(body)
  const field = useRef<HTMLTextAreaElement>(null)
  const quiet = useRef(givenBack)
  const kept = said(draft)
  const left = limit === undefined ? null : limit - kept.length
  useLayoutEffect(() => {
    const at = field.current
    if (at === null || (quiet.current && !focusIsIdle())) return
    at.focus()
    at.setSelectionRange(at.value.length, at.value.length)
  }, [])
  // As tall as what is in it.
  useLayoutEffect(() => {
    const at = field.current
    if (at === null) return
    fitToWords(at, (words) => words + 2)
  }, [draft])
  const save = () => {
    if (kept !== '') onSave(kept)
  }
  return (
    <div className={s.editor}>
      <FieldArea
        ref={field}
        aria-label={t.field}
        value={draft}
        rows={2}
        {...(limit === undefined ? {} : { maxLength: limit })}
        data-own-escape=""
        className={s.field}
        onChange={(event) => setDraft(event.target.value)}
        onKeyDown={(event) => {
          // Enter and Escape that finish or cancel what an input method is composing are its own.
          if (event.nativeEvent.isComposing) return
          if (event.key === 'Enter') {
            event.preventDefault()
            save()
          } else if (event.key === 'Escape') {
            event.preventDefault()
            onCancel()
          }
        }}
      />
      <div className={s.editorFoot}>
        {left !== null && left <= NEAR && <span className={s.left}>{t.left(Math.max(left, 0))}</span>}
        <span className={s.buttons}>
          <Button size="small" variant="quiet" onClick={onCancel}>
            {t.cancel}
          </Button>
          <Button size="small" variant="ink" disabled={kept === ''} onClick={save}>
            {t.save}
          </Button>
        </span>
      </div>
    </div>
  )
}
