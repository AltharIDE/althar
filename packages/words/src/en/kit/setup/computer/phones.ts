/* Phones: pairing one, the phones paired, and the relay that reaches this computer from anywhere. */

/** Pair a phone: the code a phone reads, and what it takes. */
const pairPhone = {
  /** The QR's name, read out. */
  qr: 'Pairing code',
  tooLong: 'This workspace’s code is too long for a QR. Paste it in Althar on your phone instead.',
  letIn: (home: string) => `Let phones in to ${home}`,
  /** `here` is what this computer is called: this Mac. */
  letInNote: (here: string) =>
    `Phones on the same Wi-Fi reach it while ${here} is awake. Each one pairs with a code from here before it can open anything.`,
  letInPress: 'Let phones in',
  shutOut: 'Stop letting phones in',
  closed: (home: string) => `${home} doesn’t take phones yet`,
  closedNote: 'A phone reaches a workspace over HTTPS. Run this on it, restart its host, and the code shows here.',
  failed: 'No code this time',
  tryAgain: 'Try again',
  paired: (phone: string) => `${phone} is paired`,
  opens: (home: string) => `It opens ${home} now, with its projects and tasks.`,
  done: 'Done',
  another: 'Pair another phone',
  newCode: 'New code',
  ranOut: 'This code ran out',
  waiting: 'Waiting for your phone',
  /** The time left, read out: 4:59 left. */
  left: (time: string) => `${time} left`,
  scan: 'Scan it with your phone’s camera',
  scanNote: 'It opens Althar on your phone.',
  print: 'Your phone shows this print',
  paste: 'Or paste the code in Althar on your phone',
}

/** The phones a workspace has paired. */
const phoneList = {
  /** The tile that pairs the first, and what a phone is for. */
  pair: 'Pair a phone',
  pairLine: 'Answer your tasks on the go',
  removeTitle: (phone: string) => `Remove ${phone}?`,
  removeNote: (home: string) => `It can’t open ${home} again until you pair it again.`,
  cancel: 'Cancel',
  remove: 'Remove',
  justNow: 'Paired just now',
  /** When it paired, in words: 3 Nov, Today. */
  paired: (when: string) => `Paired ${when}`,
}

/**
 * Whether a paired phone approves (ADR-119), under its row: Let it approve; waiting for the phone to finish; its key to
 * confirm, by the print the phone shows too; and, once it approves, Stop approvals. `place` is where its key is kept and
 * `unlock` what each approval asks for, as the window words them: "the Secure Enclave", "Face ID or Touch ID".
 */
const phoneApproval = {
  letApprove: 'Let it approve',
  waiting: (phone: string) => `Open Althar on ${phone} to finish`,
  /** The time left, read out: 4:59 left. */
  left: (time: string) => `${time} left`,
  check: (phone: string) => `Check that ${phone} shows this key`,
  kept: (place: string) => `Kept in ${place}`,
  note: (phone: string, unlock: string) => `Confirming lets ${phone} do anything this window can, asking for ${unlock} each time.`,
  confirm: 'Confirm',
  decline: 'Don’t confirm',
  /** It approves: since Today, 3 Nov. */
  on: (since: string, place: string) => `Approves since ${since}, its key in ${place}`,
  stop: 'Stop approvals',
  stopTitle: (phone: string) => `Stop approvals from ${phone}?`,
  stopNote: (phone: string) => `${phone} stays paired. To approve from it again, let it approve from here and confirm its new key.`,
  cancel: 'Cancel',
}

/** The relay as drawn: the three ends of the wire and what each line says. */
interface RelayWireText {
  relay: string
  linking: string
  displaced: string
  endToEnd: string
  anywhere: string
  wifiOnly: string
  linked: string
  yourPhone: string
  yourWorker: string
  networkOnly: string
}

const relayWire: RelayWireText = {
  relay: 'Althar’s relay',
  linking: 'linking',
  displaced: 'displaced',
  endToEnd: 'end to end',
  anywhere: 'Anywhere',
  wifiOnly: 'On its Wi-Fi only',
  linked: 'Linked',
  yourPhone: 'Your phone',
  yourWorker: 'Your worker',
  networkOnly: 'On its network only',
}

