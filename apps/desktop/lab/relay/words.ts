import { device } from '@althar/ui/device'

import { ELSEWHERE, HERE, PHONE, TRIED_AT } from './relay'

/* What the relay's pieces say, in every direction: on the Mac, then on the phone. */
export const words = {
  title: `Reach ${device.this} from anywhere`,
  /** What it does: said under the switch, on or off; the switch says which. */
  note: 'Your phone and other computers reach it away from its Wi-Fi, through Althar’s relay, encrypted end to end.',
  connecting: 'Connecting to the relay…',
  /** Signed out: one line, and Sign in. */
  free: 'Free with an Althar account.',
  signIn: 'Sign in',
  signInAgain: 'Sign in again',
  lapsed: `Stopped when your sign-in here ran out. Phones on its Wi-Fi still reach it.`,
  removed: `Stopped: ${device.this} was unlinked from your account, from ${ELSEWHERE.from} ${ELSEWHERE.at}. Phones on its Wi-Fi still reach it.`,
  copied: `Another computer is using ${device.this}’s relay key, so phones away can’t reach it.`,
  copiedSafe: `Nobody got in with it: phones still check ${device.this}’s own key.`,
  newKey: 'Make a new key',
  tried: `${PHONE.name} couldn’t reach it away from its Wi-Fi, ${TRIED_AT}.`,

  /* The card on your account, and the band at the head of Computers. */
  cardFree: 'Comes with your Althar account, free.',
  cardOn: 'Your phone and other computers reach it from anywhere, through Althar’s relay. Encrypted end to end.',
  bandTitle: `Phones reach ${device.This} only on its Wi-Fi`,
  bandOff: 'Reach it from anywhere, free with your account.',
  bandOut: 'Sign in, and they reach it from anywhere, through Althar’s relay. Free.',
  bandOnTitle: `${device.This} is reachable from anywhere`,
  bandOnLine: 'Through Althar’s relay, encrypted end to end.',
  inYourAccount: 'In your account',
  turnOnInAccount: 'Turn on in your account',
  bandCopiedTitle: `Phones can’t reach ${device.This} from away`,
  bandCopiedLine: 'Another computer is using its relay key. Nobody got in with it.',
  bandStoppedTitle: `${device.This} is no longer reachable from anywhere`,
  bandLapsed: 'Your sign-in here ran out. Phones on its Wi-Fi still reach it.',
  bandRemoved: `It was unlinked from your account, from ${ELSEWHERE.from} ${ELSEWHERE.at}. Phones on its Wi-Fi still reach it.`,

  /* The sign-in, as the account's: the app shows a code, the browser confirms it. */
  finish: 'Finish in your browser',
  finishLine: 'Sign in there, and check that the page shows this code.',
  waiting: 'Waiting for your browser',
  openAgain: 'Open the page again',
  cancel: 'Cancel',
  copy: 'Copy the code',
  ranOut: 'That code ran out. Codes work for 10 minutes.',
  newCode: 'Get a new code',

  /* The account's page and card, as the account lab has them. */
  yourAccount: 'Your account',
  offerTitle: 'Sign in to Althar',
  offerLine: `Or make an account, in your browser. Your projects stay on ${device.this} either way.`,
  offerShort: 'Or make an account',
  signedOutCard: 'Signed out',
  why: {
    lapsed: 'Your sign-in here ran out',
    removed: `${device.This} was unlinked from your account`,
  },
  outLine: {
    lapsed: 'Your projects here still work.',
    removed: `From ${ELSEWHERE.from}, ${ELSEWHERE.at}. Your projects here still work.`,
  },
  barWhy: {
    lapsed: 'Your Althar sign-in ran out',
    removed: `${device.This} was unlinked from your Althar account`,
  },
  barShort: 'Signed out of Althar',
  computers: 'Your computers',
  online: 'Online',
  seen: (when: string) => `Last seen ${when}`,
  reachable: 'Reachable from anywhere',
  ownNetwork: 'Only on its own network',
  signOut: 'Sign out',

  /* Pairing a phone: where phones reach it, and the one line that offers more. */
  pairTitle: `Pair a phone with ${device.This}`,
  reachHere: `Phones on the same Wi-Fi as ${device.this} reach it, at ${HERE.address.replace(/:\d+$/, '')}.`,
  reachAnywhere: `Phones reach it on the same Wi-Fi as ${device.this}, and from anywhere through Althar’s relay.`,
  pairOut: `Sign in, and your phone reaches ${device.this} away from its Wi-Fi too. Free.`,
  pairOff: `Your phone reaches ${device.this} only on its Wi-Fi.`,
  pairTurnOn: 'Reach it from anywhere',
  pairOn: 'Reachable from anywhere',
  pairAgain: `Your phone reaches ${device.this} only on its Wi-Fi until you sign in again.`,
  pairCopied: `Phones can’t reach ${device.this} from away: another computer is using its relay key.`,
  phones: 'Phones',
  pairPhone: 'Pair a phone…',
  phonePaired: (tried: boolean, reached: boolean) =>
    `${PHONE.paired}${tried ? ` · couldn’t reach it from away ${TRIED_AT}` : reached ? ' · reached it from away just now' : ''}`,
}

