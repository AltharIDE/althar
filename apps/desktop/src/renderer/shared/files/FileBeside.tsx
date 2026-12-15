import { FilePanel } from '@althar/ui/files'
import type { ShownFile } from '@althar/ui/thread'

import { useOwnApp } from './ownApp'
import { viewedFile } from './shown'

/** A file open beside a thread as what it is: one its agent handed back, or one sent with a message. */
export function FileBeside({
  threadId,
  file,
  version,
  away,
  onClose,
}: {
  threadId: string
  file: ShownFile
  /** What it was last changed by in the thread: a new one reads it again, in the place of what shows. */
  version: string
  /** The thread's files are on a worker, so its own app here can't open it. */
  away: boolean
  onClose: () => void
}) {
  const openIn = useOwnApp(threadId, away)
  const path = file.source ?? file.path
  const sent = file.sent === true
  return (
    <FilePanel
      path={file.path}
      file={viewedFile({
        threadId,
        path,
        name: file.path.split('/').pop() ?? file.path,
        ...(sent ? { side: 'sent' as const } : { version }),
      })}
      onClose={onClose}
      // A message's file is Althar's copy of it: its own app would open a file the person doesn't keep.
      {...(openIn === undefined || sent ? {} : { onOpen: () => openIn(path) })}
    />
  )
}
