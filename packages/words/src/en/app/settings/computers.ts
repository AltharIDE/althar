/* Settings › Computers and Work on this computer (features/settings/computer). */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

export const computers = {
  computers: {
    phones: 'Phones',
    pairPhone: 'Pair a phone…',
  },
  /** Where new tasks' folders go. */
  taskFolderPlace: {
    notBack: (folder: string, why: string) => `Couldn’t go back to ${folder}: ${why}`,
  },
  /** Finished tasks' folders. */
  taskFolders: {
    failed: 'That couldn’t be done. Try again.',
    someFailed: (n: number) =>
      plural(n, {
        one: 'One folder couldn’t be removed: something has it open.',
        other: `${number(n)} folders couldn’t be removed: something has them open.`,
      }),
    waitFailed: 'That choice couldn’t be kept.',
  },
  /** Add a worker. */
  addWorker: {
    emptyAddress: 'Give its SSH address, as you would after ssh.',
    badAddress: 'That isn’t an SSH address. Use a name from your SSH config, or user@host.',
    codeFailed: 'The workspace couldn’t make a code.',
    noRelease: 'There’s no Althar release with workers yet.',
    newest: (newest: string | null) =>
      newest === null
        ? 'No host release is published. Check again once one is out.'
        : `The newest host release, ${newest}, came before workers. Check again once a newer one is out.`,
    releaseUnknown: 'Couldn’t find out which release to install from. Check your connection, then check again.',
    /** The workspace a worker joins, where its name isn't known. */
    itsWorkspace: 'its workspace',
    /** A machine that joined with a code, where its name isn't known. */
    theMachine: 'The machine',
    /* Where it stopped: what happened, and what to do. `name` is the machine's. */
    authFailed: {
      title: (name: string) => `Couldn’t sign in to ${name} over SSH.`,
      body: 'Check that this works from here with your SSH key:',
    },
    unreachable: {
      title: (name: string) => `${name} couldn’t be reached.`,
      body: 'Check its address, and that it’s on and reachable from here.',
    },
    hostKeyChanged: {
      title: (name: string) => `${name}’s SSH key isn’t the one you trusted before.`,
      body: 'Where you expect that, as for a machine set up again, forget its old key, then try again:',
    },
    unsupported: 'A worker needs 64-bit Linux, on x64 or arm64.',
    noSystemd: 'A worker needs systemd, with a service manager for its user.',
    notEnoughDisk: {
      title: (name: string) => `${name} hasn’t the room for the worker.`,
      body: 'Free a gigabyte or so, then try again.',
    },
    noReleaseToInstall: {
      title: 'There’s no Althar release to install yet.',
      body: 'Set the worker up by hand for now, from the host’s README.',
    },
    rejected: {
      title: 'The release didn’t pass its signature check.',
      body: 'Nothing was installed.',
    },
    notDownloaded: (name: string) => `The release couldn’t get to ${name}.`,
    accountConflict: {
      title: (name: string) => `${name} has a user named althar that Althar didn’t make.`,
      body: 'Reach it as a user of your own instead.',
    },
    lingerOff: {
      title: (name: string) => `${name} would stop the worker whenever you log out.`,
      body: 'Its login can’t keep services running on its own. Have its administrator run this, then try again:',
    },
    noPublicKey: {
      title: 'Althar couldn’t tell which of your SSH keys logged in, to make the worker’s user with it.',
      body: 'Reach it as a user of your own rather than root, or load your key into ssh-agent.',
    },
    notSigned: 'The workspace couldn’t sign the worker’s key.',
    stopped: 'Stopped.',
    stoppedAdding: 'Adding the worker stopped.',
    /* What its check found. */
    sandboxStarts: 'Its sandbox starts. Sign its agents in on its sheet.',
    sandboxStartsAnd: (agents: ReadonlyArray<string>) => `Its sandbox starts, and ${list(agents)} started.`,
    sandboxCantStart: (name: string) => `Its agents’ sandbox can’t start on ${name}.`,
    needsAdministrator: 'Its login can’t use sudo without a password. Have its administrator run this once, then check again:',
    stillFails: 'It still can’t after that. Have its administrator look at this, then check again:',
    namespacesOff: 'This Linux keeps user namespaces off, which the sandbox needs. Have its administrator turn them on.',
    allowNamespaces:
      'This Linux lets only programs it names make the namespaces the sandbox needs. Allow the worker’s once, as an administrator:',
    sandboxMissing: {
      title: (name: string) => `The worker on ${name} is missing what its sandbox needs.`,
      body: 'Try again to install it afresh.',
    },
    logSays: 'Althar’s log says what it found.',
    agentCouldntStart: (agent: string, name: string) => `${agent} couldn’t start on ${name}.`,
    /* Why it hasn't connected. `workspace` is the workspace it joins: This Mac, or its name. */
    reachesNotConnected: (home: string) => `It reaches ${home}, but hasn’t connected.`,
    cantReach: (home: string) => `It can’t reach ${home}.`,
    noSsh: 'It doesn’t answer over SSH any more.',
    elsewhere: 'Its computer belongs to another workspace now.',
    notConnected: (home: string) => `It hasn’t connected to ${home}.`,
  },
}
