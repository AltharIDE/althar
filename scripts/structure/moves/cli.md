# @althar/cli after the move

The command line in four folders: the terminal it writes to, its own task on a runtime it starts, attaching to a home, and workers. `src/` keeps its entry, `main.ts`. Tests mirror the folders; `cli.test.ts`, which runs the whole command, stays at the root of `tests/`.

## Folders

| Folder | What it holds |
| --- | --- |
| `src/terminal/` | The terminal: what a typed line asks for (`input.ts`), the thread as output (`printer.ts`), writing with backpressure (`terminalWrite.ts`), and where the runtime's log lines go (`logs.ts`) |
| `src/local/` | The command line's own task, on a runtime this process starts (`local.ts`): which folder, task and agent it is given (`options.ts`), and following the thread (`following.ts`) |
| `src/attachment/` | Attaching to a running home: its commands, each durable and safe to retry (`attachment.ts`), its options (`attachmentOptions.ts`), its input a line at a time (`attachmentInput.ts`), and its printer (`attachmentPrinter.ts`) |
| `src/workers/` | Workers from the command line (`workers.ts`), and a folder copied to one (`workerCopy.ts`) |

`local` and `attachment` read `terminal`; `workers` reads `attachment` and `local`'s options; nothing reads back up.

## Renames

None.

## Judgment calls

- `input.ts` is the terminal's, not the local task's: attaching reads typed lines with it too.
- `options.ts` (the folder, the task, the agent, the profile) is the local task's, though `main.ts` and `workers.ts` read it: they read it for what the local task starts.
- `attachmentProcess.test.ts` runs attaching as a process and mirrors `attachment/`; `following.test.ts` mirrors `local/`; `logs.test.ts` mirrors `terminal/`.

## Checks

Every file placed once, no two at one place, no folder over 20, names as the rule says, tests in folders `src/` has, no cycle between folders.

## Paths named elsewhere

- `vite.config.ts` builds `src/main.ts` and takes `tests/**/*.test.ts`: unchanged.
- `packages/testing/durations.json` keys the tests by their paths.
