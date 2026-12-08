import { useCallback } from 'react'

import { type NewProjectDefaults, type NewProjectDefaultsChange, rotatesAccounts } from '@althar/contracts'

import { useServices } from '../../../data/Services'
import { useSetting } from '../setting/useSetting'

/*
 * What the rules of a project start with when it is made, as Settings shows
 * and changes it. A change shows at once and holds for projects made from
 * then on; one made earlier keeps its own rules. If it can't be kept, and it
 * is still the latest, the view reads again what the runtime kept, and says
 * so.
 */

export interface NewProjectDefaultsModel {
  readonly value: NewProjectDefaults
  /** The last change couldn't be kept. */
  readonly failed: boolean
  readonly set: (change: NewProjectDefaultsChange) => void
}

/** Null until the settings are read. */
export const useNewProjectDefaults = (): NewProjectDefaultsModel | null => {
  const { client } = useServices()
  const { settings, failed, change } = useSetting()
  const set = useCallback(
    (asked: NewProjectDefaultsChange) => {
      const given = Object.fromEntries(Object.entries(asked).filter(([, value]) => value !== undefined))
      if (asked.accountStrategy !== undefined) given['rotateAccounts'] = rotatesAccounts(asked.accountStrategy)
      change(
        (was) => ({ ...was, newProjects: { ...was.newProjects, ...given } }),
        () => client.setNewProjectDefaults(asked),
      )
    },
    [change, client],
  )

  return settings === undefined ? null : { value: settings.newProjects, failed, set }
}
