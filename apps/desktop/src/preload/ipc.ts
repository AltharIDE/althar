import { ipcRenderer, type IpcRendererEvent } from 'electron'

import type { AnswerOf, Asks, CarriedBy, Reads, Says, Tells } from '../channels/channels'

/*
 * The preload's end of the channels to the main process (../channels/channels.ts):
 * the only place it asks, says or hears on one, each by its name there and
 * with what it carries.
 */

/** Asks the main process on `channel`, for its answer. */
export const ask = <C extends keyof Asks>(channel: C, ...args: CarriedBy<Asks[C]>): Promise<Awaited<AnswerOf<Asks[C]>>> =>
  ipcRenderer.invoke(channel, ...args)

/** Reads what the main process holds on `channel`, at once, as the page loads: unchecked, as main answered it. */
export const askNow = <C extends keyof Reads>(channel: C, ...args: CarriedBy<Reads[C]>): unknown => ipcRenderer.sendSync(channel, ...args)

/** Tells the main process on `channel`, which answers nothing. */
export const say = <C extends keyof Says>(channel: C, ...args: CarriedBy<Says[C]>): void => ipcRenderer.send(channel, ...args)

/** Hears what the main process tells on `channel`. */
export const hear = <C extends keyof Tells>(channel: C, listener: (event: IpcRendererEvent, ...args: CarriedBy<Tells[C]>) => void) => {
  ipcRenderer.on(channel, listener as (event: IpcRendererEvent, ...args: Array<unknown>) => void)
}
