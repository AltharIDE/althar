/*
 * features/workspaces: a Linux distro in WSL on a PC, as a workspace (Distros, useWsl, SetUp's troubles in WSL, and
 * WslFolderOffer on New project).
 */

import { formats } from '../../../formats'

const { number } = formats('en-GB')

/** The setup's steps in a distro, in order (main/workspaces/setup.ts): the distro started rather than a server reached. */
const steps = (distro: string) => [
  `Start ${distro}`,
  'Look it over',
  'Get althar-host',
  'Make it a workspace',
  'Start its service',
  'Read its identity',
]
const stepsWithin = (distro: string) => [
  `start ${distro}`,
  'look it over',
  'get althar-host',
  'make it a workspace',
  'start its service',
  'read its identity',
]

/** WSL on this PC, as Connect a workspace offers it. `device` is this computer, as the person knows it: this PC. */
const wsl = {
  /** Under a WSL workspace's name, wherever a workspace says where it is. */
  where: (device: string) => `WSL on ${device}`,
  /** On the drawing: this PC's card, and the distro's while none is picked. */
  windows: 'Windows',
  aDistro: 'A WSL distro',
  notHereYet: (device: string) => `Not on ${device} yet`,
  /** Connect a workspace's way in (Drawing's route card), and what choosing it means. */
  route: {
    title: 'WSL',
    looking: 'Looking for distros…',
    /** Its line: what WSL has on this PC that can be a workspace. */
    line: (installed: boolean, usable: number, first: string, device: string) =>
      !installed
        ? `Not on ${device} yet.`
        : usable === 0
          ? 'No distro in it yet.'
          : usable === 1
            ? `${first}, on ${device}.`
            : `${number(usable)} distros on ${device}.`,
    linux: (device: string) =>
      `Linux on ${device}, through WSL. Althar installs itself in the distro, so tasks, git and terminals run in Linux, beside your code there. It runs while Althar is open: no server, no SSH key.`,
  },
  /** The method's name in the form's switch. */
  method: 'WSL',
  /** The form, with WSL chosen: what it does, its distros to pick from, and what to do where there's none. */
  form: {
    runsInside:
      'Althar runs inside the distro, so tasks, git and terminals run in Linux, beside your code there. It installs itself; there’s nothing to set up by hand.',
    distros: 'Distro',
    default: 'Default',
    /** A distro's line under its name: its WSL, and whether it runs or is a workspace already. */
    line: (version: 1 | 2, running: boolean, saved: boolean) =>
      saved ? 'A workspace already' : version === 1 ? 'WSL 1 · a workspace needs WSL 2' : `WSL 2 · ${running ? 'Running' : 'Stopped'}`,
    looking: 'Looking for WSL’s distros…',
    stopped: (distro: string) => `${distro} is stopped. Setting it up starts it.`,
    versionOne: (distro: string) => `${distro} runs WSL 1, which can’t keep a workspace. Change it to WSL 2 in a Windows terminal:`,
    noDistro: (device: string) =>
      `WSL is on ${device}, with no Linux distro in it yet. Install one in a Windows terminal, then look again.`,
    notInstalled: (device: string) =>
      `WSL isn’t on ${device} yet. Install it in a Windows terminal run as administrator, restart ${device}, then look again.`,
    unread: 'Althar couldn’t read WSL’s distros. Look again in a moment.',
    lookAgain: 'Look again',
    setItUp: 'Set it up',
    startAndSetUp: 'Start it and set it up',
    open: (distro: string) => `Open ${distro}`,
    opening: (distro: string) => `Opening ${distro}…`,
    reading: 'Reading its identity…',
    /** Once set up, before its window opens. */
    opens: (device: string, distro: string, shortcut: string) =>
      `Its projects open in a window of its own. ${shortcut} goes between ${device} and ${distro}.`,
    another: 'Choose another distro',
  },
  /** Setting a distro up (SetUp, in WSL): its steps, what each did, and what stopped it. */
  setUp: {
    steps,
    /** Under Start <distro>, once it's known: the user the workspace runs as there. */
    runsAs: (login: string) => `Runs as ${login}`,
    /** On the window's workspaces chip, while its dialog is closed: the step it's at. */
    chipAt: (distro: string, at: number) => `${steps(distro)[at] ?? ''}…`,
    starts: (device: string) => `Runs while Althar is open on ${device}, restarts if it stops`,
    copying: (device: string) => `Copying it from ${device}`,
    running: (version: string | undefined, distro: string, login: string | undefined) =>
      `althar-host${version === undefined ? '' : ` ${version}`} is running in ${distro}${login === undefined ? '' : ` as ${login}`}.`,
    /** The footer's button that puts systemd right: turned on and the distro restarted, or only restarted. */
    turnOnSystemd: 'Turn on systemd',
    restart: (distro: string) => `Restart ${distro}`,
    troubles: {
      missing: {
        title: (distro: string) => `${distro} isn’t in WSL any more.`,
        body: 'It may have been removed or renamed. Choose the distro it is now.',
      },
      notInstalled: {
        title: (device: string) => `WSL isn’t working on ${device}.`,
        body: (device: string) =>
          `Virtualization may be off, or WSL needs installing. Run this in a Windows terminal as administrator, restart ${device}, then try again.`,
      },
      wontStart: {
        title: (distro: string) => `${distro} wouldn’t start.`,
        body: 'What it ran says why. Restarting WSL often helps: run this in a Windows terminal, then try again.',
      },
      dropped: {
        title: (distro: string) => `${distro} stopped answering partway.`,
        body: 'What it has done stays there, and Try again picks up from it.',
      },
      noSystemd: {
        title: (distro: string) => `${distro} runs without systemd, which a workspace needs.`,
        body: (distro: string) =>
          `Althar can turn it on in /etc/wsl.conf and restart ${distro}. Anything running in ${distro} stops while it restarts.`,
      },
      systemdPending: {
        title: (distro: string) => `systemd is on in ${distro}’s wsl.conf, but ${distro} hasn’t restarted with it yet.`,
        body: (distro: string) => `Restart ${distro} to start it. Anything running in ${distro} stops while it restarts.`,
      },
      noUserManager: {
        title: (distro: string) => `systemd in ${distro} didn’t start a session for its user.`,
        body: (distro: string) => `Restart ${distro}, then try again.`,
      },
      unsupported: {
        title: (distro: string) => `${distro} isn’t 64-bit Linux.`,
        body: 'A workspace runs on 64-bit Linux, on Intel or Arm.',
      },
      accountConflict: {
        title: (distro: string) => `${distro} already has a user called althar that Althar didn’t make.`,
        body: (distro: string) =>
          `Make a regular user of your own ${distro}’s default (it asks for one as it’s installed), then choose it again.`,
      },
      account: {
        title: (distro: string) => `Althar couldn’t make ${distro} a user of its own, althar.`,
        body: (distro: string) => `What it ran says why. Make a regular user of your own ${distro}’s default, then try again.`,
      },
      uploadFailed: {
        title: (device: string, distro: string) => `althar-host couldn’t be copied from ${device} into ${distro}.`,
        body: 'Restarting WSL often helps: run this in a Windows terminal, then try again.',
      },
      other: {
        title: (distro: string, at: number) => `Setting up ${distro} stopped at ${stepsWithin(distro)[at] ?? 'a step'}.`,
        body: 'What it ran says why, and its log has more: run this in a Windows terminal. Try again picks up where it stopped.',
      },
    },
  },
  /**
   * A folder chosen on this PC that is in a WSL distro, on New project (WslFolderOffer): where it is, and its project
   * offered in the distro, which is a workspace already or is set up as one. `device` is this computer, as the person
   * knows it: this PC.
   */
  folder: {
    inDistro: (distro: string) => `In ${distro}, under WSL`,
    title: (distro: string) => `Make it a project in ${distro}`,
    line: (distro: string, workspace: boolean, where: string) =>
      workspace
        ? `It opens in ${distro}’s window, at ${where}, where its tasks, git and terminals run in Linux.`
        : `Althar sets ${distro} up as a workspace, so tasks, git and terminals run in Linux beside the code. From Windows they’d go through a file share, many times slower.`,
    setUp: (distro: string) => `Set up ${distro} and open it`,
    open: (distro: string) => `Open in ${distro}`,
    opening: (distro: string) => `Opening ${distro}…`,
    another: 'Choose another folder',
    here: (device: string) => `Keep it on ${device}`,
    /** The setup stopped, or another is under way: what's said in the offer's place. */
    elsewhere: (target: string) => `Althar is setting up ${target}. Once it’s done, choose this folder again.`,
  },
  /** A WSL workspace's window before it first connects (WorkspaceOpening). */
  connecting: (distro: string) => `Connecting to ${distro} through WSL…`,
}

export const wslWords = { wsl }
