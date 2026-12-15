import { formats } from '../../../formats'

const { number, plural, list } = formats('en-GB')

/** A project's Run button and where it runs. */
const runs = {
  /** Work toward moved while something runs on the old branch's copy. */
  runsOn: (names: ReadonlyArray<string>, where: string, next: string) =>
    plural(names.length, {
      one: `${list(names, 'unit')} runs on ${where} until stopped. The next run takes ${next}.`,
      other: `${list(names, 'unit')} run on ${where} until stopped. The next run takes ${next}.`,
    }),
  /** Under a place in the picker: what failed there, by its name, and the code it left with. */
  exited: (name: string, code: number | null) => (code === null ? `${name} exited` : `${name} exited ${number(code)}`),
  unfetched: (name: string) => `${name} couldn’t be fetched`,
  failed: (n: number) => plural(n, { other: `${number(n)} failed` }),
}

/** Said of several repositories that go different ways: which one moved, and how many stay on their defaults. */
const runsMix = {
  /** None moved, and their defaults differ. */
  defaults: 'Default branches',
  one: (repository: string, branch: string, rest: number) =>
    `${repository}: ${branch} · ${plural(rest, { one: '1 on default', other: `${number(rest)} on defaults` })}`,
  several: (moved: number, rest: number) =>
    `${number(moved)} moved · ${plural(rest, { one: '1 on default', other: `${number(rest)} on defaults` })}`,
  all: (moved: number) => plural(moved, { other: `${number(moved)} repositories moved` }),
}

/** What the coordinator is asked, in the person's words, to work out what the project runs. */
const runsAsk = {
  ask: 'Please work out what this project runs besides its default, and keep each thing worth running by hand, such as a dev server, Storybook, the app itself or the tests in watch mode. Then tell me what you kept.',
  /** The same, following on from what the person had written already. */
  askAfter:
    'And please work out what this project runs besides its default, and keep each thing worth running by hand, such as a dev server, Storybook, the app itself or the tests in watch mode. Then tell me what you kept.',
}

export const running = { runs, runsMix, runsAsk }
