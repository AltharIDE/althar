import { setLocale } from '@althar/words'

/*
 * The ground runs in a canvas's own world, where no locale is set: the main
 * process says which with its script (main/canvases/views.ts). ground.ts
 * imports this first, since the kit's controls read some words as they load.
 */

declare global {
  var __altharLocale: string | undefined
}

if (globalThis.__altharLocale !== undefined) setLocale(globalThis.__altharLocale)
