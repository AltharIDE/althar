import type { ReadImage } from '../items/images'
import { keptInIndexedDb } from './keptInIndexedDb'

/*
 * Unsent page crops belong to the window's profile, alongside its draft
 * facts. Each capture has its own key so replacing or removing one never
 * changes a crop another comment is waiting to send.
 */
type StoredCrop = Omit<ReadImage, 'src'>

const crops = keptInIndexedDb<StoredCrop>('althar.draft-crops', 'crops')

export const draftCrop = {
  read: async (id: string): Promise<ReadImage | null> => {
    const crop = await crops.get(id)
    return crop === undefined ? null : { ...crop, src: `data:${crop.mediaType};base64,${crop.data}` }
  },
  write: (id: string, { src: _src, ...crop }: ReadImage) => crops.put(id, crop),
  remove: (id: string) => crops.remove(id),
}
