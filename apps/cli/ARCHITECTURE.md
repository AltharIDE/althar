# @althar/cli — Architecture

A thin in-process or attached client over the shared runtime API. The repository's [ARCHITECTURE.md](../../ARCHITECTURE.md) sets the general engineering target.

- **Owner:** Repository maintainers
- **Dependency direction:** depends on `@althar/contracts` and its API, on `@althar/runtime` only for its Host port (`@althar/runtime/host`), where a profile keeps things (`locations`, `workerHome`), the app's log file (`logFile`) and the name of its log line for a client's call that failed (`CALL_FAILED`, from its main entry), on `@althar/provider-adapters` for the agents' sign-in checks, and on the two bundled agent adapters, which it ships. It reaches no service inside the runtime.

## What it holds

`src/` holds its entry, `main.ts`, and its code in four folders ([structure.js](structure.js) names them): the terminal it writes to (`terminal/`), its own task on a runtime it starts (`local/`), attaching to a home (`attachment/`), and workers (`workers/`). `local` and `attachment` read `terminal`, and `local` `attachment`'s types; `workers` reads `attachment` and `local`'s options.

| Module | What it does |
| --- | --- |
| `main.ts` | Wires them to the terminal |
| `terminal/input.ts` | What a typed line asks for |
| `terminal/printer.ts` | What happens on the thread, as terminal output, from what the API sends: the thread read again after each change, and what the watch hears as it streams |
| `terminal/terminalWrite.ts` | Writing to the terminal with backpressure |
| `terminal/logs.ts` | Where the runtime's log lines go: the terminal, but for a failed call's, and the CLI's log in the profile, its warnings and errors |
| `local/local.ts` | The task on a runtime this process starts through the Host port, as a client of the API over a port with the person's word, as the window is: opens the folder by the grant the host gives, starts the task and its agent, and turns each line into a call |
| `local/options.ts` | Reads the command line, and where the profile and worktrees live by default |
| `local/following.ts` | Follows the thread: what the watch hears and the thread read again after each change, told to the printer in the order they came; a watch that breaks watched again from its last change |
| `attachment/` | Attaching to a running home: its commands, each durable and safe to retry (`attachment.ts`), its options (`attachmentOptions.ts`), its input a line at a time (`attachmentInput.ts`) and its printer (`attachmentPrinter.ts`) |
| `workers/` | Workers from the command line (`workers.ts`), and a folder copied to one (`workerCopy.ts`) |

## Principles

- **Decisions live in the runtime.** The CLI turns lines into calls of the API and what it hears into text; it keeps no state of its own beyond the permission waiting for an answer and what it has said.
- **A client like any other.** Local or attached, it calls the API the window calls. Locally it starts the runtime itself (`startHost`), serves the API to itself over a `MessageChannel` with the window's role, and opens the folder by the grant the host gives it, so it can answer permissions as the window does; attached, it has the socket's role, which can't.
- **What happens is said in the order it came.** What the watch hears, each change to the thread and the CLI's own lines (an answer given here, a failed call, help) go through one queue (`local/following.ts`): a change is printed as the thread reads again in its place, however long that read takes, so a tool call's line never lands inside the message after it, and a new message, or a line of the CLI's, starts a line of its own. A turn's end goes before the first item after its last, and waits until the thread says how the turn went: the runtime keeps the end a moment before its notice of a failure, or of the person's stop, so the end is held until such a notice or a later turn's first item comes, or, at most, a second, read again a second on where that read fails, and said as the session ends however it ends, Ctrl-C too. What streams has the thread read first where it comes after a held end, or is the first of a message or thought no read has had: the watch hears what streams before the change that ended the turn before it, so that turn's end is said first. Where that read fails, or reads are failing, what was heard waits, with all after it, for a change or a second on to read again, not a read for each piece, and is written once one goes through, or after 5 seconds. An answer given here is said as it goes, before the change it brings, and taken back, with a line, where the runtime refuses it. A watch that breaks, or ends, is watched again from the last change it heard, as the window's client does, after a pause that doubles from a second to 30 while it keeps breaking. It is back once it hears a change, or stays up 30 seconds, not on the drafts a watch replays as it starts; the person is told once that it stopped, and once it is back.
- **Pure modules, tested; one entry point, not.** `options`, `input`, `printer`, `following` and `logs` are tested on their own, and `local` against a runtime with the scripted fake agent. `main.ts` only wires them to the terminal and is left out of coverage.
- **Built into one file.** Node can't run the workspace's TypeScript as it is, and Bun lacks `node:sqlite`, so Vite+ builds `dist/althar.js` with everything but Node's own modules inlined. The agent adapters stay as packages, since they run as processes of their own.

## Acting as the window does

