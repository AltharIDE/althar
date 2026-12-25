import type { WebContents } from 'electron'

/** Fails once a page's process goes, crashed or killed: a script asked of it, and a page waited for, would never answer. */
export const pageGone = (contents: Pick<WebContents, 'once'>): Promise<never> => {
  const gone = new Promise<never>((_, reject) => {
    contents.once('render-process-gone', (_event, { reason }) => reject(new Error(`The page stopped (${reason})`)))
  })
  // Heard only while something waits on it.
  gone.catch(() => {})
  return gone
}
