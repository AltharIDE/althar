import { ipcMain, type IpcMainEvent, type IpcMainInvokeEvent, type MessagePortMain, type WebContents } from 'electron'

import type { AnswerOf, Asks, CarriedBy, Says, Tells, Unchecked } from '../channels'

/*
 * The main process's end of the channels to the window (../channels.ts): the
 * only place it answers, hears or tells on one, each by its name there. A
 * handler answers what its channel says, and gets what the window sent as it
 * came, unchecked, to read for itself.
 */

/** What answers a channel the window asks on. */
export type Answering<C extends keyof Asks> = (
  event: IpcMainInvokeEvent,
  ...args: Unchecked<Asks[C]>
) => AnswerOf<Asks[C]> | Promise<AnswerOf<Asks[C]>>

/** Answers what a window asks on `channel`. */
export const answer = <C extends keyof Asks>(channel: C, handler: Answering<C>) =>
  ipcMain.handle(channel, handler as (event: IpcMainInvokeEvent, ...args: Array<unknown>) => unknown)

/** Hears what a window says on `channel`. */
export const hear = <C extends keyof Says>(channel: C, listener: (event: IpcMainEvent, ...args: Unchecked<Says[C]>) => void) => {
  ipcMain.on(channel, listener as (event: IpcMainEvent, ...args: Array<unknown>) => void)
}

/** Hears the next thing a window says on `channel`, once. */
export const hearOnce = <C extends keyof Says>(channel: C, listener: (event: IpcMainEvent, ...args: Unchecked<Says[C]>) => void) => {
  ipcMain.once(channel, listener as (event: IpcMainEvent, ...args: Array<unknown>) => void)
}

/** Stops hearing `channel`, whoever listened. */
export const stopHearing = (channel: keyof Says) => {
  ipcMain.removeAllListeners(channel)
}

/** Tells a window's page on `channel`. */
export const tell = <C extends keyof Tells>(contents: WebContents, channel: C, ...args: CarriedBy<Tells[C]>) =>
  contents.send(channel, ...args)

/** Hands a window's page its port, to the runtime or to its home. */
export const handPort = (contents: WebContents, port: MessagePortMain) => contents.postMessage('althar:port', null, [port])
