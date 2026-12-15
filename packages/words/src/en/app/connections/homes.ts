/* features/homes: homes on other computers, connecting and managing them. */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** Homes being experimental (experimental). */
const experimental = {
  title: 'Homes are still experimental',
  body: 'Expect some rough edges. Report a problem tells us what you run into.',
}

/** Connect a home (ConnectHome). `device` is this computer, as the person knows it: this Mac. */
const connectHome = {
  /** The connection options' labels, and what stands in each while empty. */
  options: {
    port: 'Port',
    config: 'SSH config file',
    configHint: 'SSH’s own',
    profile: 'Home’s profile on the host',
    profileHint: 'Its default',
    launcher: 'althar-host on the host',
  },
  title: { intro: 'Your first home', setup: 'Set up a home', form: 'Connect a home' },
  /** Over the line of the drawing, between the two computers. */
  alwaysOn: 'always on',
  stop: 'Stop',
  cancel: 'Cancel',
  sendFromHere: 'Send it from here',
  setItUp: 'Set it up',
  tryAgain: 'Try again',
  readingIdentity: 'Reading its identity…',
  notNow: 'Not now',
  setOneUp: 'Set one up',
  continue: 'Continue',
  pasteCode: 'Paste its code',
  lede: (device: string) => `Work that keeps going while ${device} sleeps`,
  intro:
    'A home is a computer that runs Althar for you, such as a server that stays on. Its tasks run there, and you open its projects from here, each in a window of its own.',
  installsThere: 'Althar installs and starts althar-host there, where it isn’t yet.',
  /** Under the pairing code; `command` is what prints one, `more` the link to setting one up. */
  codeHelp: <T>(command: T, more: T | false) => ['On the home, ', command, ' prints one. ', more],
  notSetUp: 'Not set up yet?',
  sameIdentity: <T>(command: T) => ['On the host, ', command, ' prints the same identity. Connect only if it does.'],
  paired: (relayed: boolean) =>
    `Tasks and conversations are available. Approvals need a trusted device.${relayed ? ' Away from its network, it’s reached through Althar’s relay.' : ''}`,
}

/** Connect a home's drawing and fields (Drawing). */
const drawing = {
  yourServer: 'Your server',
  notSetUpYet: 'Not set up yet',
  canSleep: 'Can sleep',
  newHome: 'New home',
  userAtHost: 'user@host',
  fromCode: 'From its pairing code',
  open: 'Open',
  howToSetUp: 'How to set it up',
  overSsh: 'Over SSH',
  installsForYou: 'Althar installs it for you.',
  setUpThere: 'Set up there, reached with ssh.',
  easiest: 'Easiest',
  withCode: 'With a pairing code',
  printsOne: 'Set up there, it prints one.',
  anyServerInstalls: <T>(ssh: T, device: string, program: T) => [
    'Any Linux server you can reach with ',
    ssh,
    ` from ${device}: a VPS, a machine at home, a spare box. Althar installs `,
    program,
    ', starts it so it survives restarts, and connects. Nothing to copy.',
  ],
  anyServerByHand: <T>(ssh: T, device: string) => [
    'Any Linux server where althar-host runs that you can reach with ',
    ssh,
    ` from ${device}. Althar from Flathub can’t install it there, as it doesn’t see your SSH keys.`,
  ],
  notRunning: 'Not running there yet?',
  byHand: 'Set it up by hand',
  overHttps: 'On a server where althar-host runs and listens over HTTPS, such as on Tailscale. It prints a code to paste here.',
  method: 'Connection method',
  pairingCode: 'Pairing code',
  ssh: 'SSH',
  sshHost: 'SSH host',
  hostPlaceholder: 'user@host, or a Host from your SSH config',
  options: 'Connection options',
  name: 'Name',
  namePlaceholder: 'My server',
}

/** The setup's steps, in order (main/homes/setup.ts). */
const steps = ['Reach the server', 'Look it over', 'Get althar-host', 'Make it a home', 'Start its service', 'Read its identity']
/** The same, inside a sentence. */
const stepsWithin = ['reach the server', 'look it over', 'get althar-host', 'make it a home', 'start its service', 'read its identity']

