import type { ReactNode } from 'react'

import { type Words, words } from '@althar/words'

import { device } from '../../foundations/device'
import { Icon, type IconName } from '../../foundations/Icon/Icon'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Select } from '../../primitives/Select/Select'
import { SettingList, SettingRow, SettingSwitch } from '../Preferences/Preferences'
import { accountStrategies, type AccountStrategy } from '../Accounts/strategy'

/*
 * What the rules of a project start with when it is made, as rows of the
 * Settings tab: how a task ends, what it pushes, posts, resolves and moves
 * along, what an explicitly requested review after merge brings back, what an account running out does and whether work tries an agent's
 * next account first. Only a project made from now on starts with them; every
 * project changes its own in its Tasks, and one made earlier keeps what it
 * has. Allowing everything is the default of every project, so no request is
 * asked about here. Where a project's own value is another, the row says so
 * under its line (`differs`).
 */

/** What happens to the work when an agent's account runs out. */
export type NewUsageLimit = 'move' | 'wait' | 'ask'
/** How a task ends when its plan doesn't say. */
export type NewTaskEnd = 'draft' | 'ready' | 'none' | 'here'
/** What an explicitly requested review after merge brings back: only major findings, every one, or no review. */
export type AfterMergeReview = 'major' | 'all' | 'none'

export interface NewProjectDefaultsValue {
  end: NewTaskEnd
  pushCommits: boolean
  postScreenshots: boolean
  resolveConflicts: boolean
  moveIssues: boolean
  usageLimit: NewUsageLimit
  rotateAccounts: boolean
  accountStrategy: AccountStrategy
  afterMergeReview: AfterMergeReview
}

/** What a project starts with where nothing was chosen, which a row goes back to. */
export const newProjectDefault: NewProjectDefaultsValue = {
  end: 'draft',
  pushCommits: true,
  postScreenshots: false,
  resolveConflicts: true,
  moveIssues: true,
  usageLimit: 'move',
  rotateAccounts: true,
  accountStrategy: 'most_room',
  afterMergeReview: 'major',
}

type LocaleText = ReturnType<Words['kit']['setup']['newProjectDefaults']>

export type NewProjectDefaultsText = Omit<LocaleText, 'accountStrategy'> & {
  accountStrategy: { title: string; options: typeof accountStrategies }
}

const said = words.kit.setup.newProjectDefaults(device.this)

export const newProjectDefaultsText: NewProjectDefaultsText = {
  ...said,
  accountStrategy: { ...said.accountStrategy, options: accountStrategies },
}

/** Each row's glyph. */
const GLYPHS: Readonly<Record<keyof NewProjectDefaultsValue, IconName>> = {
  end: 'pr',
  pushCommits: 'up',
  postScreenshots: 'image',
  resolveConflicts: 'conflict',
  moveIssues: 'issues',
  usageLimit: 'load',
  rotateAccounts: 'reload',
  accountStrategy: 'reload',
  afterMergeReview: 'after',
}

export interface NewProjectDefaultsProps {
  value: NewProjectDefaultsValue
  /** What changed; the rest stays. */
  onChange: (change: Partial<NewProjectDefaultsValue>) => void
  /** Under a row's line, where projects have another value: who has what, and the way to bring them in line (`DifferingProjects`). */
  differs?: Partial<Record<keyof NewProjectDefaultsValue, ReactNode>>
  text?: Partial<NewProjectDefaultsText>
}

/** The rows a new project's rules start from. */
export function NewProjectDefaults({ value, onChange, differs = {}, text }: NewProjectDefaultsProps) {
  const t = { ...newProjectDefaultsText, ...text }
  const glyph = (key: keyof NewProjectDefaultsValue) => <Icon name={GLYPHS[key]} size={15} />
  /** A line: what the choice does, and, away from the start, the way back; then what projects have instead. */
  const note = (key: keyof NewProjectDefaultsValue, line: ReactNode) => {
    const other = differs[key]
    return line === '' && other === undefined ? undefined : (
      <>
        {line}
        {line !== '' && other !== undefined && <br />}
        {other}
      </>
    )
  }
  /** A row with a choice of words at the end. */
  const row = <V extends string>(
    key: 'end' | 'usageLimit' | 'afterMergeReview' | 'accountStrategy',
    title: string,
    options: Record<V, { readonly label: string; readonly note: string }>,
  ) => {
    const chosen = value[key] as string as V
    const start = newProjectDefault[key] as string as V
    return (
      <SettingRow
        title={title}
        glyph={glyph(key)}
        note={note(
          key,
          <>
            {options[chosen].note}
            {chosen !== start && (
              <>
                {' '}
                <LinkButton onClick={() => onChange({ [key]: start })}>{t.reset(options[start].label)}</LinkButton>
              </>
            )}
          </>,
        )}
      >
        {() => (
          <Select<V>
            label={title}
            value={chosen}
            onChange={(next) => onChange({ [key]: next })}
            options={(Object.keys(options) as V[]).map((option) => ({ value: option, label: options[option].label }))}
            width={250}
          />
        )}
      </SettingRow>
    )
  }
  const toggle = (
    key: 'pushCommits' | 'postScreenshots' | 'resolveConflicts' | 'moveIssues' | 'rotateAccounts',
    setting: { title: string; note: string },
  ) => (
    <SettingSwitch
      title={setting.title}
      glyph={glyph(key)}
      {...(note(key, setting.note) === undefined ? {} : { note: note(key, setting.note) })}
      checked={value[key]}
      onChange={(next) => onChange({ [key]: next })}
    />
  )
  return (
    <SettingList>
      {row('end', t.end.title, t.end.options)}
      {toggle('pushCommits', t.pushCommits)}
      {toggle('postScreenshots', t.postScreenshots)}
      {toggle('resolveConflicts', t.resolveConflicts)}
      {toggle('moveIssues', t.moveIssues)}
      {row('afterMergeReview', t.afterMergeReview.title, t.afterMergeReview.options)}
      {row('usageLimit', t.usageLimit.title, t.usageLimit.options)}
      {row('accountStrategy', t.accountStrategy.title, t.accountStrategy.options)}
    </SettingList>
  )
}
