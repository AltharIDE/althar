/* The main process: the menu, dialogs, windows, quitting, updates, the edge. */

import { formats } from '../../formats'

const { list, number, plural } = formats('en-GB')

/** The app's menu. A Mac's menus are in title case; elsewhere, as the window's words are. */
const menu = {
  file: 'File',
  edit: 'Edit',
  view: 'View',
  computers: 'Computers…',
  checkForUpdates: 'Check for Updates…',
  report: (mac: boolean) => (mac ? 'Report a Problem…' : 'Report a problem…'),
}

/** The tray's menu off a Mac, where Althar's mark is in the system tray. */
const edge = {
  open: 'Open Althar',
  quit: 'Quit Althar',
  waiting: (count: number) => plural(count, { one: '1 thing waiting on you', other: `${number(count)} things waiting on you` }),
}

const quit = {
  /** What Althar says the first time closing its last window leaves it in the system tray: a notification. */
  inTray: { title: 'Althar is still working', body: 'It’s in the system tray.' },
}

/** The dialog of the app menu's Check for Updates…. */
const updates = {
  current: 'Althar is up to date',
  currentDetail: (version: string) => `${version} is the newest version.`,
  downloading: (version: string) => `Althar ${version} is downloading`,
  downloadingDetail: 'When it’s ready, a line in the window’s bar says so. It installs when you restart Althar or quit it.',
  ready: (version: string) => `Althar ${version} is ready`,
  readyDetail: 'Restart now to use it. Otherwise it installs when you quit Althar.',
  readyWorking: 'Work is running, so Althar won’t restart now. It installs when you quit Althar, or restart once the work is done.',
  /** On a Mac whose account isn't an administrator's: it goes in only by a password, which is asked for only at a restart. */
  readyAsks: 'Restart now to use it. Your Mac asks for an administrator’s password first.',
  readyAsksWorking:
    'Work is running, so Althar won’t restart now. Restart once the work is done. Your Mac asks for an administrator’s password first.',
  /** Said by the system beside the password it asks for. */
  password: 'Althar needs an administrator’s password to update itself.',
  restart: 'Restart',
  later: 'Later',
  ok: 'OK',
  failed: 'Althar couldn’t check for updates',
}

/** The part of Althar that does the work: its process stopping, or not being there yet. */
const runtime = {
  stoppedTitle: 'Althar stopped',
  stopped: (code: number) => `Althar's runtime keeps stopping (code ${code}). Open Althar again to carry on.`,
  /** In place of `stopped` where what stops it is the folder its data is in. */
  noRoom: (folder: string) => `There is no room left in ${folder}, where Althar keeps its data. Make some, then open Althar again.`,
  noWriting: (folder: string) => `Althar can’t write in ${folder}, where it keeps its data. Allow it to, then open Althar again.`,
  startLocalFirst: 'Start the local workspace before connecting to the worker.',
}

/** Said by the system itself, as Althar goes, where no window of its opens: the computer has nothing to draw one with. */
const unopened = {
  title: 'Althar couldn’t open its window',
  body: 'This computer’s graphics driver can’t draw Althar. Your projects are as you left them.',
  /** After either: the last version that draws another way, and the address it is downloaded from. */
  earlier: (version: string, address: string) => `Althar ${version} may still open here: ${address}`,
  /** The same, where the version isn’t known. */
  earlierOnes: (address: string) => `An earlier version may still open here: ${address}`,
  bodyOnLinux:
    'Althar draws with Vulkan, and this computer has no driver for it. On most systems the package is mesa-vulkan-drivers. Your projects are as you left them.',
  /** In the terminal it was started from: no screen is there to open on, as over ssh. */
  noDisplay: 'Althar opens in a window, and there is no display here to open it on. Start it from your desktop.',
  /** The same, where one is named and doesn’t answer; `named` is as the environment says it, DISPLAY=:0. */
  displaySilent: (named: string) => `Althar can’t reach the display it was given (${named}). Start it from your desktop.`,
}

