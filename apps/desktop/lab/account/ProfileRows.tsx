import { type KeyboardEvent, useId, useState } from 'react'

import { Button, Dialog, Field, FieldError, LinkButton } from '@althar/ui/primitives'
import { SettingList, SettingRow } from '@althar/ui/setup'

import { type AccountModel, handleProblem } from './account'
import { Avatar, PictureEdit, usePicturePick } from './Avatar'
import s from './parts.module.css'
import { words } from './words'

/* ---- the profile, edited in place -------------------------------------------------- */

/** A field that keeps what was typed as it is left or Enter is pressed, and puts back what was kept on Escape. */
function KeptField({
  value,
  onKeep,
  problemOf,
  prefix,
  label,
  wide = false,
  size = 'default',
}: {
  value: string
  onKeep: (value: string) => void
  problemOf: (value: string) => string | null
  prefix?: string
  label: { labelledBy: string; describedBy?: string }
  /** The width of what holds it, under a name of its own rather than at the end of a row. */
  wide?: boolean
  size?: 'default' | 'large'
}) {
  const [draft, setDraft] = useState(value)
  const [was, setWas] = useState(value)
  if (was !== value) {
    setWas(value)
    setDraft(value)
  }
  const problem = problemOf(draft)
  const errorId = useId()
  const keep = () => {
    if (problem === null && draft !== value) onKeep(draft)
  }
  const onKey = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Enter') {
      keep()
      event.currentTarget.blur()
    }
    if (event.key === 'Escape') {
      setDraft(value)
      event.currentTarget.blur()
    }
  }
  return (
    <span className={[s.kept, wide && s.keptWide].filter(Boolean).join(' ')}>
      <span className={[s.fieldBox, wide && s.wide].filter(Boolean).join(' ')}>
        {prefix !== undefined && (
          <span className={s.prefix} aria-hidden="true">
            {prefix}
          </span>
        )}
        <Field
          value={draft}
          onChange={(event) => setDraft(prefix === '@' ? event.target.value.toLowerCase().replace(/^@/, '') : event.target.value)}
          onBlur={keep}
          onKeyDown={onKey}
          invalid={problem !== null}
          size={size}
          spellCheck={false}
          aria-labelledby={label.labelledBy}
          aria-describedby={problem === null ? label.describedBy : errorId}
          className={prefix === undefined ? undefined : s.prefixed}
        />
      </span>
      {problem !== null && <FieldError id={errorId}>{problem}</FieldError>}
    </span>
  )
}

/** The picture, the name and the handle, each a row of its own, kept as it is left. */
export function ProfileRows({ model }: { model: AccountModel }) {
  const { person } = model.state
  const picture = usePicturePick(model.setPicture)
  return (
    <SettingList>
      <SettingRow
        title={words.picture}
        mark={<Avatar person={person} size={30} />}
        {...(person.picture === null ? { note: words.pictureNone } : {})}
      >
        {() => (
          <>
            {picture.element}
            {person.picture !== null && (
              <Button size="small" variant="quiet" onClick={() => model.setPicture(null)}>
                {words.removePicture}
              </Button>
            )}
            <Button size="small" onClick={picture.pick}>
              {person.picture === null ? words.addPicture : words.changePicture}
            </Button>
          </>
        )}
      </SettingRow>
      <SettingRow title={words.name} className={s.fieldRow}>
        {(ids) => (
          <KeptField
            value={person.name}
            onKeep={model.setName}
            problemOf={(name) => (name.trim() === '' ? words.nameEmpty : null)}
            label={ids}
          />
        )}
      </SettingRow>
      <SettingRow title={words.handle} className={s.fieldRow}>
        {(ids) => (
          <KeptField
            value={person.handle}
            onKeep={model.setHandle}
            problemOf={(handle) => handleProblem(handle, person.handle)}
            prefix="@"
            label={ids}
          />
        )}
      </SettingRow>
    </SettingList>
  )
}

/* ---- the profile, at the head of B's page ------------------------------------------------ */

/**
 * Who you are, at the head of the account's page: the picture, large, to change by pressing it or dropping one on it;
 * beside it, the name, set like a title, and the handle, each kept as it is left.
 */
