/* shared/computers: the workspace's workers, as Settings › Computers and the load popover show them. */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

/** A worker's state, kind and troubles (useWorkers). */
const workers = {
  /** Why it takes no task yet: its sandbox, or each agent signed in there, none of which could start. */
  sandboxStops: 'Its agents’ sandbox can’t start',
  couldNotStart: (names: ReadonlyArray<string>) => `${list(names)} couldn’t start`,
  /** Why it takes no task of a project yet: its git can't fetch the project's repository from its code host. */
  cantFetch: (repositories: ReadonlyArray<string>) =>
    repositories.length === 1 ? `Can’t fetch ${repositories[0]}` : `Can’t fetch ${number(repositories.length)} repositories`,
  cores: (n: number) => plural(n, { one: '1 core', other: `${number(n)} cores` }),
  platform: { linux: 'Linux', macos: 'macOS', windows: 'Windows' } as const,
  /** What a worker is, in a line: Linux · arm64 · 16 cores. */
  kind: (platform: string, architecture: string, cores: string) => `${platform} · ${architecture} · ${cores}`,
  gigabytes: (amount: number) => `${amount} GB`,
  megabytes: (amount: number) => `${amount} MB`,
  removeFailed: 'Couldn’t remove the worker.',
  projectsFailed: 'Couldn’t change its projects.',
  atOnceFailed: 'Couldn’t change how many it runs at once.',
  signInFailed: 'The sign-in couldn’t start.',
  /** What its check found that stops a task there, with what to do. */
  unready: {
    title: 'Its agents’ sandbox can’t start.',
    namespacesOff: 'This Linux keeps user namespaces off, which it needs. Have its administrator turn them on.',
    namespacesNamed: 'This Linux lets only programs it names make the namespaces it needs. Have its administrator run this once there:',
    lacking: 'Its release lacks what the sandbox needs: add it again to install it afresh.',
    bubblewrap: 'Its check found bubblewrap couldn’t make a sandbox there.',
  },
}

/** A worker's check run from here, by Check again (useWorkers). */
const workerCheck = {
  stillFails: 'Checked again: it still can’t start.',
  failed: (name: string) => `Couldn’t check ${name} over SSH. Althar’s log says why.`,
  unsaid: (name: string) => `${name}’s release doesn’t say what its check found. Update it, then check again.`,
}

