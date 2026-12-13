import { formats } from '../../../formats'

const { number, plural, list } = formats('en-GB')

/** Reporting a problem to the people who make Althar. */
const report = {
  byMail: 'Saved to Downloads, with a message in your mail app.',
  about: (what: string) => `About ${what}.`,
  update: 'an update that couldn’t move your data',
  /** An update's failure as the report carries it, with why. */
  aboutUpdate: (why: string) => `an update that couldn’t move your data: ${why}`,
  /** A stuck step, as the report's about line has it: the stuck Implement step. */
  stuck: (step: string) => `the stuck ${step} step`,
  sent: { title: 'Report sent', line: 'It reached the people who make Althar.' },
  saved: (file: string) => ({ title: 'Report saved', line: `It’s in Downloads as ${file}. Attach it to the message in your mail app.` }),
  couldNotOpen: 'Althar couldn’t open a report.',
  couldNotSend: 'Althar couldn’t send the report.',
  item: {
    app: 'Althar',
    system: 'System',
    agents: 'Agents',
    screen: 'Screen',
    profile: 'Profile',
    install: 'Install id',
    screenshot: 'Screenshot',
    errors: 'Last errors',
  },
  value: {
    app: (version: string, electron: string) => `${version}, Electron ${electron}`,
    system: (os: string, arch: string) => `${os}, ${arch}`,
    noRuntime: 'Not read: the runtime didn’t answer',
    version: (version: string | null) => version ?? 'Version not known',
    adapter: (version: string) => `adapter ${version}`,
    signIn: {
      signed_in: 'signed in',
      signed_out: 'signed out',
      unknown: 'sign-in not known',
      not_installed: (computer: string) => `not on ${computer}`,
    },
    notHere: (computer: string) => `Not on ${computer}`,
    /** What is known of one agent, in a row. */
    agent: (facts: ReadonlyArray<string>) => list(facts, 'unit'),
    screenshot: 'This window, as it was',
    errors: (count: number) => (count === 0 ? 'None' : plural(count, { one: 'One line', other: `${number(count)} lines` })),
    log: (bytes: number) => `Its last ${bytes < 1_000 ? `${bytes} bytes` : `${Math.round(bytes / 1_000)} KB`}`,
    migrations: (count: number, last: string | null) => {
      if (count === 0) return 'No migrations'
      const said = plural(count, { one: '1 migration', other: `${number(count)} migrations` })
      return last === null ? said : `${said}, the last ${last}`
    },
  },
  /** The window's screens, by the name each goes by in its address. */
  screens: {
    home: 'Home',
    project: 'Project',
    rules: 'Rules',
    repositories: 'Repositories',
    task: 'Task',
    settings: 'Settings',
    update: 'Update',
    unknown: 'Unknown',
  } as Readonly<Record<string, string>>,
}

export const reporting = { report }
