# @althar/documents

Reads PDF, Word, Excel and PowerPoint files, Jupyter notebooks, and CSV and TSV tables for Althar to show. Only reads: nothing here changes a file or runs what is in one. The viewer that draws them is the kit's, `@althar/ui/files`.

```ts
const { openPdf } = await import('@althar/documents')

const pages = await openPdf({ url }, signal)
const canvas = await pages.paint(0, devicePixelRatio, signal)
pages.close()
```

| Entry | What it is |
| --- | --- |
| `@althar/documents` | What opens each kind, and what an open one answers. Import it lazily: the engine behind a kind loads as the first file of that kind opens |
| `@althar/documents/start` | `serveWorkersAt`: where the app serves the readers' own code from, said once as a window starts |
| `@althar/documents/vite` | The plugins of a build that ships the readers |
| `@althar/documents/testing` | Small files of each kind, made in memory, for a test that opens one |

[ARCHITECTURE.md](ARCHITECTURE.md) says how it is put together, what keeps a file in, and how to change an engine.

## Commands

| Command | What it does |
| --- | --- |
| `bun run check` | Formatting, lint and types |
| `bun run test` | Vitest in Node: each reader on files made for it |
| `bun run test:coverage` | The same, gated at 90% of lines and branches |
