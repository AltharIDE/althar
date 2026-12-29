# Showing PDFs, Office files, media and notebooks

16 December 2026. What each library that shows a file adds to Althar, and what opening one costs, measured before the viewer was built on them and again once it was. All of it on one Apple silicon Mac that other agents were using too, so a time is a good guess rather than a floor. The files are real ones from public places: a tax form, a 756-page manual, conference decks, statistics workbooks, reports.

## What was chosen

| Kind | Read by | Licence |
| --- | --- | --- |
| PDF | PDF.js 6.5.438 | Apache-2.0 |
| Word, Excel, PowerPoint | BetterOffice 0.6.1, its faces 0.5.0 | Apache-2.0; the faces OFL-1.1 |
| HEIC | macOS' own converter, `sips` | none added: the libraries for it are LGPL-3.0 |
| AVIF, SVG, film, sound | Chromium | none added |
| Notebook, CSV, TSV | Althar's own code | none added |

## Size

What each adds to the window's files, as installed and as compressed for a download:

| | Installed | Compressed |
| --- | ---: | ---: |
| PDF | 4.6 MB | 2.3 MB |
| Word | 23.2 MB | 8.4 MB |
| Excel | 6.7 MB | 2.6 MB |
| PowerPoint | 6.9 MB | 2.7 MB |
| Faces and what they share | about 6.5 MB | about 5.4 MB |

The finished build, against `main` the same day: the window's files go from 19.4 MB to 65.9 MB installed (**+46.5 MB**) and from 6.6 MB to 27.9 MB compressed (**+21.3 MB**). On an app of about 560 MB and a download of about 214 MB, that is 8% and 10%.

Left out on purpose: BetterOffice's builds for editing and for reading without layout, and 27 MB of Chinese, Japanese and Korean faces, for which the system's stand in.

## Starting Althar

Nothing of the viewer loads before a file opens. The window's main script grows by 18 KB, of 4.1 MB. Twelve starts of each build, in turns: the first screen was drawn after a median of about 1.36 s on `main` and 1.34 s with the viewer, with single starts between 1.0 and 2.7 s on both.

## Opening a file

Each engine alone, in a window of its own: until the first page shows, and the memory above what the window held before.

| File | First page | Memory |
| --- | ---: | ---: |
| PDF, 6 pages | 0.08 s | +32 to 50 MB |
| PDF, 756 pages, 22 MB | 0.03 to 0.08 s | +32 to 50 MB |
| Word, 8 pages | 0.45 s | +0.25 GB |
| Word, 68 pages | 0.87 s | |
| Word, 335 pages, 8 MB | 3.2 s | +0.65 GB |
| Word, 783 pages, 9 MB | 10.8 s, whole after 17 s | about +1.5 GB |
| Excel, 700 rows | 0.13 s | |
| Excel, 541,910 rows, 24 MB | 12.6 s | +1.2 GB |
| PowerPoint, 25 slides | 0.26 s | |
| PowerPoint, 34 slides, 28 MB | 0.78 s | +0.38 GB |

In the finished app, from the press on View, with the panel opening and the file read from the workspace. Twice each, the engine's first load in the first:

| File | First | Again | Memory while open, first and again |
| --- | ---: | ---: | ---: |
| PDF, 6 pages | 0.50 s | 0.13 s | +75, +54 MB |
| PDF, 756 pages | 0.18 s | 0.18 s | +64, +19 MB |
| Word, 8 pages | 0.54 s | 0.53 s | +132, +176 MB |
| Word, 68 pages | 1.18 s | 1.08 s | +302, +194 MB |
| Excel, 700 rows | 0.43 s | 0.12 s | not told apart from the window's own, +48 MB |
| PowerPoint, 25 slides | 0.29 s | 0.31 s | +216, +54 MB |

A file's memory goes with its worker as it closes; what the window held two seconds after ranged from 157 MB less to 99 MB more than before, as its own garbage was collected or not, and didn't climb from one opening to the next. The two largest Word and Excel files weren't timed again in the finished app.

A large file holds only itself up: it is read, parsed and laid out in a worker, the panel says how far its reading is, and no task in the window ran over 50 ms as the samples opened.

## Where one draws wrongly

BetterOffice places a group turned by 90° inside another group wrongly: one real deck shows colour swatches at a slide's edge that PowerPoint keeps off it. The other samples looked right. They weren't laid beside what Word, Excel and PowerPoint draw, and a face a file names that Althar doesn't ship is drawn with the closest one it has.
