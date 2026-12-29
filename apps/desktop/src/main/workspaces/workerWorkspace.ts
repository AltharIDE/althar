import { BrowserWindow, type MessagePortMain, type WebContents } from 'electron'

import { workerPreviews } from '../browser/workerPreview'
import { answer } from '../ipc/ipc'
import { saveWorkerSnapshot } from './workerSnapshot'

/*
 * A worker's run, seen from the window: its preview, opened in a window of
 * its own, and a copy of a task's files saved where the person chooses. Each
 * reaches the worker through the window's workspace: this computer's runtime, or
 * the workspace the window is on, over a connection of its own.
 */

export interface WorkerWorkspaceOptions {
  /** Whether a window's workspace, by its web contents' id, is this computer's. */
  readonly onThisComputer: (id: number) => boolean
  /** A port to the workspace a window is on, by its web contents' id (main.ts). */
  readonly workspacePort: (id: number, signal: AbortSignal) => Promise<MessagePortMain>
  /** A port to this computer's runtime. */
  readonly localPort: () => MessagePortMain
  /** Whether web contents are one of Althar's own windows. */
  readonly mine: (contents: WebContents) => boolean
}

export const workerWorkspace = ({ onThisComputer, workspacePort, localPort, mine }: WorkerWorkspaceOptions) => {
  const workerWorkspacePort = async (window: BrowserWindow, signal: AbortSignal) => {
    const id = window.webContents.id
    if (!onThisComputer(id)) return workspacePort(id, signal)
    return localPort()
  }
  const showWorkerPreview = workerPreviews(workerWorkspacePort)
  const copyWorkerSnapshot = saveWorkerSnapshot(workerWorkspacePort)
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
