import { type Words, words } from '@althar/words'

/** What the viewer says, whatever it shows. */
export type FileViewerText = Words['kit']['files']['fileViewer']

export const fileViewerText: FileViewerText = words.kit.files.fileViewer