/**
 * Reaching this computer from anywhere: its setting, the band at the head of Computers, and the line at the foot of Pair
 * a phone and Add a worker. `here` is what this computer is called in a sentence (this Mac, this PC), `Here` the same to
 * start one (This Mac).
 */
interface RelayText {
  title: (here: string) => string
  note: string
  noteOn: string
  free: string
  connecting: string
  lapsed: string
  removed: (here: string) => string
  copied: (here: string) => string
  copiedSafe: (here: string) => string
  newKey: string
  missed: (name: string, when: string) => string
  signIn: string
  signInAgain: string
  turnOn: string
  bandTitle: (Here: string) => string
  bandOff: string
  bandOut: string
  bandOn: (Here: string) => string
  bandOnLine: string
  bandStopped: (Here: string) => string
  bandLapsed: string
  bandRemoved: string
  bandCopied: (Here: string) => string
  bandCopiedLine: string
  inYourAccount: string
  offerOut: (here: string) => string
  offerAgain: (here: string) => string
  offerOff: (here: string) => string
  offerCopied: (here: string) => string
  offerOn: string
  workerOut: (here: string) => string
  workerAgain: (here: string) => string
  workerOff: (here: string) => string
  workerOn: (here: string) => string
}

const relay: RelayText = {
  title: (here) => `Reach ${here} from anywhere`,
  note: 'Your phone and other computers reach it away from its Wi-Fi, through Althar’s relay, encrypted end to end.',
  noteOn: 'Your phone and other computers reach it from anywhere, through Althar’s relay. Encrypted end to end.',
  free: 'Comes with your Althar account, free.',
  connecting: 'Connecting to the relay…',
  lapsed: 'Stopped when your sign-in here ran out. Phones on its Wi-Fi still reach it.',
  removed: (here) => `Stopped: ${here} was unlinked from your account. Phones on its Wi-Fi still reach it.`,
  copied: (here) => `Another computer is using ${here}’s relay key, so phones away can’t reach it.`,
  copiedSafe: (here) => `Nobody got in with it: phones still check ${here}’s own key.`,
  newKey: 'Make a new key',
  missed: (name, when) => `${name} couldn’t reach it away from its Wi-Fi, ${when}.`,
  signIn: 'Sign in',
  signInAgain: 'Sign in again',
  turnOn: 'Reach it from anywhere',
  bandTitle: (Here) => `Phones reach ${Here} only on its Wi-Fi`,
  bandOff: 'Reach it from anywhere, free with your account.',
  bandOut: 'Sign in, and they reach it from anywhere, through Althar’s relay. Free.',
  bandOn: (Here) => `${Here} is reachable from anywhere`,
  bandOnLine: 'Through Althar’s relay, encrypted end to end.',
  bandStopped: (Here) => `${Here} is no longer reachable from anywhere`,
  bandLapsed: 'Your sign-in here ran out. Phones on its Wi-Fi still reach it.',
  bandRemoved: 'It was unlinked from your account. Phones on its Wi-Fi still reach it.',
  bandCopied: (Here) => `Phones can’t reach ${Here} from away`,
  bandCopiedLine: 'Another computer is using its relay key. Nobody got in with it.',
  inYourAccount: 'In your account',
  offerOut: (here) => `Sign in, and your phone reaches ${here} away from its Wi-Fi too. Free.`,
  offerAgain: (here) => `Your phone reaches ${here} only on its Wi-Fi until you sign in again.`,
  offerOff: (here) => `Your phone reaches ${here} only on its Wi-Fi.`,
  offerCopied: (here) => `Phones can’t reach ${here} from away: another computer is using its relay key.`,
  offerOn: 'Reachable from anywhere',
  workerOut: (here) => `Sign in, and a worker away from ${here}’s network reaches it through Althar’s relay. Free.`,
  workerAgain: (here) => `A worker away from ${here}’s network reaches it again once you sign in.`,
  workerOff: (here) => `Only a worker on ${here}’s network reaches it.`,
  workerOn: (here) => `A worker away from ${here}’s network reaches it now.`,
}

export const phoneWords = { pairPhone, phoneList, phoneApproval, relayWire, relay }