/** Setting a home up over SSH (SetUp). `device` is this computer, as the person knows it: this Mac. */
const setUp = {
  steps,
  /** What stopped a setup: what happened, and what to do. */
  troubles: {
    authFailed: {
      title: (device: string) => `The server turned down ${device}’s SSH keys.`,
      /** `config` is the SSH config file's path. */
      body: <T>(config: T) => [
        'Add your key to it from a terminal here, then try again. Althar doesn’t use passwords; your SSH agent and ',
        config,
        ' are used as they are.',
      ],
    },
    dropped: {
      title: (host: string) => `The connection to ${host} keeps dropping.`,
      body: 'What the server has done stays there, and Try again picks up from it.',
    },
    unreachable: {
      title: (host: string) => `Althar couldn’t reach ${host} over SSH.`,
      body: 'Check the address, and that this logs in from a terminal here.',
    },
    keyChanged: {
      title: (host: string, device: string) => `${host}’s SSH key isn’t the one ${device} knows.`,
      body: 'The server may have been rebuilt, or something is in the way. Check its key with your provider before you remove the old one.',
    },
    keyScan: {
      title: (host: string) => `Althar couldn’t read ${host}’s SSH key.`,
      body: 'Log in once from a terminal here, which asks you to trust it, then try again.',
    },
    unsupported: {
      title: (host: string) => `${host} isn’t a 64-bit Linux server.`,
      body: 'A home runs on 64-bit Linux, on Intel or Arm, with systemd.',
    },
    noSystemd: {
      title: 'This server can’t keep a home running: it has no systemd.',
      body: 'Usually a container. A home needs a Linux machine or VM with systemd, so it keeps running when you log out and comes back after a restart.',
    },
    noUserManager: {
      title: 'This login has no systemd user session.',
      body: 'A home runs as a user service. Log in as a regular user rather than through su or a container shell, then try again.',
    },
    disk: {
      title: (host: string) => `${host} doesn’t have room for althar-host.`,
      body: 'It needs about 500 MB free in your home folder there.',
    },
    noRelease: {
      title: 'There’s no althar-host release to install yet.',
      /** `byHand` is the link to setting it up by hand. */
      body: <T>(byHand: T) => [byHand, ', then connect to it here, over SSH or with a pairing code.'],
      byHand: 'Set it up on the server by hand',
    },
    cannotDownload: {
      title: (host: string) => `${host} can’t download althar-host.`,
      body: (device: string) =>
        `Althar can send it from ${device} instead. It’s checked against Althar’s signature on the server either way.`,
    },
    uploadFailed: {
      title: (device: string) => `althar-host couldn’t be sent from ${device}.`,
      body: (device: string) => `Check ${device}’s connection, then try again.`,
    },
    badRelease: {
      title: 'The althar-host release didn’t check out against Althar’s signature.',
      body: 'Nothing of it ran. Try again in a while; a release being published may be half there.',
    },
    knownHosts: {
      title: (host: string) => `Althar couldn’t keep ${host}’s key with your known hosts.`,
      body: 'What it ran says why. Log in once from a terminal here, which asks you to trust it, then try again.',
    },
    identity: {
      title: (host: string) => `${host} didn’t say which home it set up.`,
      body: 'The server’s log says why. Try again picks up where it stopped.',
    },
    lockHeld: {
      title: (host: string) => `Another setup is running on ${host}.`,
      body: 'Try again in a moment to follow it.',
    },
    accountConflict: {
      title: (host: string) => `${host} already has a user called althar that Althar didn’t make.`,
      body: 'Log in as that user, or as another regular user, instead of root.',
    },
    account: {
      title: (host: string) => `Althar couldn’t make ${host} a user of its own, althar.`,
      noKey: 'It couldn’t tell which of your SSH keys logged you in. Load it into your SSH agent, or log in as a regular user.',
      body: 'Log in as a regular user instead of root, or make the user althar yourself.',
    },
    other: {
      title: (host: string, at: number) => `Setting up ${host} stopped at ${stepsWithin[at] ?? 'a step'}.`,
      body: 'What it ran says why, and the server’s log has more. Try again picks up where it stopped.',
    },
  },
  facts: (arch: string, gigabytes: number, own: boolean) =>
    `Linux · ${arch} · systemd · ${number(gigabytes)} GB free${own ? ' · made the user althar for it' : ''}`,
  dropped: 'Connection dropped. Reconnecting; it goes on there meanwhile',
  sending: (device: string, done: number, total: number) => `Sending from ${device} · ${number(done)} of ${number(total)} MB`,
  downloading: (done: number, total: number) => `Downloading · ${number(done)} of ${number(total)} MB`,
  checked: (version: string, uploaded: boolean) => `${version}, signature checked${uploaded ? ', sent from here' : ''}`,
  starts: 'Starts with the server, restarts if it stops',
  stoppedPartway: (host: string) => `Setting up ${host} stopped partway. Nothing’s lost: it picks up where it got to.`,
  settingUp: (target: string) => `Setting up ${target}`,
  firstTime: 'First time on this server',
  isKey: (host: string) => `Is this ${host}’s key?`,
  printsKey: <T>(command: T) => ['On the server, ', command, ' prints it. Your provider’s console shows it too.'],
  stranger: {
    title: (target: string) => `${target} reaches another home than the one Althar set up.`,
    body: 'Its SSH config may send it elsewhere. Check where it logs in, then read its identity again.',
  },
  identityUnread: 'Set up, but its identity couldn’t be read yet.',
  ran: 'What it ran',
  logout: {
    kicker: 'One thing on the server',
    what: 'It stops when you log out of the server.',
    note: 'To keep it running after logout and start it after a restart, run this on the server once. It needs sudo, which Althar won’t ask for.',
  },
  /** The footer's buttons. */
  trust: 'Trust and continue',
  tryAgain: 'Try again',
  resume: 'Resume',
  inProgress: 'Setting up…',
  /** Once running: the version where it's known, whether as a user of its own, and whether it starts with the server. */
  running: (version: string | undefined, host: string, own: boolean, starts: boolean) =>
    `althar-host${version === undefined ? '' : ` ${version}`} is running on ${host}${own ? ' as althar' : ''}${starts ? ', and starts with it.' : '.'}`,
  /** On the window's homes chip, while its dialog is closed. */
  chip: {
    ready: 'Ready to connect',
    stopped: 'Setup stopped',
    needsYou: 'Needs you',
    paused: 'Paused',
    reconnecting: 'Reconnecting…',
    getting: (percent: number) => `Getting althar-host · ${percent}%`,
    at: (at: number) => `${steps[at] ?? ''}…`,
    label: (host: string, said: string) => `Setting up ${host}: ${said}. Show it`,
  },
}

