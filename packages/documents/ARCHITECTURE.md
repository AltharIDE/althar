# @althar/documents — Architecture

What reads a file for Althar to show: PDF, Word, Excel, PowerPoint, a notebook, a CSV or TSV. The repository's [ARCHITECTURE.md](../../ARCHITECTURE.md) sets the general engineering target; [README.md](README.md) is the guide to using it. What the person sees of it is [Files show as what they are](../../docs/decisions/desktop-app.md#files-show-as-what-they-are).

- **Owner:** Desktop maintainers
- **Consumers:** the kit's viewer (`@althar/ui/files`), which loads it as the first file opens; the desktop app, for where its code is served from and for its build.
- **Dependency direction:** depends on `@althar/contracts` for how a CSV or TSV is read (`@althar/contracts/delimited`), and on the engines. It knows nothing of React, of the kit or of where a file comes from: it is given an address to read.

## How a file opens

```mermaid
flowchart LR
  subgraph window["The window"]
    viewer["The viewer<br/>@althar/ui/files"]
    readers["@althar/documents<br/>openPdf, openWord, …"]
  end
  subgraph worker["A worker for each open file"]
    engine["The engine<br/>PDF.js or BetterOffice"]
  end
  main["The main process<br/>althar-file:// and althar-viewer://"]
  workspace["The workspace<br/>reads the disk, git or a worker's copy"]
  viewer --> readers
  readers -- "the bytes, and what to draw" --> engine
  engine -- "pages, cells, text" --> readers
  readers -- "reads the file" --> main
  engine -- "loads its own code and faces" --> main
  main -- "2 MB at a time" --> workspace
```

## Principles

- **The engines are known only here.** A reader answers in this package's own terms: `Pages` (a PDF, a document, a deck), `Workbook` and its `Grid`, `Notebook`, `OpenTable`. No type or name of PDF.js' or BetterOffice's crosses `index.ts`, so one is swapped in its own folder, and its version is pinned exactly.
- **Each loads as its kind first opens.** The readers are imported when a file opens, and an engine's code, WebAssembly and faces when its own kind does. Starting Althar loads none of it.
- **Nothing is read on the window's thread.** Parsing, laying out and searching a sheet run in a worker of the file's own, which ends as the file closes, with all its memory. The window only paints what it is handed.
- **A file can't reach anyone.** A worker started from a `file:` page's own files escapes the page's Content-Security-Policy; one started from a `blob:` keeps it. So each worker is a blob that imports its code from `althar-viewer:` (`worker/start.ts`), and the window's policy, which allows no outside address, holds for it too. A link is a thing the person presses, and a picture a file names by its address stays unfetched. `apps/desktop/e2e/viewer.spec.ts` opens files that try, beside a server that hears nobody.
- **Faces come with the app.** BetterOffice would fetch them from a CDN: `office/fonts.ts` turns that off before any is asked for. The Latin, Hebrew, Arabic and symbol ones ship, 27 MB of Chinese, Japanese and Korean ones don't: that text is laid out by its widths alone (`office/cjkMetrics.ts`) and painted with the system's.
- **Nothing in a file runs.** PDF.js is never given its scripting, BetterOffice has none and leaves macros where they are, and a notebook's cells are only text with the outputs saved beside them.
- **A limit is what an engine can hold, and says so.** Each reader names its own (`WORD_BYTES`, `WORKBOOK_BYTES`, `SLIDES_BYTES`, `NOTEBOOK_BYTES`, `TABLE_BYTES`), an Office file's parts are measured before an engine has them (`file/officePackage.ts`), and an engine that runs out of memory takes its worker with it and not the window. A PDF is read a piece at a time, as its pages are come to, so its limits are far off: 2 GB, as PDF.js keeps room for the whole length, and 25,000 pages, taller together than a window can scroll (`PDF_BYTES`, `PDF_PAGES`). Both are checked before anything is made for a page.
- **Why a file didn't open is a code** (`FailureCode`, `worker/failure.ts`), which the kit has words for.

## Changing an engine

1. Change its exact version in `package.json`, and run `bun install`.
2. Run the tests. `tests/vite.test.ts` reads the engine's own files: it fails where the new version names a file this package doesn't ship or leaves out.
3. Open `apps/desktop/e2e/viewer.spec.ts` in the app, and a few real files of the kind.
4. Measure what it costs again, as [the research](../../docs/research/showing-files.md) did.

What is adapted from T3 Code and OpenCode says so on its first line, with their licences in `credits/`. A build writes those and every engine's and face's into one file beside its assets (`licences`, `vite.ts`).

## Layout

[structure.js](structure.js) says what each folder holds.
