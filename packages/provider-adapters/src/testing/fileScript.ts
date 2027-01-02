import { existsSync, mkdirSync, readFileSync, rmdirSync, rmSync, writeFileSync } from 'node:fs'
import { setTimeout as pause } from 'node:timers/promises'

import { type Playing, ROLES, type Role, type Turn } from './script'

type Turns = { readonly [R in Role]?: ReadonlyArray<Turn> }

const turnsIn = (file: string): Turns => (existsSync(file) ? (JSON.parse(readFileSync(file, 'utf8')) as Turns) : {})

/**
 * A script whose turns another process gives as it goes: a spec writes each role's next turns to `file`, as JSON, before the
 * prompt that plays them, and they are taken as the next prompt comes. A role given none plays as its markers say. What the
 * prompt doesn't play is left beside the file for the ones that do, as each agent may be a process of its own.
 */
export const fileScript = (file: string): Playing => {
  const [left, taking] = [`${file}.left`, `${file}.taking`]
  /** Alone at the turns left: a folder is made by one process alone. */
  const alone = async <A>(does: () => A): Promise<A> => {
    for (;;) {
      try {
        mkdirSync(taking)
        break
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== 'EEXIST') throw error
        await pause(5)
      }
    }
    try {
      return does()
    } finally {
      rmdirSync(taking)
    }
  }
  const nobody = { push: () => undefined }
  return {
    take: (role) =>
      alone(() => {
        const [before, given] = [turnsIn(left), turnsIn(file)]
        rmSync(file, { force: true })
        const all = Object.fromEntries(ROLES.map((one) => [one, [...(before[one] ?? []), ...(given[one] ?? [])]])) as Record<
          Role,
          Array<Turn>
        >
        const turn = all[role].shift()
        writeFileSync(left, JSON.stringify(all))
        return turn
      }),
    given: nobody,
    answered: nobody,
    wrong: nobody,
  }
}