/** Connect a home's button, by where the connection stands (useFlow). */
const flow = {
  pairing: 'Pairing…',
  pair: 'Pair and open',
  connecting: 'Connecting…',
  checking: 'Checking…',
  connect: 'Connect',
  check: 'Check host',
}

/** A saved home's connection, changed (EditConnection). */
const editConnection = {
  sshHost: 'SSH host',
  options: 'Connection options',
  checking: (host: string) => `Checking ${host}…`,
  saveNew: 'Save as a new home',
  different: (host: string, home: string, target: string) => `${host} has a different home. ${home} stays on ${target}.`,
  savedNew: (name: string) => `Saved ${name} as a new home.`,
  same: 'Same home as before',
  cancel: 'Cancel',
  save: 'Check and save',
  identity: 'Identity',
}

/** A home's window before it first connects (HomeOpening). */
const homeOpening = {
  overSsh: 'Connecting over SSH…',
  securely: 'Connecting securely…',
  goBack: 'Go back',
  tryAgain: 'Try again',
}

/** The home a window is on, before main says which (windowHome). */
const windowHome = { thisHome: 'This home' }

/** The window's home in its bar, and its menu (HomeConnections). */
const homeMenu = {
  /** The menu's name, and the chip's in this computer's window. */
  label: 'Computers',
  /** Said of the home's glyph where something waits on the person in another home. */
  elsewhere: 'Something needs you in another home',
  thisWindow: 'This window',
  running: (n: number) => `${number(n)} running`,
  disconnected: 'Disconnected',
  /** After the count of what waits on the person there, for a screen reader. */
  needYou: (n: number) => plural(n, { one: ' thing needs you', other: ' things need you' }),
  reconnect: 'Reconnect',
  homes: 'Homes',
  connectHome: 'Connect a home…',
  manageHomes: 'Manage homes…',
  addWorker: 'Add a worker…',
  manageWorkers: 'Manage workers…',
  pairPhone: 'Pair a phone…',
  thisMac: 'This Mac',
  reconnecting: 'Reconnecting…',
  /** The chip's name for a screen reader: the home, and how it is connected. */
  chip: (name: string, state: 'disconnected' | 'reconnecting' | 'ssh' | 'connected' | null, menu: string) =>
    `${name}${state === null ? '' : { disconnected: ', disconnected', reconnecting: ', reconnecting', ssh: ', over SSH', connected: ', connected' }[state]}. ${menu}`,
}