/** A worker that can't reach its workspace (workerReach). `name` is the worker, `home` its workspace, as the window names them. */
const workerReach = {
  /** What an address of the workspace is, as the person knows it. */
  via: { tailscale: 'Tailscale', local: 'Local network', ipv6: 'IPv6', name: 'Its name', internet: 'Internet' },
  /** What came back from an address, in a few words. */
  said: {
    answered: 'Answered',
    noAnswer: 'No answer',
    refused: 'Refused',
    noTailscale: (name: string) => `${name} isn’t on Tailscale`,
    noRoute: 'No way there',
    noName: 'Name not found',
    notInWorkspace: 'Something else answers',
    rejected: (name: string) => `Refused ${name}`,
    failed: 'Couldn’t try',
  },
  /** A worker's computer, where it has no name of its own here. */
  theMachine: 'the machine',
  both: {
    title: 'Run Tailscale on both',
    body: (home: string, machine: string) => `On ${home} and on ${machine}, signed in to the same tailnet. On ${machine}:`,
  },
  sameTailnetAs: (home: string, address: string) => `Signed in to the same tailnet as ${home}, which is on it already, at ${address}.`,
  onWorkspacesNetwork: (machine: string, home: string) => `Or put ${machine} on ${home}’s network`,
  whereWorkspaceIs: (network: string, home: string, address: string) => `${network}, where ${home} is at ${address}.`,
  sameTailnet: {
    title: 'Check both are in the same tailnet',
    body: (name: string, home: string, address: string) =>
      `Both are on Tailscale, but ${name} can’t reach ${home} at ${address}: Tailscale’s admin console should list both, and its access rules let ${name} reach ${home}.`,
  },
  workspaceToo: {
    title: (home: string) => `Run Tailscale on ${home} too`,
    body: (name: string) => `Signed in to the tailnet ${name} is on.`,
  },
  installTailscale: (name: string) => `Install Tailscale on ${name}`,
  reaches: { title: (name: string, home: string) => `${name} reaches ${home}`, line: 'It connects in a moment.' },
  neverReached: (name: string, home: string) => `${name} has never reached ${home}`,
  cantReach: (name: string, home: string) => `${name} can’t reach ${home}`,
  rejected: {
    /** `detail` is what the workspace said, where it did. */
    line: (home: string, host: string, name: string, detail: string | undefined) =>
      `${home} answered at ${host}, but didn’t take ${name}${detail === undefined ? '' : ` (${detail})`}.`,
    title: (name: string) => `Remove ${name}, then add it again`,
    body: (home: string, name: string) =>
      `${home} no longer takes the certificate it gave ${name}, as after it was removed: adding it again gives it a new one.`,
  },
  somethingElse: {
    line: (home: string, host: string, name: string) =>
      `Something other than ${home} answers at ${host}: another computer at that address, on ${name}’s network.`,
    title: (home: string) => `Or put it on ${home}’s own network`,
    body: (home: string, name: string) => `${home}’s address there means another computer on ${name}’s.`,
  },
  notTaking: {
    line: (home: string) => `${home} is there, but Althar there isn’t taking workers.`,
    title: (home: string) => `Check Althar is running on ${home}`,
    body: 'A workspace takes workers while it runs, on the port it gave them.',
  },
  moved: {
    line: (home: string, before: string, now: string) => `${home} isn’t at ${before} any more: it’s at ${now} now, on another network.`,
    title: (home: string, network: string) => `Or bring ${home} back to ${network}`,
    body: (name: string) => `${name} connects again once it is.`,
  },
  firewall: {
    line: (home: string, network: string) => `It’s on ${home}’s network, ${network}, but ${home} doesn’t answer it.`,
    title: (home: string) => `Let Althar through ${home}’s firewall`,
    body: (home: string) =>
      `Where ${home}’s firewall asks whether Althar may take incoming connections, allow it; or allow it in its firewall’s settings.`,
  },
  noLocalNetwork: (onTailscale: boolean) => `It’s ${onTailscale ? 'on Tailscale' : 'without Tailscale'}, and on no local network.`,
  anotherNetwork: (network: string, onTailscale: boolean) =>
    `It’s on another network, ${network}, ${onTailscale ? 'on Tailscale' : 'without Tailscale'}.`,
  orOnWorkspacesNetwork: (home: string) => `Or put it on ${home}’s network`,
  checkedAt: (time: string) => `Checked at ${time}`,
  elsewhere: {
    title: (name: string) => `${name} belongs to another workspace now`,
    line: (home: string) => `The computer at its SSH address was added to another workspace since, so it no longer connects to ${home}.`,
    remove: (name: string) => `Remove ${name} here`,
    keeps: (home: string) => `${home} keeps it until you do.`,
  },
  off: {
    title: (name: string) => `${name} doesn’t answer over SSH either`,
    line: 'It may be off, or on a network this computer can’t reach.',
  },
  notConnected: {
    never: (name: string, home: string) => `${name} hasn’t connected to ${home}`,
    /** `unsaid`: its release can't say what it tried. */
    neverLine: (home: string, unsaid: boolean) =>
      `It may not reach ${home}.${unsaid ? ' Its release can’t say what it tried: update it to find out.' : ''}`,
    offline: (name: string) => `${name} is offline`,
    offlineSince: (name: string, time: string) => `${name} has been offline since ${time}`,
    offlineLine: (home: string, unsaid: boolean) =>
      `It may be off, or unable to reach ${home}.${unsaid ? ' Its release can’t say what it tried: update it to find out.' : ''}`,
  },
  /** One its home turns away for the Althar it runs. */
  behind: {
    worker: {
      title: (name: string) => `${name} needs updating`,
      line: (home: string) => `It runs an older Althar than ${home} can talk to.`,
      way: (name: string) => `Update ${name}`,
      body: 'It updates itself within the hour, or the way it was set up, and connects once it has.',
    },
    workspace: {
      title: (home: string) => `Althar on ${home} needs updating`,
      line: (name: string, home: string) => `${name} runs a newer Althar than ${home} can talk to.`,
      way: (home: string) => `Update Althar on ${home}`,
      body: (name: string) => `${name} connects once it has.`,
    },
  },
  /** Under Never connected or Offline, on a worker's row. */
  row: {
    elsewhere: 'Added to another workspace',
    updateWorker: 'Update it to connect',
    updateWorkspace: (home: string) => `Update Althar on ${home} to connect`,
    since: (time: string) => `Since ${time}`,
    sinceThen: (time: string, then: string) => `Since ${time} · ${then}`,
    cantReach: (home: string) => `Can’t reach ${home}`,
    never: (home: string) => `Hasn’t connected to ${home}`,
  },
  codeWaited: {
    title: 'Nothing has used the code yet',
    line: (home: string) => `Where the line says it can’t reach ${home}:`,
  },
  unconnected: {
    title: (name: string, home: string) => `${name} reaches ${home}, but hasn’t connected`,
    line: (home: string) => `${home} takes it, so its own service isn’t connecting: it may not be running there.`,
    see: 'See what its service says',
    restart: 'Start its service again',
    on: (name: string) => `On ${name}:`,
  },
  joined: {
    title: (name: string, home: string) => `${name} joined ${home}, but hasn’t connected`,
    line: 'The line on the machine says what it tried.',
    port: (home: string) => `Let Althar take connections on ${home}’s worker port`,
    portBody: (home: string, port: string | undefined) =>
      `Where ${home}’s firewall asks whether Althar may take incoming connections, allow it${port === undefined ? '' : `: workers connect on port ${port}`}.`,
    again: 'Then run the line above again on the machine',
    againBody: (home: string) => `It joins as the same worker, given ${home}’s addresses as they are now, and tries again.`,
  },
}

/** A worker's update (workerUpdates). */
const workerUpdates = {
  noneNewer: 'It found no newer release it trusts.',
  /** Its updater stayed on another release than the one its workspace asked for. */
  otherRelease: (on: string, asked: string) => `It’s still on ${on}, not ${asked} as asked.`,
  refused: 'Couldn’t ask it to update.',
  cancelRefused: 'It had started already, so it goes on.',
}

export const computers = { workers, workerCheck, workerReach, workerUpdates }
