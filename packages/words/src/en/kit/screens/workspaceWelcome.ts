/* WorkspaceWelcome: a workspace with no projects yet, and an older workspace’s update. */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** WorkspaceWelcome’s words. `thisDevice` is what this computer is called. */
interface WorkspaceWelcomeText {
  label: string
  pages: { workspace: string; ready: string; projects: string }
  track: string
  /** Read out as a page comes up. */
  page: (at: number, of: number, title: string) => string
  skip: string
  skipLabel: string
  back: string
  next: string
  open: string
  thisIs: (name: string) => string
  workspaceLine: string
  cores: string
  memory: string
  free: string
  gb: string
  of: (size: string) => string
  unknown: string
  readyTitle: (name: string) => string
  readyLine: (name: string) => string
  readyLabel: (name: string) => string
  checking: string
  signedOut: string
  /** Its sign-in, started in Settings. */
  signIn: string
  signInLabel: (agent: string, home: string) => string
  /** A code host it isn't connected to, and its press. */
  notConnected: string
  connect: string
  connectLabel: (host: string, home: string) => string
  missing: string
  copy: string
  copyLabel: (name: string) => string
  copied: string
  guide: string
  welcomeTo: string
  arrivalLine: (name: string) => string
  doors: string
  clone: { title: string; line: string }
  /** This computer's projects, each cloned on the home from where its code is. */
  here: { title: string; line: (name: string) => string }
  folder: { title: (name: string) => string; line: (found: number | 'failed' | null, name: string) => string }
  fresh: { title: string; line: (name: string) => string }
  older: (name: string) => string
  /** Over a newer release's update, for a workspace whose agents and code hosts can't be set up from here yet. */
  behind: (name: string) => string
  /** Where no published release makes projects from a window yet. */
  unreleased: { arrival: (name: string) => string; title: string; line: (name: string) => string }
  /** While the newest release is looked for. */
  looking: string
  updateLabel: (name: string) => string
  update: {
    /** What the update brings, over what pressing it does. */
    title: string
    line: (name: string) => string
    press: (name: string) => string
    running: (name: string) => string
    steps: { getting: string; restarting: (name: string) => string; reconnecting: string }
    /** Tasks running on the workspace, which its restart stops. */
    busy: (count: number, name: string) => string
    /** Asked before an update that stops them. */
    stop: (count: number) => string
    stopLine: (name: string) => string
    anyway: string
    /** Asked before a release that moves the workspace's data to a new format. */
    moves: {
      title: (name: string, to: string) => string
      line: (name: string, from: string, busy: number) => string
      press: string
    }
    cancel: string
    failed: (name: string) => string
    tryAgain: string
    reconnect: string
    /** Where the window can't run it: updated there, then looked at again. */
    there: (name: string) => string
    thereLine: string
    checkAgain: string
    /** Opens the command, run on the workspace by hand: where the window tried and couldn't, and where it can't. */
    byHand: (name: string) => string
    how: string
  }
  /** Under the update command, where the window can't be sure it's how the workspace was installed. */
  updateUnsure: (name: string, installed: 'custom' | 'unknown') => string
  copyUpdate: string
  welcomeWorkspace: (name: string) => string
  terabytes: (figure: string) => string
}

