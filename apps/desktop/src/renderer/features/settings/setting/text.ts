import { codeWords } from '@althar/contracts'
import { chord, keys, modKey } from '@althar/ui/foundations'
import { type CoAuthorCommit, type ReviewSealSample } from '@althar/ui/setup'
import { words } from '@althar/words'

import { device, platform } from '../../../shared/words/device'

/* What Althar's settings say, in the quick settings from the window's bar and on the Settings tab. */

const w = words.app.settings.setting

export const text = {
  ...w,
  /** Under Phones, in a window that may not pair one with its workspace (one paired over the network): where it's done, as the workspace says. */
  phonesElsewhere: codeWords({ _tag: 'Forbidden', why: 'admin' }),
  kbd: modKey(','),
  allKbd: chord(keys.mod, keys.shift, ','),
  /* About › Storage (DEV-147). */
  storage: {
    profile: w.storage.profile,
    logs: w.storage.logs,
    worktrees: w.storage.worktrees,
    show: platform === 'darwin' ? w.storage.showFinder : platform === 'win32' ? w.storage.showExplorer : w.storage.showFiles,
  },
  awakeTitle: w.awakeTitle(device.this),
  sendMidTurnNote: w.sendMidTurnNote(modKey('Enter')),
  /** A commit to show the co-author line on, as GitHub would. */
  commit: { ...w.commit, sha: '4e1c07a' } satisfies CoAuthorCommit,
  /** The pull request that commit went up in, to show the seal on, as GitHub would. */
  pullRequest: {
    ...w.pullRequest,
    number: '#212',
    facts: { model: 'GPT-6.1 Sol', sha: '4e1c07a', passes: 2, date: '2026-10-31' },
  } satisfies ReviewSealSample,
  /* Notifications. */
  badge: w.badge(device.count),
  /* Appearance. */
  themeSystem: w.themeSystem(device.the),
  accentSystem: w.accentSystem(device.the),
  accentNone: w.accentNone(device.the),
  accentIllegible: w.accentIllegible(device.the),
}