/** Manage homes (ManageHomes). */
const manageHomes = {
  title: 'Homes',
  done: 'Done',
  thisComputer: 'This computer',
  thisWindow: 'This window',
  connect: 'Connect a home',
  forgot: (name: string) => `Forgot ${name}.`,
  undo: 'Undo',
  /** Setting up a security key for a home: in its menu, and the line under it while the browser has it. */
  key: {
    setUp: 'Set up a security key…',
    opening: 'Opening your browser…',
    opened: 'Finish setting up the key in your browser.',
    again: 'Try again',
  },
  disconnected: 'Disconnected',
  connecting: 'Connecting…',
  isOpen: 'Open',
  identityCopied: 'Identity copied',
  more: (name: string) => `${name}, more`,
  open: 'Open',
  openNewWindow: 'Open in a new window',
  rename: 'Rename',
  editConnection: 'Edit connection',
  copyIdentity: 'Copy identity',
  forget: 'Forget',
  name: 'Name',
  /** What a project is doing, in a few words. */
  doing: (working: number, yours: number) => {
    if (yours > 0) return working > 0 ? `${number(working)} running, needs you` : 'Needs you'
    return working > 0 ? `${number(working)} running` : 'Nothing running'
  },
  unreadLocal: 'Its projects show here once a window on it opens.',
  unread: 'Open it to see its projects here.',
  /** `add` is the link to a new project. */
  noProjects: <T>(add: T) => ['No projects yet. ', add],
  newProject: 'New project',
  repair: 'To change this secure connection, pair a new connection with a code from the host.',
  close: 'Close',
  pairNew: 'Pair a new connection…',
}

/** A part of a screen the home doesn't let this window change (HomeHolds). */
const homeHolds = {
  cantChange: (home: string) => `This window can’t change these on ${home} yet.`,
  /** Why a part isn't shown, before what still holds there: the same words wherever it is. */
  far: (what: 'it' | 'them') => `A window on another computer can’t show ${what} yet.`,
}

/** What an older home's update brings, by what the section can't do: offered, and where no release brings it yet. */
interface Behind {
  update: (home: string) => string
  coming: (home: string) => string
}

/** (HomeBehind) */
const homeBehind = {
  agents: {
    update: (home: string) => `Update ${home} to sign its agents in from here`,
    coming: (home: string) => `Signing ${home}’s agents in from here comes with its next update`,
  },
  hosts: {
    update: (home: string) => `Update ${home} to connect GitHub or GitLab there from here`,
    coming: (home: string) => `Connecting GitHub or GitLab on ${home} from here comes with its next update`,
  },
  servers: {
    update: (home: string) => `Update ${home} to show its MCP servers here`,
    coming: (home: string) => `${home}’s MCP servers show here with its next update`,
  },
  skills: {
    update: (home: string) => `Update ${home} to show its skills here`,
    coming: (home: string) => `${home}’s skills show here with its next update`,
  },
  instructions: {
    update: (home: string) => `Update ${home} to show your instructions here`,
    coming: (home: string) => `Your instructions on ${home} show here with its next update`,
  },
  settings: {
    update: (home: string) => `Update ${home} to change these from here`,
    coming: (home: string) => `Changing these from here comes with ${home}’s next update`,
  },
  editor: {
    update: (home: string) => `Update ${home} to open its files in an editor here`,
    coming: (home: string) => `Opening ${home}’s files in an editor here comes with its next update`,
  },
  /** A part of a project's settings the home doesn't show this window yet. */
  shown: {
    update: (home: string) => `Update ${home} to show this here`,
    coming: (home: string) => `This shows here with ${home}’s next update`,
  },
  /** Under the title, where no release brings it yet. */
  unreleased: (home: string) => `No Althar host release has it yet. Once one does, update ${home} here.`,
} satisfies Record<string, Behind | ((home: string) => string)>

/** What the window's homes share (useHomes). */
const useHomes = {
  unchanged: 'The home connection could not be changed. Try again.',
  notOpened: 'Not opened yet',
  justNow: 'Just now',
  minutesAgo: (n: number) => plural(n, { one: '1 minute ago', other: `${number(n)} minutes ago` }),
  hoursAgo: (n: number) => plural(n, { one: 'An hour ago', other: `${number(n)} hours ago` }),
  yesterday: 'Yesterday',
  daysAgo: (n: number) => plural(n, { one: '1 day ago', other: `${number(n)} days ago` }),
}

export const homes = {
  experimental,
  connectHome,
  drawing,
  setUp,
  flow,
  editConnection,
  homeOpening,
  windowHome,
  homeMenu,
  manageHomes,
  homeHolds,
  homeBehind,
  useHomes,
}
