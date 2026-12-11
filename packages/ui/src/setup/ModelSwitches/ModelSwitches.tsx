import { useState } from 'react'

import type { RootProps } from '../../lib/dom/props'
import { CheckList } from '../../primitives/CheckList/CheckList'
import { Field } from '../../primitives/Field/Field'
import type { HeadingLevel } from '../../primitives/Heading/Heading'
import { SettingGroup, SettingList } from '../Preferences/Preferences'
import s from './ModelSwitches.module.css'

/*
 * The models an agent offers, each switched on or off (ADR-015): one
 * switched off is never planned, and no picker offers it. The coordinator
 * picks among the rest by what the work needs, so this is the person's say
 * in what may be used: a long list from an agent like OpenCode is found in
 * by name.
 */

export interface SwitchedModel {
  id: string
  /** As people know it: Claude Sonnet 5.5. */
  name: string
}

export interface ModelSwitchesText {
  title: string
  count: (on: number, all: number) => string
  list: (agent: string) => string
  search: string
  none: string
  empty: string
}

export const modelSwitchesText: ModelSwitchesText = {
  title: 'Models',
  count: (on, all) => (on === all ? `all ${all} used` : `${on} of ${all} used`),
  list: (agent) => `${agent} models`,
  search: 'Find a model',
  none: 'No model matches',
  empty: 'No models yet',
}

/** A list this long is found in by name. */
const LONG = 8

export type ModelSwitchesProps = RootProps<
  'section',
  {
    /** The agent's name, for what the controls say. */
    agent: string
    models: readonly SwitchedModel[]
    /** The ones switched off, by id. */
    off: readonly string[]
    /** Switches a model off, or on again. */
    onChange: (id: string, on: boolean) => void
    /** The rank of the section's name. */
    headingLevel?: HeadingLevel
    text?: Partial<ModelSwitchesText>
  }
>

/** An agent's models as a section of a settings page, each switched on or off on its panel, found by name where there are many. */
export function ModelSwitches({ agent, models, off, onChange, headingLevel = 3, className, text, ...rest }: ModelSwitchesProps) {
  const t = { ...modelSwitchesText, ...text }
  const [query, setQuery] = useState('')
  // Only while the field to find in shows: a list grown short again shows whole.
  const wanted = models.length > LONG ? query.trim().toLowerCase() : ''
  const shown = models.filter((model) => model.name.toLowerCase().includes(wanted))
  const on = shown.filter((model) => !off.includes(model.id)).map((model) => model.id)
  const used = models.filter((model) => !off.includes(model.id)).length
  return (
    <SettingGroup
      title={t.title}
      headingLevel={headingLevel}
      className={className}
      {...(models.length === 0 ? {} : { action: <span className={s.count}>{t.count(used, models.length)}</span> })}
      {...rest}
    >
      {models.length === 0 ? (
        <p className={s.empty}>{t.empty}</p>
      ) : (
        <SettingList className={s.panel}>
          {models.length > LONG && (
            <div className={s.find}>
              <Field
                type="search"
                aria-label={t.search}
                placeholder={t.search}
                value={query}
                onChange={(event) => setQuery(event.target.value)}
              />
            </div>
          )}
          {shown.length === 0 ? (
            <p className={s.quiet}>{t.none}</p>
          ) : (
            <CheckList
              label={t.list(agent)}
              items={shown.map((model) => ({ id: model.id, label: model.name }))}
              value={on}
              onChange={(next) => {
                // One changes at a time: the one that was on and isn't, or the other way round.
                const turned = shown.find((model) => on.includes(model.id) !== next.includes(model.id))
                if (turned !== undefined) onChange(turned.id, next.includes(turned.id))
              }}
              className={s.list}
            />
          )}
        </SettingList>
      )}
    </SettingGroup>
  )
}