/* The offer at the foot of each dialog that joins something to this Mac, or a home to it. */
export const offerWords = {
  phone: {
    out: words.pairOut,
    again: words.pairAgain,
    off: words.pairOff,
    on: `Your phone reaches ${device.this} from anywhere now.`,
  },
  worker: {
    out: `Sign in, and a worker on another network reaches ${device.this} through Althar’s relay. Free.`,
    again: `A worker on another network reaches ${device.this} again once you sign in.`,
    off: `Only a worker on ${device.this}’s network reaches it.`,
    on: `A worker on another network reaches ${device.this} now.`,
  },
  home: {
    out: 'Sign in, and this home can be reached from anywhere, not only on its own network. Free.',
    again: 'Sign in again, and this home can be reached from anywhere.',
    off: 'Reach this home from anywhere, through Althar’s relay',
    on: 'Reach this home from anywhere, through Althar’s relay',
  },
}

/* On the phone, in its own words (althar-mobile's HomeRow, its header's strip and its Why sheet). */
export const phoneWords = {
  live: 'Live',
  connecting: 'Connecting…',
  cant: 'Can’t be reached right now',
  strip: `${HERE.name} can’t be reached right now`,
  why: 'Why',
  homes: 'Homes',
  viaRelay: 'Through Althar’s relay',
  pairAnother: 'Pair another home',
  settings: 'Settings',
  needsYou: 'Needs you',
  /** Away, with no relay names: the Mac has never had the relay on since this phone paired. */
  onlyHome: {
    title: `Can’t reach ${HERE.name} from here`,
    body: `It’s reachable only on its own Wi-Fi. Turn on Reach this computer from anywhere in Althar on ${HERE.name}, and this phone reaches it wherever you are.`,
  },
  /** Away, with relay names, and nothing answered through them: it reads no reason into that. */
  notNow: {
    title: `${HERE.name} can’t be reached right now`,
    body: `It may be asleep or offline, or its relay is off. On its Wi-Fi, this phone reaches it directly.`,
  },
  carriesOn: `Work already running on ${HERE.name} carries on. What you see is as of 08:12, and what you write stays here until it’s back.`,
  tryNow: 'Try now',
  relayed: {
    title: `Connected to ${HERE.name} through Althar’s relay`,
    body: `Away from its Wi-Fi, the relay passes the connection on. It’s encrypted end to end, to the key this phone paired with: the relay can’t read it.`,
  },
  direct: {
    title: `Connected to ${HERE.name}`,
    body: `On its Wi-Fi, directly.`,
  },
  done: 'Done',
}