/** What a window on another computer's workspace is told where it asks for something of this computer's. */
const windows = {
  localServicesUnavailable: 'This connection cannot use files, previews or credentials on this computer. Use a local window for them.',
}

/** The system's folder pickers. */
const folders = {
  account: 'Choose the folder the agent keeps this account’s sign-in in',
  repository: 'Choose a folder in a git repository',
  projectFolders: 'Choose the project’s folders',
  placeTitle: 'Choose where to make the repository',
  placeNamed: (name: string) => `Choose the folder ${name} goes in`,
  place: 'Choose the folder the repository goes in',
  makeHere: 'Make it here',
  cloneTitle: 'Choose where to clone it',
  clone: 'Choose the folder the repository is cloned into',
  cloneHere: 'Clone here',
  /** The native app on a Linux desktop whose portal has no file chooser, where no picker opens. */
  unopened: 'The file picker couldn’t be opened.',
  unopenedDetail: 'Install your desktop’s xdg-desktop-portal, with its file chooser, then try again.',
}

/** The native app's page in a screen's place, once drawing it failed twice in a row. */
const window = {
  brokeTitle: 'This screen stopped working',
  broke: 'Althar opened it again, and it failed again. Your work goes on, and what you typed is kept.',
  home: 'Go to Home',
}

/** Settings' row for where new tasks' folders go: its picker, and why a folder is refused. */
const taskFolders = {
  /** The row's name for the person's home folder. */
  home: 'Home',
  setOutside: 'Where task folders go is set outside Althar here.',
  title: 'Choose where task folders go',
  message: 'Althar makes a folder named Althar in the one you choose.',
  choose: 'Choose',
  gone: 'That folder isn’t there any more.',
  link: (path: string) => `${path} is a link to another folder. Choose another.`,
  unwritable: 'Althar can’t write in that folder. Choose another.',
  ownData: 'That’s where Althar keeps its own data. Choose another folder.',
  toolchain: 'That folder holds tools agents run. Choose another.',
  repository: 'That folder is in a git repository. Choose one outside it.',
  holdsFiles: (folder: string) => `${folder} already holds files that aren’t Althar’s. Choose another folder.`,
}

/** A picture in a thread saved on this computer. */
const savePicture = {
  /** What a picture without a name is saved as. */
  name: 'Picture',
  /** The save dialog's kind of file, as PNG picture. */
  kind: (extension: string) => `${extension} picture`,
  cannot: 'This picture can’t be saved.',
  notFound: 'Couldn’t find this picture.',
  failed: 'Couldn’t save it there.',
}

/** The system's picker where a page takes only some kinds of file: what each is called, then the choice of any. */
const kindsOfFile = {
  pictures: 'Pictures',
  sounds: 'Sounds',
  videos: 'Videos',
  /** Files of one extension, as PDF files. */
  of: (extension: string) => `${extension} files`,
  every: 'All files',
}

/** Downloading a canvas, or one board of it. */
const canvases = {
  /** What a canvas without a name is saved as. */
  untitled: 'Untitled',
  /** The save dialog's kind of file, as PDF file. */
  kind: (extension: string) => `${extension} file`,
  saveFailed: 'Couldn’t save that file.',
  folderFailed: 'Couldn’t write to that folder.',
  fileMissing: 'A file from this version is missing.',
  unsafeName: 'A file in this canvas has a name that can’t be saved safely.',
  notSvg: 'This diagram isn’t an SVG drawing.',
  boardNotLoaded: 'A board couldn’t load.',
  tooSlow: 'The page took too long to draw.',
  drawFailed: 'Couldn’t draw this canvas.',
  noVersion: 'Couldn’t find this version of the canvas.',
  svgTooLarge: 'This SVG is too large to draw.',
  notDrawn: 'The diagram hasn’t been drawn yet.',
  pageMissing: 'The page from this version is missing.',
  boardsUnread: 'Couldn’t read the boards in this canvas.',
  failed: 'Couldn’t download this canvas.',
  format: 'This canvas can’t be downloaded in that format.',
  noBoard: 'That board isn’t in this version.',
  boardFormat: 'This board can’t be downloaded in that format.',
  boardSize: 'This board can’t be drawn at that size.',
  boardTooLarge: 'This board is too large to draw at that size.',
  boardMissing: 'The board’s file is missing.',
  boardFailed: 'Couldn’t download this board.',
}

