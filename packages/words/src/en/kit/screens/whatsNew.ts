/* WhatsNew’s folder: the page after an update, and its pictures. */

/** Releases: every release, a fold each. */
interface ReleasesText {
  title: string
  kinds: Record<'new' | 'improved' | 'fixed', string>
  /** A release the person hadn't had: new since the one they updated from. */
  newSince: (version: string) => string
  /** The rest, on the site. */
  earlier: (version: string) => string
}

export const releases: ReleasesText = {
  title: 'Every change, and before',
  kinds: { new: 'New', improved: 'Improved', fixed: 'Fixed' },
  newSince: (version) => `New since ${version}`,
  earlier: (version) => `${version} and earlier`,
}

/** WhatsNew: the page after an update. The release notes on it are data, not words. */
interface WhatsNewText {
  /** The jump this update made, for whoever can't see the arrow. */
  jump: (from: string, to: string) => string
  also: (version: string) => string
  better: string
  follow: string
  followLine: string
  follows: Record<'github' | 'discord' | 'x' | 'linkedin', string>
  coming: string
  releases?: Partial<ReleasesText>
}

export const whatsNew: WhatsNewText = {
  jump: (from, to) => `Updated from ${from} to ${to}`,
  also: (version) => `Also in ${version}`,
  better: 'Better everywhere',
  follow: 'Follow what’s next',
  followLine: 'Althar is built in the open. New releases, and what’s coming, as they land.',
  follows: { github: 'Star it on GitHub', discord: 'Join the Discord', x: 'Follow on X', linkedin: 'Follow on LinkedIn' },
  coming: 'See what’s coming next',
}

/** FeatureArt: a feature’s small picture on its tile, drawn in the app’s own type. */
export const featureArt = {
  ask: 'Use Simulator and Safari?',
  thisTurn: 'This turn',
  deny: 'Deny',
  allowOnce: 'Allow once',
  comment: 'Bigger price, less copy',
  /** What a goal was set to, after /goal. */
  goal: 'ship the pricing page',
  /** A development server’s line in a terminal, before its address. */
  readyOn: 'ready on',
  tasks: 'Tasks',
}

/** YourWorkers: 0.10.0’s lead, drawn. */
interface YourWorkersText {
  /** What the picture shows, for whoever can't see it. */
  label: string
  /** The button that stops it moving, and starts it again. */
  pause: string
  play: string
}

export const yourWorkers: YourWorkersText = {
  label:
    // oxlint-disable-next-line althar/mac-only -- a release's drawing of a Mac, shown in the app only for 0.10, and on the website
    'This Mac hands a task to runner-1, a Linux worker of yours, which runs the task’s agent, its setup and its tests, and sends two commits back. Then the view pulls back: dozens of workers on rings round This Mac, each wired to it and at work on a task of its own.',
  pause: 'Pause the animation',
  play: 'Play the animation',
}

/** What is written in YourWorkers’ drawing. All of it made up; the drawing gives each little room. */
export const yourWorkersPicture = {
  /** What some of the workers are doing, shown in capitals. */
  doing: {
    payouts: 'Payout export',
    webhooks: 'Webhook retries',
    search: 'Search index',
    invoices: 'Invoice PDFs',
    darkMode: 'Dark mode',
    rateLimits: 'Rate limits',
    csv: 'CSV import',
    audit: 'Audit log',
  },
  /** What runner-1’s terminal says, besides the commands typed into it. */
  run: {
    task: 'Claude Code · Partial refunds',
    setupDone: 'Setup done in 4.2 s',
    passed: '✓ 23 passed',
    // oxlint-disable-next-line althar/mac-only -- a release's drawing of a Mac, shown in the app only for 0.10, and on the website
    commitsBack: '2 commits back to This Mac',
  },
  /** On the task and its commits as they fly along the wire, in capitals. */
  taskPill: 'PARTIAL REFUNDS',
  commitsPill: '2 COMMITS',
  free: 'Free',
  running: 'Running',
  sentBack: '✓ Sent back',
  /** This computer’s menu bar. */
  menus: ['File', 'Edit', 'View'],
  clock: 'Thu 14:02',
  task: 'Partial refunds',
  asked: 'Refund part of a payment.',
  starting: 'Starting on runner-1',
  on: 'On runner-1',
  finished: '✓ Finished',
  atWork: 'AGENTS AT WORK',
}
