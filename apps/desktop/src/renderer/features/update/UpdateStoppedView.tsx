import { DataNotMoved } from '@althar/ui/screens'
import { words } from '@althar/words'

import type { Host, StoreFailure } from '../../data/Services'
import { deviceWords } from '../../shared/words/device'
import { releaseOf } from '../../shared/window/links'
import { useHostChrome } from '../../shared/window/useWindowChrome'

/*
 * What the window shows instead of opening when an update couldn't move the
 * store (main says so; nothing else of Althar runs): the kit's page, with
 * this system's file manager to show the copy in, and Report this once the
 * app can send a report (`Host.reportProblem`), with what stopped the update.
 * Where a newer Althar moved the store on, which one to install, from its release.
 */
export function UpdateStoppedView({
  failure,
  host,
}: {
  readonly failure: Exclude<StoreFailure, { readonly stopped: 'held' }>
  readonly host: Host
}) {
  const { reportProblem } = host
  const chrome = useHostChrome(host)
  if (failure.stopped === 'newer') {
    const { version, reason } = failure
    return (
      <DataNotMoved
        stopped="newer"
        backup={null}
        reason={reason}
        version={version}
        onGet={() => void window.open(releaseOf(version), '_blank')}
        {...chrome}
      />
    )
  }
  return (
    <DataNotMoved
      stopped={failure.stopped}
      backup={failure.backup}
      reason={failure.reason}
      onShowBackup={() => void host.showBackup()}
      {...(reportProblem === undefined ? {} : { onReport: () => reportProblem({ kind: 'update', reason: failure.reason }) })}
      {...chrome}
      text={{ show: words.app.settings.updateStopped.show(deviceWords(host.platform).files) }}
    />
  )
}
