import { BrowserWindow, type MessagePortMain, type WebContents } from 'electron'

import { workerPreviews } from './browser/workerPreview'
import { answer } from './ipc'
import { saveWorkerSnapshot } from './workerSnapshot'

/*
 * A worker's run, seen from the window: its preview, opened in a window of
 * its own, and a copy of a task's files saved where the person chooses. Each
 * reaches the worker through the window's home: this computer's runtime, or
 * the home the window is on, over a connection of its own.
 */

export interface WorkerHomeOptions {
  /** Whether a window's home, by its web contents' id, is this computer's. */
  readonly onThisComputer: (id: number) => boolean
  /** A port to the home a window is on, by its web contents' id (homes/main.ts). */
  readonly homePort: (id: number, signal: AbortSignal) => Promise<MessagePortMain>
  /** A port to this computer's runtime. */
  readonly localPort: () => MessagePortMain
  /** Whether web contents are one of Althar's own windows. */
  readonly mine: (contents: WebContents) => boolean
}

export const workerHome = ({ onThisComputer, homePort, localPort, mine }: WorkerHomeOptions) => {
  const workerHomePort = async (window: BrowserWindow, signal: AbortSignal) => {
    const id = window.webContents.id
    if (!onThisComputer(id)) return homePort(id, signal)
    return localPort()
  }
  const showWorkerPreview = workerPreviews(workerHomePort)
  const copyWorkerSnapshot = saveWorkerSnapshot(workerHomePort)
  answer('althar:save-worker-snapshot', async (event, value: unknown) => {
    if (!mine(event.sender)) throw new Error('Select the task from the Althar window.')
    const window = BrowserWindow.fromWebContents(event.sender)
    if (window === null) return
    await copyWorkerSnapshot(window, value)
  })
  return {
    /** Opens the worker's preview a window's link asks for; whether it was one. */
    preview: showWorkerPreview,
  }
}
