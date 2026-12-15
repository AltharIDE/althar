import { useId } from 'react'

import { type Words, words } from '@althar/words'

import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { FieldError } from '../../primitives/Field/Field'
import { Switch } from '../../primitives/Switch/Switch'
import s from './RepositoryFiles.module.css'

/*
 * Skill and OpenSpec files in a project's repositories, in its settings:
 * three separate permissions, each off until the person turns it on. Althar
 * never writes such files into a repository itself; an agent may, and
 * commit them with a task's work. Off, a push of a task's commits that hold
 * them is held back, so they stay on the device. Allowing a kind of file in
 * the repository never allows pushing it, which is a switch of its own.
 * Each switch is a new revision of the project's rules. The device is named
 * as the consumer names it (this Mac, this PC), through `repositoryFilesWords`.
 */

/** Which of the three permissions. */
export type RepositoryFile = 'writeSkills' | 'writeOpenSpec' | 'pushProtected'

export type RepositoryFilesValue = Readonly<Record<RepositoryFile, boolean>>

export type RepositoryFilesText = ReturnType<Words['kit']['setup']['repositoryFiles']>

/** The words, with the device named as the consumer names it: "this Mac". */
export const repositoryFilesWords = (device: string): RepositoryFilesText => words.kit.setup.repositoryFiles(device)

/** The words for a device with no name of its own. */
export const repositoryFilesText: RepositoryFilesText = words.kit.setup.repositoryFiles()

const ORDER: ReadonlyArray<RepositoryFile> = ['writeSkills', 'writeOpenSpec', 'pushProtected']

export type RepositoryFilesProps = RootProps<
  'div',
  {
    value: RepositoryFilesValue
    /** Turns one on or off. */
    onChange: (file: RepositoryFile, on: boolean) => void
    /** Why the last one switched didn't hold. */
    error?: string
    text?: Partial<RepositoryFilesText>
  }
>

/** The three permissions, each a switch with what it allows under its name. */
export function RepositoryFiles({ value, onChange, error, text, className, ...rest }: RepositoryFilesProps) {
  const t = { ...repositoryFilesText, ...text }
  const id = useId()
  return (
    <div className={cx(s.files, className)} {...rest}>
      <p className={s.line}>{t.line}</p>
      <ul className={s.list}>
        {ORDER.map((file) => (
          <li key={file} className={s.row}>
            <div className={s.words}>
              <span id={`${id}-${file}`} className={s.title}>
                {t.title[file]}
              </span>
              <span id={`${id}-${file}-allows`} className={s.allows}>
                {t.allows[file]}
              </span>
            </div>
            <span className={cx(s.state, value[file] && s.stateOn)}>{value[file] ? t.on[file] : t.off[file]}</span>
            <Switch
              checked={value[file]}
              onChange={(on) => onChange(file, on)}
              labelledBy={`${id}-${file}`}
              describedBy={`${id}-${file}-allows`}
            />
          </li>
        ))}
      </ul>
      {error !== undefined && <FieldError id={`${id}-error`}>{error}</FieldError>}
    </div>
  )
}