The local CLI is a client like the window and makes the window's calls, so it does what the window does where the runtime's handlers do more than its services did when the CLI called them itself. Each is deliberate, and none is wrong for a terminal:

- `/model` picks the model for the lead's next turn (`SetModel`, the runtime's `chooseLead`): set once the turn running is over, as an agent takes one request at a time, with what it wouldn't take said as a notice in the thread. It was set at once, and the model it was on already refused (`ModelUnchanged`); now that says nothing.
- `/stop` (`StopSession`) also pauses the thread's goal, and hands a conflict or checks its lead was seeing to over to the person (`leadStopped`), as the window's Stop does.
- `/agent` (`SwitchAgent`) is the person's switch (`byPerson`), as the window's picker is: the new agent's first turn goes on at once.
- What the person types is the window's message (`Send`): said to the thread (`PersonSaid`), its links unfurled, a task kept for later brought back. A new task keeps its title as what the person asked (`request`), as the window's does.
- `/interrupt /goal …` sets the thread's goal, pauses, resumes or clears it, or with nothing after it says it, as `/goal` does in the window's composer: nothing is sent to the agent, and no turn is stopped. It was sent to the agent as a message.
- A permission is offered `/allow` and `/reject`. An agent's question, a Local task's checkout and a step that needs the person are said by the word the window names their kind by, with what they ask, and answered in the window, as `Answer` takes only a permission; they were offered `/allow` too, which `Answer` refused.
- A failed call is said as the API answers it, `! reason: words`, the reason the runtime error's tag, where it said the error's tag and fields; the words this release's for its code, where it has one, as the window says them (`errorWords`), else the runtime's. One the person can't put right says the runtime's general words, that its log has the details, or the API's (`RequestFailed`). The runtime's warning for it, with its whole cause (`CALL_FAILED`), is left off the terminal, which shows every other warning as before: there it said the failure again, as a stack, and as the window's. It goes to the CLI's log, cli.log in the profile's logs folder beside the app's, where "its log" is: the runtime's warnings and errors, as nothing below a warning reaches the CLI's loggers, each stamped with its whole cause, kept as the app keeps its logs (`@althar/runtime/logFile`): started afresh past 2 MB while it runs, four kept before it, about a week in all, each line cut at 4,000 characters. Where it can't be opened, the CLI goes on without it. Failing to start, as with `DatabaseInUse`, still says the runtime's error with what it carries.
- The start line names the model the session is on, as the thread reads it once it starts, else the one asked for. "Project …" names the project's repository as the store keeps it, where it said the folder as given.

## Attachment and remaining gaps

- Attached mode uses `@althar/transport-node` over private local sockets or SSH. `attachmentOptions`, `attachmentInput`, `attachmentPrinter` and `attachment` handle target validation, bounded input, sanitized cumulative text, checked feed recovery and commands. It keeps no database or provider credentials locally. Disconnecting cannot stop the host.
- Socket authority cannot answer permissions or questions ([ADR-048](../../docs/decisions/foundations.md#where-the-runtime-runs-and-who-may-reach-it)). Protected desktop pairing and rich remote files/previews remain later work.
- The terminal shows the newest 100 items. Full history navigation remains in the desktop interface.
- The local printer writes the lines it wrote when it read the runtime's own events, from what the API carries: a turn's end from the thread's turns (`ThreadSnapshot.turns`), failed with the class its notice gives (`failure`), interrupted where its notice says the person stopped it (`role: 'interrupted'`), failed where the thread could try it again (`retryable`); a session's end as lost (the notice of an agent that went on its own), superseded or completed; a call an allow rule let through (`allowedBy`) or that was refused; an agent's question as its item says it went. Althar's own notices show too, as `●` lines: the agent moving to another mode, which it always printed, is one of them now. What the API doesn't carry, it can't say:
  - a turn's state where no notice says it (`turn_deliveries.state` and `error_class` are on no item, `TurnTime` or `Changed`), so a failure said elsewhere (a lost session, a passing failure a run carries on) or a turn Althar stopped reads as completed, a turn the person stopped here with `/interrupt` or `/stop` only as ended (it may have ended by itself as they typed), and a turn with no items on the page has no end line;
  - an ended session's state (`ThreadSnapshot.session` holds only a live one), so one that went quietly reads as completed;
  - the option a permission was answered with, and an allow by anything but an allow rule (a tool call item has only `declined` and `allowedBy`);
  - how a closed permission request went (`attention` lists open ones, `WatchAttention` only nudges and counts), so one that went unanswered here is said to be withdrawn, though the coordinator judging or a change of rules may have answered it; and how a stuck step or a checkout's ask went, so neither is said;
  - an agent carrying on after a refusal (its `Resumed` event, which the runtime records nothing of), so "resumed after the rejection" is no longer said.
