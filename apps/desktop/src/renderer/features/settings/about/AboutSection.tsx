import type { IconName } from '@althar/ui/foundations'
import { UpdateReady } from '@althar/ui/chrome'
import { Problem } from '@althar/ui/primitives'
import { AboutHeader, HelpImprove, Storage } from '@althar/ui/setup'

import { type StoragePlace, useServices } from '../../../data/Services'
import { useAppVersion } from '../../../shared/window/appVersion'
import { CHANGELOG, COMMUNITY, WEBSITE } from '../../../shared/window/links'
import { usePreferences } from '../../../shared/window/usePreferences'
import { useUpdate } from '../../../shared/window/useUpdate'
import { shortFolder } from '../../../shared/words/folders'
import { PLACES, useStorage } from '../computer/useStorage'
import s from '../setting/Settings.module.css'
import { text } from '../setting/text'

/*
 * Which Althar this is, at the page's head on a panel of its own: its mark and version, an update once one is ready
 * to install or Check for updates, and along its foot its release's notes, the website, the community and Report a
 * problem (DEV-61), where the app can report. Under it, in this computer's own window, Storage: where Althar keeps its
 * data, a module each place, with its size and the way to free space. Last, Help improve Althar: whether it sends
 * anonymous usage data, and crash reports (DEV-66), a switch each, both off, and staying off here, while DO_NOT_TRACK
 * is set where it started, with the one line on what they send in sight under them.
 */

/** Each place's picture: what it holds. */
const ICONS: Record<StoragePlace, IconName> = { worktrees: 'folder', profile: 'person', logs: 'list' }

export function AboutSection({
  appVersion,
  onFreeUp,
  onWhatsNew,
}: {
  /** The version the workspace says it runs, for a window with no version of its own to say. */
  appVersion: string | undefined
  onFreeUp?: () => void
  onWhatsNew?: () => void
}) {
  const update = useUpdate()
  const { preferences, set, failed } = usePreferences()
  const { client, host } = useServices()
  // This app's, on whichever workspace the window is: a workspace's runtime says its own release.
  const own = useAppVersion()
  const version = client.connection === undefined ? (own ?? appVersion) : own
  const report = host.reportProblem
  const licences = host.licences
  return (
    <>
      <AboutHeader
        {...(version === undefined ? {} : { version })}
        {...(update.ready === null ? {} : { update: <UpdateReady {...update.ready} /> })}
        {...(update.check === undefined ? {} : { onCheck: update.check })}
        checking={update.checking}
        website={WEBSITE}
        notes={CHANGELOG}
        {...(onWhatsNew === undefined ? {} : { onNotes: onWhatsNew })}
        community={COMMUNITY}
        {...(licences === undefined ? {} : { onLicences: () => void licences() })}
        {...(report === undefined ? {} : { onReport: () => report({ kind: 'asked', from: 'settings' }) })}
      />
      {/* This computer's storage, measured by its own runtime: in its own window, where freeing space goes to its task folders. */}
      {onFreeUp !== undefined && <StorageRows onFreeUp={onFreeUp} />}
      <HelpImprove
        usage={preferences.usageData}
        onUsage={(on) => set('usageData', on)}
        crashes={preferences.crashReports}
        onCrashes={(on) => set('crashReports', on)}
        doNotTrack={host.doNotTrack === true}
      />
      {failed && <Problem className={s.failed}>{text.failed}</Problem>}
    </>
  )
}

/** Where this computer's Althar keeps its data, and how much each place takes: from its own runtime. */
function StorageRows({ onFreeUp }: { onFreeUp: () => void }) {
  const storage = useStorage()
  return (
    <Storage
      places={PLACES.map((place) => {
        const path = storage.paths[place] ?? ''
        return {
          id: place,
          title: text.storage[place],
          icon: ICONS[place],
          path,
          shown: shortFolder(path),
          figure: storage.figures[place],
          ...(storage.problems[place] === undefined ? {} : { problem: storage.problems[place] }),
        }
      })}
      onShow={(id) => storage.show(id as StoragePlace)}
      onMeasureAgain={storage.measureAgain}
      freeUp={{ id: 'worktrees', onFreeUp }}
      text={{ show: text.storage.show }}
    />
  )
}
