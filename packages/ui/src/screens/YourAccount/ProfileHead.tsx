import { useId } from 'react'

import type { Went } from '../../lib/dom/unsent'
import { Problem } from '../../primitives/Problem/Problem'
import { KeptField } from './KeptField'
import { PictureEdit } from './PictureEdit'
import s from './YourAccount.module.css'
import { type YourAccountText, yourAccountText } from './yourAccountText'

/** Who the person is, as the head of their account's page shows them. */
export interface ProfilePerson {
  name: string
  handle?: string | undefined
  picture?: string | undefined
}

/** What was refused of a change to the profile, said where it was made. */
export interface ProfileProblems {
  name?: string | undefined
  handle?: string | undefined
  picture?: string | undefined
}

/** A handle as the cloud takes one: lowercase letters and numbers, single hyphens between them, up to 39 characters. */
const HANDLE = /^[a-z0-9]+(-[a-z0-9]+)*$/
// oxlint-disable-next-line no-control-regex -- a name is one line, with no control characters, as the cloud takes it
const CONTROL = /[\u0000-\u001f\u007f]/

/** What is wrong with a name as typed, in the account's words; null where nothing is. */
export const nameProblem = (name: string, t: YourAccountText = yourAccountText): string | null => {
  const trimmed = name.trim()
  if (trimmed === '' || CONTROL.test(trimmed)) return t.nameEmpty
  return trimmed.length > 200 ? t.nameLong : null
}

/** What is wrong with a handle as typed; null where nothing is. */
export const handleProblem = (handle: string, t: YourAccountText = yourAccountText): string | null => {
  const trimmed = handle.trim()
  return trimmed.length > 39 || !HANDLE.test(trimmed) ? t.handleMalformed : null
}

export interface ProfileHeadProps {
  person: ProfilePerson
  /** Each answers false where it didn't go through. */
  onName: (name: string) => Went
  onHandle: (handle: string) => Went
  onChoosePicture: (file: File) => void
  onRemovePicture: () => void
  problems?: ProfileProblems
  text?: Partial<YourAccountText>
}

/**
 * Who the person is, at the head of their account's page: the picture, large, to change by pressing it or dropping one
 * on it; beside it, the name and the handle, the same size, each kept as it is left.
 */
export function ProfileHead({ person, onName, onHandle, onChoosePicture, onRemovePicture, problems = {}, text }: ProfileHeadProps) {
  const t = { ...yourAccountText, ...text }
  const nameId = useId()
  const handleId = useId()
  return (
    <div className={s.hero}>
      <span className={s.heroPicture}>
        <PictureEdit name={person.name} picture={person.picture} onChoose={onChoosePicture} onRemove={onRemovePicture} text={t} />
      </span>
      <div className={s.heroFields}>
        <div className={s.heroField}>
          <span id={nameId} className={s.heroLabel}>
            {t.name}
          </span>
          <KeptField
            value={person.name}
            onKeep={(name) => onName(name.trim())}
            problemOf={(name) => nameProblem(name, t)}
            refused={problems.name}
            labelledBy={nameId}
          />
        </div>
        <div className={s.heroField}>
          <span id={handleId} className={s.heroLabel}>
            {t.handle}
          </span>
          <KeptField
            value={person.handle ?? ''}
            onKeep={(handle) => onHandle(handle.trim())}
            problemOf={(handle) => handleProblem(handle, t)}
            refused={problems.handle}
            prefix="@"
            shapeOf={(typed) => typed.toLowerCase().replace(/^@/, '')}
            labelledBy={handleId}
          />
        </div>
        {problems.picture !== undefined && (
          <Problem as="div" size="small">
            {problems.picture}
          </Problem>
        )}
      </div>
    </div>
  )
}
