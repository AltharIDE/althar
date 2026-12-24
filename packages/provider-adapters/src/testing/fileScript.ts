import { readFileSync, rmSync } from 'node:fs'

import { type Role, type Script, script, type Turn } from './script'

/**
 * A script whose turns another process gives as it goes: a spec writes each role's next turns to `file`, as JSON, before the
 * prompt that plays them, and they are taken as the next prompt comes. A role given none plays as its markers say.
 */
export const fileScript = (file: string): Script => {
  const taken = script()
  const take = (role: Role): Array<Turn> => {
    let given: string | undefined
    try {
      given = readFileSync(file, 'utf8')
      rmSync(file)
    } catch {
      // None given since.
    }
    if (given !== undefined) {
      const turns = JSON.parse(given) as { readonly [R in Role]?: ReadonlyArray<Turn> }
      for (const one of ['coordinator', 'lead', 'reviewer', 'helper'] as const) taken[one].push(...(turns[one] ?? []))
    }
    return taken[role]
  }
  return {
    get coordinator() {
      return take('coordinator')
    },
    get lead() {
      return take('lead')
    },
    get reviewer() {
      return take('reviewer')
    },
    get helper() {
      return take('helper')
    },
    given: taken.given,
    answered: taken.answered,
    wrong: taken.wrong,
  }
}
