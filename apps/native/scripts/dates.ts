/*
 * Writes how each locale Electron ships writes dates and times, for the native app's (crates/words/src/dates.rs), from
 * Electron's own `Intl`, and a golden test that holds the two to the same output. Run again when Electron moves.
 *
 *   bun apps/native/scripts/dates.ts           writes crates/words/src/dates.tsv and crates/words/tests/golden/dates.tsv
 *   bun apps/native/scripts/dates.ts --check   writes nothing, and fails where those files are stale
 *
 * A locale is a line of the table: its tag, its digits, the calendar its years and months are counted in, then lists set
 * apart by `|`: a day with its short month, with its long month, and with its year too, for each month, `{d}` the day,
 * `{dd}` where it is always of two digits, and `{y}` the year; the weekdays from Monday, short then long; and each hour of the day, `{m}` its minutes.
 */
import { execFileSync } from 'node:child_process'
import { readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join } from 'node:path'

const electron = createRequire(join(import.meta.dirname, '../../desktop/package.json'))('electron') as string
const shipped = readdirSync(join(dirname(electron), 'locales'))
  .filter((file) => file.endsWith('.pak'))
  .map((file) => file.slice(0, -'.pak'.length))
  .toSorted()

/** Run in Electron as Node, whose `Intl` is its windows' own: `tags` in, the two files' text out. */
const written = (tags: ReadonlyArray<string>) => {
  const forms: ReadonlyArray<Intl.DateTimeFormatOptions> = [
    { day: 'numeric', month: 'short' },
    { day: 'numeric', month: 'long' },
    { day: 'numeric', month: 'long', year: 'numeric' },
  ]
  const clock: Intl.DateTimeFormatOptions = { hour: 'numeric', minute: '2-digit' }
  const twelve = Array.from({ length: 12 }, (_, at) => at)
  const list = (items: ReadonlyArray<string>) => {
    if (items.some((item) => /[|\t\n]/.test(item))) throw new Error('A locale writes what sets the table apart')
    return items.join('|')
  }
  const table = tags.map((tag) => {
    const { calendar } = new Intl.DateTimeFormat(tag).resolvedOptions()
    if (!['gregory', 'buddhist', 'persian'].includes(calendar)) throw new Error(`${tag} counts in ${calendar}`)
    const digits = new Intl.NumberFormat(tag, { useGrouping: false }).format(9_876_543_210)
    // A Persian month starts within a Gregorian one, from Farvardin in March: the 28th is always in the one that did.
    const month = (at: number) => (calendar === 'persian' ? new Date(2026, at + 2, 28) : new Date(2026, at, 28))
    // Whether a day of one digit is written as two, as Lithuanian's 02-05.
    const padded = (options: Intl.DateTimeFormatOptions) =>
      calendar !== 'persian' &&
      new Intl.DateTimeFormat(tag, options)
        .formatToParts(new Date(2026, 1, 3))
        .some(({ type, value }) => type === 'day' && value.length === 2)
    const parts = (at: Date, options: Intl.DateTimeFormatOptions) =>
      new Intl.DateTimeFormat(tag, options)
        .formatToParts(at)
        .map(({ type, value }) =>
          type === 'day' ? (padded(options) ? '{dd}' : '{d}') : type === 'year' ? '{y}' : type === 'minute' ? '{m}' : value,
        )
        .join('')
    // The 1st of June 2026 is a Monday.
    const week = (weekday: 'short' | 'long') =>
      list([1, 2, 3, 4, 5, 6, 7].map((day) => new Intl.DateTimeFormat(tag, { weekday }).format(new Date(2026, 5, day))))
    return [
      tag,
      [...digits].toReversed().join(''),
      calendar,
      ...forms.map((form) => list(twelve.map((at) => parts(month(at), form)))),
      week('short'),
      week('long'),
      list(Array.from({ length: 24 }, (_, hour) => parts(new Date(2026, 5, 1, hour, 7), clock))),
    ].join('\t')
  })
  // Days through leap years and the turns of both calendars, 37 days apart, each at another time.
  const golden = tags.flatMap((tag) =>
    Array.from({ length: 60 }, (_, at) => {
      const day = new Date(2023, 11, 30 + at * 37, (at * 7) % 24, (at * 11) % 60)
      const said = [...forms, { weekday: 'short' } as const, { weekday: 'long' } as const, clock].map((form) =>
        new Intl.DateTimeFormat(tag, form).format(day),
      )
      const when = [day.getFullYear(), day.getMonth() + 1, day.getDate(), day.getHours(), day.getMinutes()].join(' ')
      return [tag, when, ...said].join('\t')
    }),
  )
  return { table: `${table.join('\n')}\n`, golden: `${golden.join('\n')}\n` }
}

const said = execFileSync(electron, ['-e', `process.stdout.write(JSON.stringify((${written.toString()})(${JSON.stringify(shipped)})))`], {
  env: { ...process.env, ELECTRON_RUN_AS_NODE: '1', TZ: 'UTC' },
  encoding: 'utf8',
  maxBuffer: 1 << 26,
})
const { table, golden } = JSON.parse(said) as ReturnType<typeof written>
const crate = join(import.meta.dirname, '../crates/words')
const files = [
  [join(crate, 'src/dates.tsv'), table],
  [join(crate, 'tests/golden/dates.tsv'), golden],
] as const
if (process.argv.includes('--check')) {
  const stale = files.filter(([path, text]) => readFileSync(path, 'utf8') !== text).map(([path]) => path)
  if (stale.length > 0) {
    console.error(`Stale, run bun apps/native/scripts/dates.ts:\n${stale.join('\n')}`)
    process.exit(1)
  }
} else for (const [path, text] of files) writeFileSync(path, text)
