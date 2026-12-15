/* What a file is shown as, by its name: the one place that says which files Althar shows, wherever one opens. */

export type FileFormat = 'pdf' | 'word' | 'sheet' | 'slides' | 'notebook' | 'table' | 'picture' | 'photo' | 'video' | 'audio'

const FORMATS: Readonly<Record<string, FileFormat>> = {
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
}

/** What a file shows as, or null where Althar doesn't show it: it opens in an app of its own. */
export const formatOf = (path: string): FileFormat | null => {
  const extension = /\.([a-z0-9]+)$/i.exec(path)?.[1]?.toLowerCase()
  return extension === undefined ? null : (FORMATS[extension] ?? null)
}

/** A file's own name, without the folders it is in. */
export const nameOf = (path: string) => path.split('/').pop() ?? path
