/*
 * Files shown where the person is, @althar/ui/files: one viewer for PDF, Word, Excel, PowerPoint, notebooks, tables,
 * pictures, films and sounds. An entry of its own, as what reads them ships in the window alone.
 */

export * from './FileViewer/FileViewer'
export * from './FilePanel/FilePanel'
export * from '../lib/files/formats'
export { type FileViewerText, fileViewerText } from './text'
export type { Readers, Trouble, ViewedSource } from './readers'
