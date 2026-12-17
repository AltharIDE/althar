import { ipcMain, type IpcMainEvent, type IpcMainInvokeEvent, type MessagePortMain, type WebContents } from 'electron'

import type { AnswerOf, Asks, CarriedBy, Reads, Says, Tells, Unchecked } from '../../channels/channels'
import { localServicesUnavailable } from './policy'

/*
 * The main process's end of the channels to the window (../../channels/channels.ts): the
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

/**
 * Answers what a window asks on `channel` only where its home is this computer's, as `onThisComputer` says of its web
 * contents' id; a window on another workspace is told this computer's files, previews and credentials aren't its (policy.ts).
 */
export const answerLocal = <C extends keyof Asks>(onThisComputer: (id: number) => boolean, channel: C, handler: Answering<C>) =>
  answer(channel, (event, ...args) => {
    if (!onThisComputer(event.sender.id)) throw new Error(localServicesUnavailable())
    return handler(event, ...args)
  })

/** Answers what a window's preload reads at once on `channel`, from what main holds: it never waits. */
export const answerNow = <C extends keyof Reads>(
  channel: C,
  handler: (event: IpcMainEvent, ...args: Unchecked<Reads[C]>) => AnswerOf<Reads[C]>,
) => {
  ipcMain.on(channel, (event, ...args: Array<unknown>) => {
    event.returnValue = (handler as (event: IpcMainEvent, ...args: Array<unknown>) => unknown)(event, ...args)
  })
}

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