/** The window that previews a run on a worker, and the page it shows in place of one that didn't open. */
const preview = {
  title: 'Preview',
  unavailable: 'This preview isn’t answering. Check in Althar that its run is still going.',
  stalled: 'The app on the worker didn’t start answering within a minute. Check its run’s output in Althar.',
  /** A redirect off the run's own address; `site` is empty where it can't be read. */
  sentElsewhere: (site: string) =>
    `The app sent this preview on to ${site === '' ? 'another site' : site}, which a preview doesn’t open. Open it in your browser instead.`,
}

/**
 * What a page asked the browser for, named inside the sentence that says it doesn't get it. Keyed by what main says it
 * asked for (main/browser/guards.ts).
 */
const pagePermissions = {
  camera: 'camera',
  microphone: 'microphone',
  'camera and microphone': 'camera and microphone',
  location: 'location',
  notifications: 'notifications',
  clipboard: 'clipboard',
  'MIDI devices': 'MIDI devices',
  screen: 'screen',
}

/**
 * How a comment on a page or a board says what it is on, in the window and in the person's message: an element at a
 * glance, its words where it has any, and a size, On `span.needs` (“x64”), 80 × 24.
 */
const elements = {
  on: (label: string, said: string, size: string) => `On \`${label}\`${said === '' ? '' : ` (“${said}”)`}, ${size}`,
  selector: (selector: string) => `Selector: \`${selector}\``,
}

/** Keeping sign-ins and connection keys in the system's keychain. */
const keyring = {
  noPortalKey:
    'Althar has nowhere app-specific to keep sign-ins safely in this Flatpak: start a desktop Secret portal backed by a keyring, then try again.',
  portalUnopened: "Althar couldn't open this saved sign-in safely. Sign in again to replace it.",
  noKeyring: 'Althar has nowhere safe to keep sign-ins: install and start a keyring (gnome-keyring or KWallet), then try again.',
  noKeychain: 'The keychain Althar seals sign-ins with isn’t available.',
  unlockToPair: 'Unlock the system keyring before pairing this workspace. Connection keys cannot be saved here safely yet.',
  keyUnopened: 'This connection key could not be opened by the system keyring. Unlock it or pair the workspace again.',
}

/** Connecting to workspaces on other computers: what the window is told where something stops it. */
const workspaces = {
  checkExpired: 'This workspace check expired or belongs to another window. Check the host again.',
  notRestorable: 'This workspace can’t be put back now. Check its host to connect again.',
  chooseProject: 'Choose a project on the workspace.',
  closing: 'Althar is closing its workspace connections.',
  chooseSaved: 'Choose a saved workspace.',
  usePairingCode: 'Use a pairing code from the host in an open Althar window.',
  severalPairing: 'Several workspaces are being connected. Try again shortly.',
  severalChecking: 'Several hosts are being checked. Try again shortly.',
  windowGone: 'This window is no longer open.',
  forgotten: 'This saved workspace was forgotten. Check its host to connect again.',
  otherWorkspace: (host: string) => `${host} has a different workspace.`,
  chooseForget: 'Choose a saved workspace to forget.',
  unexpectedIdentity: 'The workspace returned an unexpected identity or authority.',
  disconnected: 'The workspace disconnected. Reconnect to see its latest state.',
}

