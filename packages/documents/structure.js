/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'packages/documents/src',
  file: 'packages/documents/structure.js',
  entries: [
    { path: 'index.ts', purpose: "The package's main entry: what opens a file of each kind, and what an open one answers" },
    { path: 'vite.ts', purpose: "What an app's build needs to ship the engines: their files by name, and none that never load" },
  ],
  folders: [
    {
      path: 'worker',
      purpose: 'A worker for each open file: how it is started, the calls between it and the window, and how reading a file fails',
    },
    { path: 'file', purpose: "A file's bytes: read whole or a piece at a time, and what is checked before an engine has them" },
    {
      path: 'pages',
      purpose: 'A document as pages: what every one answers, its text to select and search, and a worker that serves them',
    },
    { path: 'office', purpose: "What the Office engines share: the faces they draw with, their pictures, and a document's links" },
    { path: 'pdf', purpose: 'PDF, by PDF.js' },
    { path: 'word', purpose: 'Word, by BetterOffice' },
    { path: 'slides', purpose: 'PowerPoint, by BetterOffice' },
    { path: 'sheet', purpose: 'Excel, by BetterOffice: its cells as frames, and what the window paints around them' },
    { path: 'notebook', purpose: "A Jupyter notebook's cells and the outputs saved in it" },
    { path: 'table', purpose: 'A CSV or TSV as rows' },
    { path: 'testing', purpose: 'Small files of each kind, for the tests that open one, here and in the app' },
  ],
}
