/* What a file is shown as, by its name: the one place that says which files Althar shows, wherever one opens. */

export type FileFormat = 'pdf' | 'word' | 'sheet' | 'slides' | 'notebook' | 'table' | 'picture' | 'photo' | 'video' | 'audio'

const FORMATS: ReadonlyMap<string, FileFormat> = new Map(
  Object.entries({
    pdf: 'pdf',
    docx: 'word',
    xlsx: 'sheet',
    pptx: 'slides',
    ipynb: 'notebook',
    csv: 'table',
    tsv: 'table',
    png: 'picture',
    jpg: 'picture',
    jpeg: 'picture',
    gif: 'picture',
    webp: 'picture',
    svg: 'picture',
    avif: 'picture',
    bmp: 'picture',
    ico: 'picture',
    // A phone's photo, which no browser draws: shown where the system can make a JPEG of it.
    heic: 'photo',
    heif: 'photo',
    mp4: 'video',
    m4v: 'video',
    mov: 'video',
    webm: 'video',
    mp3: 'audio',
    wav: 'audio',
    m4a: 'audio',
    ogg: 'audio',
    flac: 'audio',
  } satisfies Record<string, FileFormat>),
)

/** What a file shows as, or null where Althar doesn't show it: it opens in an app of its own. */
export const formatOf = (path: string): FileFormat | null => {
  const extension = /\.([a-z0-9]+)$/i.exec(path)?.[1]?.toLowerCase()
  return extension === undefined ? null : (FORMATS.get(extension) ?? null)
}

/** The formats kept as text, which a diff reads too: an SVG, a CSV or TSV, a notebook. */
const WRITTEN = /\.(svg|csv|tsv|ipynb)$/i

/** Whether a file that is text shows as something else first: a drawing, a table, a notebook. */
export const isWrittenFormat = (path: string) => WRITTEN.test(path)

/**
 * Whether a file shows only as what it is, never as its text: a PDF or a photo, which git may take for text all the same.
 */
export const isShownFormat = (path: string) => formatOf(path) !== null && !isWrittenFormat(path)

/** A file's own name, without the folders it is in. */
export const nameOf = (path: string) => path.split('/').pop() ?? path