const workspaceConnections = {
  /** What this computer is called on a workspace it pairs with, where it has no name. */
  computerName: 'Althar desktop',
  severalClosing: 'Several workspace connections are closing. Try again shortly.',
  busy: 'Workspace connections are busy. Try again shortly.',
  codeExpired: 'This pairing code expired. Create a new one on the host.',
  pairingCancelled: 'Pairing was cancelled.',
  pasteCode: 'Paste a pairing code from the host.',
  openPaired: 'Open the workspace through its paired HTTPS connection first.',
  confirmationOpen: 'Finish the security-key confirmation already open in your browser.',
  connectionChanged: 'This workspace connection changed.',
  chooseForget: 'Choose a saved workspace to forget.',
  chooseRestore: 'Choose a saved workspace to restore.',
  setUpByHand: 'Set the workspace up by hand, then connect to it over SSH or with a pairing code.',
  chooseSetupAction: 'Choose what to do with the setup.',
  onlySsh: 'Only a workspace reached over SSH updates from its window.',
  releaseUnknown: 'Couldn’t find out the newest host release.',
  couldNotStart: 'The connection could not start. Unlock the system keyring or pair this workspace again.',
  reconnectForPreview: 'Reconnect to the workspace to open its preview.',
  workspaceChanged: 'The workspace connection changed.',
  previewElsewhere: 'The preview opened on a different workspace connection.',
}

/** The process that reaches a workspace, or checks a host. */
const workspaceProcess = {
  closed: 'The workspace connection closed. Check the host and reconnect.',
  unexpectedIdentity: 'The workspace returned an unexpected identity or authority.',
  cancelled: 'The workspace check was cancelled.',
  noAnswer: 'The host did not answer its check. Check its SSH configuration and service.',
  invalid: 'The workspace returned invalid connection information.',
  couldNotStart: 'The host check could not start.',
}

const credentials = {
  unsafe: 'Saved connection keys could not be opened safely. Unlock the system keyring or pair the workspace again.',
  busy: 'Connection keys are busy. Try again shortly.',
  full: 'Forget an unused workspace before pairing another.',
}

const workspaceStore = {
  unsafe: 'Saved workspace connections could not be read safely. Check this app profile’s permissions.',
  name: 'Give the workspace a name of at most 120 characters, without control characters.',
  target: 'Use an SSH host or alias and absolute paths for optional connection settings.',
  distro: 'Choose a WSL distro by its name.',
  forgotten: 'This saved workspace was forgotten. Check its host to connect again.',
  busy: 'Workspace connection settings are busy. Try again.',
  full: 'Forget an unused workspace before saving another connection.',
  newCode: 'Use a new pairing code to change a secure connection.',
}

/** A release that a workspace or a worker can't be set up from. */
const release = {
  none: 'No althar-host release is published to set a workspace up from.',
  rejected: 'The althar-host release failed its check.',
  needsNewerApp: 'The newest althar-host release needs a newer Althar app.',
}