export const workspaceWelcome = (thisDevice: string): WorkspaceWelcomeText => ({
  label: 'Welcome',
  pages: { workspace: 'The workspace', ready: 'What it has', projects: 'Projects' },
  track: 'Pages',
  page: (at, of, title) => `Page ${at} of ${of}: ${title}`,
  skip: 'Skip',
  skipLabel: 'Skip the tour',
  back: 'Back',
  next: 'Next',
  open: 'Continue',
  thisIs: (name) => `This is ${name}`,
  workspaceLine: `Tasks you start in this window run on it, and keep going with ${thisDevice} closed.`,
  cores: 'Cores',
  memory: 'Memory',
  free: 'Free',
  gb: 'GB',
  of: (size) => `GB of ${size}`,
  unknown: '–',
  readyTitle: (name) => `What ${name} has`,
  readyLine: (name) => `Its agents sign in on ${name} itself, as in a terminal there. Nothing comes over from ${thisDevice}.`,
  readyLabel: (name) => `On ${name}`,
  checking: 'Checking…',
  signedOut: 'Signed out',
  signIn: 'Sign in',
  signInLabel: (agent, home) => `Sign ${agent} in on ${home}`,
  notConnected: 'Not connected',
  connect: 'Connect',
  connectLabel: (host, home) => `Connect ${host} on ${home}`,
  missing: 'Not installed',
  copy: 'Copy',
  copyLabel: (name) => `Copy ${name}’s sign-in command`,
  copied: 'Copied',
  guide: 'How to install',
  welcomeTo: 'Welcome to',
  arrivalLine: (name) => `Bring it a project. Its tasks run on ${name}, and keep going with ${thisDevice} asleep.`,
  doors: 'Ways in',
  clone: { title: 'Clone a repository', line: 'From GitHub, GitLab or any address' },
  here: { title: `From ${thisDevice}`, line: (name) => `One of its projects, cloned on ${name}` },
  folder: {
    title: (name) => `A folder on ${name}`,
    line: (found, name) =>
      found === null
        ? 'Looking…'
        : found === 'failed'
          ? `Couldn’t look on ${name} just now`
          : plural(found, { one: `1 repository found on ${name}`, other: `${number(found)} repositories found on ${name}` }),
  },
  fresh: { title: 'Start empty', line: (name) => `A new repository, made on ${name}` },
  older: (name) => `${name} runs an older Althar. Once it’s updated, you can bring it projects from here.`,
  behind: (name) => `Update ${name} to sign its agents in and connect GitHub or GitLab from here.`,
  unreleased: {
    arrival: (name) => `${name} runs an Althar host from before projects could be made from here.`,
    title: 'No newer release yet',
    line: (name) => `The next Althar host release brings it. Once it’s out, update ${name} here.`,
  },
  looking: 'Looking for the newest release',
  updateLabel: (name) => `Updating ${name}`,
  update: {
    title: 'The newest Althar',
    line: (name) => `${name} restarts once, in a minute or two.`,
    press: (name) => `Update ${name}`,
    running: (name) => `Updating ${name}`,
    steps: { getting: 'Getting the new release', restarting: (name) => `Restarting ${name}`, reconnecting: 'Reconnecting' },
    busy: (count, name) =>
      `${plural(count, { one: '1 task is', other: `${number(count)} tasks are` })} running on ${name}. They stop while it restarts.`,
    stop: (count) => plural(count, { one: 'Stop the running task?', other: `Stop ${number(count)} running tasks?` }),
    stopLine: (name) => `${name} restarts to update, and its running tasks stop with it.`,
    anyway: 'Update anyway',
    moves: {
      title: (name, to) => `Update ${name} to ${to}?`,
      line: (name, from, busy) =>
        busy === 0
          ? `Its data moves to a new format, with a snapshot kept. ${name} can’t go back to ${from} after.`
          : `Its data moves to a new format, with a snapshot kept. ${plural(busy, { one: 'Its running task stops', other: `Its ${number(busy)} tasks stop` })}, and it can’t go back to ${from}.`,
      press: 'Update',
    },
    cancel: 'Cancel',
    failed: (name) => `Couldn’t update ${name}`,
    tryAgain: 'Try again',
    reconnect: 'Reconnect',
    there: (name) => `Update it on ${name}`,
    thereLine: 'Then check again here.',
    checkAgain: 'Check again',
    byHand: (name) => `Update it on ${name} yourself`,
    how: 'How to update it',
  },
  updateUnsure: (name, installed) =>
    installed === 'custom'
      ? `That’s the launcher this window connects with. If it runs ${name} from a source checkout, pull and rebuild there instead.`
      : `That’s for a workspace Althar installed. If you set ${name} up another way, update it that way.`,
  copyUpdate: 'Copy the update command',
  /** The arrival’s title, read whole: it is drawn as `welcomeTo`, then the workspace’s name. */
  welcomeWorkspace: (name) => `Welcome to ${name}`,
  /** Room on a disk in terabytes, its figure written. */
  terabytes: (figure) => `${figure} TB`,
})