export function ProfileHero({ model }: { model: AccountModel }) {
  const { person } = model.state
  const nameId = useId()
  const handleId = useId()
  return (
    <div className={s.hero}>
      <PictureEdit person={person} onPick={model.setPicture} />
      <div className={s.heroFields}>
        <div className={s.heroField}>
          <span id={nameId} className={s.heroLabel}>
            {words.name}
          </span>
          <KeptField
            value={person.name}
            onKeep={model.setName}
            problemOf={(name) => (name.trim() === '' ? words.nameEmpty : null)}
            label={{ labelledBy: nameId }}
            size="large"
            wide
          />
        </div>
        <div className={s.heroField}>
          <span id={handleId} className={s.heroLabel}>
            {words.handle}
          </span>
          <KeptField
            value={person.handle}
            onKeep={model.setHandle}
            problemOf={(handle) => handleProblem(handle, person.handle)}
            prefix="@"
            label={{ labelledBy: handleId }}
            wide
          />
        </div>
      </div>
    </div>
  )
}

/* ---- the profile, read, with Edit profile… (C) ---------------------------------------- */

/** Who you are, as a fact at the head of the page: the picture, the name and the handle, with Edit profile… */
export function ProfileHead({ model }: { model: AccountModel }) {
  const { person } = model.state
  const [editing, setEditing] = useState(false)
  return (
    <div className={s.head}>
      <Avatar person={person} size={52} />
      <span className={s.headWords}>
        <span className={s.headName} title={person.name}>
          {person.name}
        </span>
        <span className={s.headHandle} title={`@${person.handle}`}>
          @{person.handle}
        </span>
      </span>
      <Button size="small" onClick={() => setEditing(true)}>
        {words.editProfile}
      </Button>
      {editing && <EditProfile model={model} onClose={() => setEditing(false)} />}
    </div>
  )
}

function EditProfile({ model, onClose }: { model: AccountModel; onClose: () => void }) {
  const { person } = model.state
  const [name, setName] = useState(person.name)
  const [handle, setHandle] = useState(person.handle)
  const [picture, setPicture] = useState(person.picture)
  const pick = usePicturePick(setPicture)
  const nameProblem = name.trim() === '' ? words.nameEmpty : null
  const handleWrong = handleProblem(handle, person.handle)
  const nameId = useId()
  const handleId = useId()
  return (
    <Dialog
      title={words.editTitle}
      onClose={onClose}
      onSubmit={() => {
        if (nameProblem !== null || handleWrong !== null) return
        model.setName(name)
        model.setHandle(handle)
        model.setPicture(picture)
        onClose()
      }}
      actions={
        <>
          <Button variant="quiet" onClick={onClose}>
            {words.cancel}
          </Button>
          <Button type="submit" variant="ink">
            {words.save}
          </Button>
        </>
      }
    >
      <div className={s.edit}>
        <div className={s.editPicture}>
          {pick.element}
          <Avatar person={{ ...person, name, picture }} size={56} />
          <span className={s.editPictureWays}>
            <LinkButton onClick={pick.pick}>{picture === null ? words.addPicture : words.changePicture}</LinkButton>
            {picture !== null && <LinkButton onClick={() => setPicture(null)}>{words.removePicture}</LinkButton>}
          </span>
        </div>
        <label className={s.editField} htmlFor={nameId}>
          <span className={s.editLabel}>{words.name}</span>
          <Field id={nameId} value={name} onChange={(event) => setName(event.target.value)} invalid={nameProblem !== null} />
          {nameProblem !== null && <FieldError id={`${nameId}-e`}>{nameProblem}</FieldError>}
        </label>
        <label className={s.editField} htmlFor={handleId}>
          <span className={s.editLabel}>{words.handle}</span>
          <span className={[s.fieldBox, s.wide].join(' ')}>
            <span className={s.prefix} aria-hidden="true">
              @
            </span>
            <Field
              id={handleId}
              className={s.prefixed}
              value={handle}
              spellCheck={false}
              onChange={(event) => setHandle(event.target.value.toLowerCase().replace(/^@/, ''))}
              invalid={handleWrong !== null}
            />
          </span>
          {handleWrong !== null && <FieldError id={`${handleId}-e`}>{handleWrong}</FieldError>}
        </label>
      </div>
    </Dialog>
  )
}