/** Setting a workspace up over SSH: the lines of What it ran. */
const setup = {
  quitPartway: '(Althar quit partway: the server keeps what it had)',
  facts: (arch: string, freeGb: number, git: boolean) => `Linux · ${arch} · ${number(freeGb)} GB free${git ? ' · git' : ''}`,
  /** The command that gives the workspace a user of its own. */
  makeUser: 'useradd --create-home althar · your SSH key to ~althar/.ssh/authorized_keys · loginctl enable-linger althar',
  /** After the command that reaches it, once the workspace has a user of its own. */
  asAlthar: "(from here on, the workspace is althar's)",
  checked: (version: string) => `althar-host ${version}: checked against Althar’s release key`,
  downloading: (version: string) => `althar-host ${version}: downloading on the server`,
  sending: (version: string) => `althar-host ${version}: sending from this computer`,
  followingTransfer: '(a transfer is under way on the server: following it)',
  newWorkspace: (workspaceId: string) => `althar-host init: a new workspace, ${workspaceId}`,
  statusReady: (workspaceId: string) => `althar-host status: ready, ${workspaceId}`,
  interrupted: '(it stopped on the server: picking up where it got to)',
  tryingFrom: (step: string) => `(trying again from: ${step})`,
  reconnecting: (host: string) => `Connection to ${host} closed. Reconnecting: the setup goes on there meanwhile.`,
  unknownHost: (host: string, type: string, fingerprint: string) =>
    `The authenticity of host '${host}' can't be established. ${type} key fingerprint is ${fingerprint}.`,
  /** `why` is what the system said, or null where it said nothing. */
  keyNotKept: (file: string, why: string | null) => `Couldn’t keep the key in ${file}: ${why ?? 'it couldn’t be written'}`,
  trusted: (host: string, fingerprint: string, file: string) => `Trusted ${host} (${fingerprint}), kept in ${file}`,
  stopped: '(stopped: what it had done stays, and it picks up from there)',
  resuming: '(resuming: the server has what it had)',
  tryingAgain: '(trying again)',
  downloadFailed: 'The release could not be downloaded.',
  tooLarge: 'The release is larger than its manifest says.',
  wrongDigest: 'The release did not match its signed digest.',
  /** In a WSL distro on this PC, where Althar does as root what a server's administrator would. */
  wsl: {
    quitPartway: '(Althar quit partway: the distro keeps what it had)',
    account: 'useradd --create-home althar: the distro’s default user is root, so the workspace gets a user of its own',
    linger: (login: string) => `loginctl enable-linger ${login}: althar-host runs whenever the distro does`,
    downloading: (version: string) => `althar-host ${version}: downloading in the distro`,
    copying: (version: string) => `althar-host ${version}: copying in from this PC`,
    noDownload: '(the distro couldn’t download it: copying it in from this PC instead)',
    systemd: (distro: string) => `Turning systemd on in ${distro}: [boot] systemd=true in /etc/wsl.conf, then ${distro} starts again`,
    reconnecting: (distro: string) => `wsl.exe closed. Starting ${distro} again: the setup goes on there meanwhile.`,
  },
}

/** Adding this computer's MCP servers to a workspace: the system's dialog that asks, and what the window is told after. */
const servers = {
  addOne: (name: string, workspace: string) => `Add ${name} to ${workspace}?`,
  addSeveral: (count: number, workspace: string) => `Add ${number(count)} MCP servers to ${workspace}?`,
  oneGoes: (workspace: string) =>
    `It goes into ${workspace}’s agents’ settings as your agents keep it here, with any tokens written out in its settings.`,
  severalGo: (names: ReadonlyArray<string>, workspace: string) =>
    `${list(names, 'unit')} go into ${workspace}’s agents’ settings as your agents keep them here, with any tokens written out in their settings.`,
  add: 'Add',
  cancel: 'Cancel',
  silent: 'The workspace didn’t answer, so nothing was added. Try again once it’s connected.',
  silentOn: (name: string) =>
    `The workspace didn’t answer about ${name}: it may have been added or not, and nothing after it was sent. Look at the home’s list before you add it again.`,
  refused: 'The workspace didn’t take it.',
}

/** Updating a workspace from its window; `name` is the workspace's. */
const workspaceUpdate = {
  dns: (name: string, host: string) => `${name}’s DNS didn’t answer for ${host}.`,
  noConnection: (name: string, host: string) => `${name} couldn’t connect to ${host}.`,
  slow: (host: string, name: string) => `${host} took too long to answer ${name}.`,
  limiting: (host: string, name: string) => `${host} is limiting requests from ${name}. Try again in an hour.`,
  httpStatus: (host: string, name: string, status: string) => `${host} answered ${name} with HTTP ${status}.`,
  notDownloaded: (name: string) => `${name} couldn’t download the update.`,
  noUpdate: (name: string) => `${name} found no update it could take.`,
  damaged: (name: string) => `The update ${name} downloaded was damaged. Nothing changed.`,
  newFormat: (name: string) => `The update changes how ${name} stores its data, and Althar couldn’t look at it first. Try again.`,
  appTooOld: (name: string) => `${name}’s update needs a newer Althar app. Update this app first.`,
  noNewer: (name: string) => `There’s no newer Althar for ${name} yet.`,
  notApplied: (name: string) => `${name} downloaded the update but didn’t apply it.`,
  noSignIn: (name: string) => `SSH couldn’t sign in to ${name}.`,
  unreachable: (name: string) => `Couldn’t reach ${name} over SSH.`,
  tooLong: (name: string) => `${name} took too long to update. It may still be updating: check again in a few minutes.`,
  failed: (name: string) => `${name} couldn’t update.`,
  releaseNeedsNewerApp: (version: string, name: string) =>
    `Althar ${version} for ${name} needs a newer Althar app. Update this app first, then ${name}.`,
  releaseTooOld: (version: string, name: string) => `Althar ${version} for ${name} doesn’t work with this Althar app.`,
  versionUnsaid: (name: string) => `${name} didn’t say which Althar it runs.`,
}

