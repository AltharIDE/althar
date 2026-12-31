/* Settings › Agents, MCP servers and Skills (features/settings/agents). */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

/** A few names, in words: one, two, three, then how many more. */
const namesOf = (names: ReadonlyArray<string>) =>
  list(names.length > 4 ? [...names.slice(0, 3), `${number(names.length - 3)} more`] : names)

export const agents = {
  /** The agents Althar runs that aren't on the home yet, under More agents. */
  agentsToInstall: {
    label: 'Agents to install',
    download: 'Download',
    downloadOf: (agent: string) => `Download ${agent}`,
    downloading: 'Downloading…',
    failed: 'Didn’t download',
    tryAgain: 'Try again',
    guide: 'How to install',
    guideOf: (agent: string) => `How to install ${agent}`,
    size: (size: string) => `about ${size}`,
    noBuild: (where: string) => `no build for ${where}`,
  },
  /** Settings › Agents. */
  agentsSection: {
    back: 'All agents',
    use: (agent: string) => `Use ${agent}`,
    off: 'Off',
    /** In an agent's page while it is off: what that means for its work. */
    offLine: (agent: string) => `No work goes to ${agent}: its models leave every picker, and its steps go to the next agent with room.`,
    turnOn: 'Turn on',
    unchecked: 'Couldn’t be checked',
    /** None of the agents Althar runs is on the home yet: they are all under More agents. */
    none: (where: string) => `No agent on ${where} yet`,
    more: 'More agents',
    signingIn: 'Signing in…',
    noAccounts: 'No accounts yet',
    accounts: (count: number) => plural(count, { one: '1 account', other: `${number(count)} accounts` }),
    /** Its one account, by its name and what pays for it, where that is known. */
    account: (name: string, paid: 'plan' | 'key' | 'unknown') =>
      paid === 'unknown' ? name : paid === 'plan' ? `${name} · on a plan` : `${name} · per use`,
    signedOut: (name: string, alone: boolean) => (alone ? 'Signed out' : `${name} is signed out`),
    signedOutMany: (count: number) => plural(count, { one: '1 account is signed out', other: `${number(count)} accounts are signed out` }),
    /** How many of its models work may use; nothing where it has none. */
    models: (on: number, all: number) =>
      all === 0
        ? undefined
        : on === all
          ? plural(all, { one: '1 model', other: `${number(all)} models` })
          : `${number(on)} of ${number(all)} models`,
  },
  /** Whether the agents may send their makers telemetry, under them. */
  agentTelemetry: {
    title: 'Telemetry',
    send: 'Let agents send usage data to their makers',
    note: 'Error reports and surveys too. Counts from each agent’s next start. It doesn’t apply to agents on workers or to Althar’s own checks.',
    /** Why it is off, whatever was chosen. */
    doNotTrack: 'Off while DO_NOT_TRACK is set.',
    /** The agents here Althar knows no way to turn it off for. */
    noKnownWay: (agents: ReadonlyArray<string>) => `Althar can’t turn it off for ${namesOf(agents)}.`,
  },
  /** A server or a skill, as a module on its page. */
  toolItem: {
    servers: {
      title: 'Your servers',
      add: 'Add a server',
      none: 'No MCP servers yet',
      where: 'Add one here, or to any of your agents: Althar reads each one’s own file.',
      whereLabel: 'Where your agents keep their servers',
      file: '.mcp.json',
      fileNote: 'Read from the .mcp.json at its root.',
      back: 'MCP servers',
      starters: 'Often added',
      startersNote: 'Each fills the form in; you choose which agents get it.',
      another: 'Another server',
      addOne: 'Add',
      sameNote: 'Each of your agents gets every server in its own settings, so it has them when you use it on its own too.',
    },
    skills: {
      title: 'Your skills',
      add: 'Add from GitHub',
      none: 'No skills yet',
      where: 'Add one from GitHub, or put a folder with a SKILL.md in any of your agents’ skill folders.',
      whereLabel: 'Where your agents keep their skills',
      fileNote: 'Read from its .claude/skills folder.',
      back: 'Skills',
      sameNote: 'Each of your agents gets every skill in its own skill folder, so it has them when you use it on its own too.',
    },
    /** Every agent the person has, at a module's end. */
    every: 'Every agent',
    remove: (name: string) => `Remove ${name}…`,
    show: 'Show',
    /** The button that shows a list, as a screen reader names it: the list's name. */
    showNamed: (name: string) => `Show ${name.toLowerCase()}`,
  },
  /** At the head of a workspace's MCP servers and skills: what this computer has that the workspace hasn't. */
  fromThisComputer: {
    missing: {
      /** `device` is this computer: this Mac. */
      servers: (count: number, device: string, home: string) =>
        plural(count, {
          one: `An MCP server on ${device} isn’t on ${home}`,
          other: `${number(count)} MCP servers on ${device} aren’t on ${home}`,
        }),
      skills: (count: number, device: string, home: string) =>
        plural(count, {
          one: `A skill on ${device} isn’t on ${home}`,
          other: `${number(count)} skills on ${device} aren’t on ${home}`,
        }),
    },
    adding: (home: string) => `Adding to ${home}…`,
    /** A server that reads variables the workspace needs set too. */
    reads: (server: string, variables: ReadonlyArray<string>, home: string) =>
      plural(variables.length, {
        one: `${server} reads ${namesOf(variables)}: set it on ${home} too.`,
        other: `${server} reads ${namesOf(variables)}: set them on ${home} too.`,
      }),
    skills: 'From GitHub, as you approved them here.',
    add: (home: string) => `Add to ${home}`,
    /** A skill whose commit GitHub no longer gives with the files approved here. */
    changed: (name: string) => `${name} isn’t on GitHub as you approved it here, so it wasn’t added.`,
    /** Past this many, the rest are counted. */
    more: (count: number) => `+${number(count)} more`,
  },
}
