import type { Mark } from '@althar/ui/composer'

import { keptInIndexedDb } from './keptInIndexedDb'

/*
 * The images waiting in a thread's draft, kept in the window's own IndexedDB
 * as page crops are (`draftCrops.ts`), so a draft and what was drawn on its
 * images come back after a restart: each image as it was added, with its
 * bytes, and its marks as data. The marks aren't in the pixels until the
 * message is sent, so marking up again stays editable. Sending, or taking the
 * last image off, forgets them.
 */

/** An image as it waits, as it is kept: what its thumbnail and its message are made from. */
export interface KeptImage {
  readonly name: string
  readonly mediaType: string
  /** Its bytes in base64, as it was added: without its marks. */
  readonly data: string
  readonly digest: string
  readonly bytes: number
  readonly width: number | null
  readonly height: number | null
  readonly marks: ReadonlyArray<Mark>
}

const images = keptInIndexedDb<ReadonlyArray<KeptImage>>('althar.draft-images', 'images')

export const draftImages = {
  read: async (key: string): Promise<ReadonlyArray<KeptImage>> => (await images.get(key)) ?? [],
  /** Keeps a thread's images in place of any kept before; none forgets them. */
  write: (key: string, kept: ReadonlyArray<KeptImage>) => (kept.length === 0 ? images.remove(key) : images.put(key, kept)),
}