/** Workers added over SSH from Settings › Computers: what the window is told where it can't. */
const workers = {
  releaseUnknown: 'Couldn’t find out whether a release can add a worker.',
  noSshKeys: 'This Althar can’t reach your SSH keys: add the worker with a code instead.',
  pairedWorkspace: 'A window on a workspace paired over the network can’t reach its workers over SSH.',
  giveAddress: 'Give the worker’s SSH address.',
  chooseAction: 'Choose what to do with the worker.',
  chooseWorker: 'Choose one of the workspace’s workers.',
  chooseAgent: 'Choose one of the worker’s agents.',
}

/** Adding a worker: the lines of What it ran, and what stops a sign-in. */
const workerSetup = {
  facts: (arch: string, freeGb: number) => `Linux · ${arch} · ${number(freeGb)} GB free`,
  /** The command that gives the worker a user of its own. */
  makeUser: 'useradd --create-home althar · your SSH key to ~althar/.ssh/authorized_keys · loginctl enable-linger althar',
  sandboxRule: 'AppArmor: bubblewrap may make namespaces for the worker (/etc/apparmor.d/althar-worker-bwrap)',
  checked: (version: string) => `althar-worker ${version}: checked against Althar’s release key`,
  downloading: (version: string) => `Release ${version}: downloading on the machine`,
  sending: (version: string) => `Release ${version}: sending from this computer`,
  sandbox: (problem: string) => `Sandbox: ${problem}`,
  /** `fingerprint` is null where it isn't known. */
  trusted: (fingerprint: string | null, file: string) => `Trusted ${fingerprint ?? 'its key'}: added to ${file}`,
  signed: (workerId: string) => `Signed by the workspace as ${workerId}: starting the worker’s service`,
  sandboxCommand: (name: string) => `$ sudo -n sh -c '…' on ${name}`,
  checkingAgain: (name: string) => `Checking ${name} again`,
  checkingReach: (name: string) => `Checking whether ${name} reaches its workspace`,
  signInStopped: 'The sign-in stopped.',
  signInUnreachable: 'The worker couldn’t be reached over SSH.',
}

/** Copying the files of a task that runs on a worker onto this computer. */
const workerSnapshot = {
  title: 'Choose where the copy goes',
  message: 'Choose the folder the task’s files are copied into',
  copyHere: 'Copy here',
  workspaceCopyTitle: 'Copy the workspace’s files instead?',
  workspaceCopyDetail: 'The workspace has the task’s files as its last checkpoint brought them back.',
  homeCopy: 'Copy the workspace’s files',
  cancel: 'Cancel',
  failed: 'Althar couldn’t copy the task’s files.',
  failedDetail: 'Check that the workspace is connected, Git is installed and the folder has room, then try again.',
}

export const app = {
  menu,
  edge,
  quit,
  updates,
  runtime,
  unopened,
  windows,
  folders,
  taskFolders,
  window,
  savePicture,
  canvases,
  kindsOfFile,
  preview,
  pagePermissions,
  elements,
  keyring,
  workspaces,
  workspaceConnections,
  workspaceProcess,
  credentials,
  workspaceStore,
  release,
  setup,
  servers,
  workspaceUpdate,
  workers,
  workerSetup,
  workerSnapshot,
}
