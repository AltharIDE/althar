# @althar/cli — Architecture

A thin in-process or attached client over the shared runtime API. The repository's [ARCHITECTURE.md](../../ARCHITECTURE.md) sets the general engineering target.

- **Owner:** Repository maintainers
- **Dependency direction:** depends on `@althar/contracts` and its API, on `@althar/runtime` only for its Host port (`@althar/runtime/host`) and where a profile keeps things (`locations`, `workerHome`), on `@althar/provider-adapters` for the agents' sign-in checks, and on the two bundled agent adapters, which it ships. It reaches no service inside the runtime.

## What it holds

| Module | What it does |
| --- | --- |
| `options.ts` | Reads the command line, and where the profile and worktrees live by default |
| `input.ts` | What a typed line asks for |
| `local.ts` | The task on a runtime this process starts through the Host port, as a client of the API over a port with the person's word, as the window is: opens the folder by the grant the host gives, starts the task and its agent, and turns each line into a call |
| `printer.ts` | What happens on the thread, as terminal output, from what the API sends: the thread read again after each change, and what the watch hears as it streams |
| `main.ts` | Wires them to the terminal |

## Principles

- **Decisions live in the runtime.** The CLI turns lines into calls of the API and what it hears into text; it keeps no state of its own beyond the question waiting for an answer and what it has said.
- **A client like any other.** Local or attached, it calls the API the window calls. Locally it starts the runtime itself (`startHost`), serves the API to itself over a `MessageChannel` with the window's role, and opens the folder by the grant the host gives it, so it can answer permissions as the window does; attached, it has the socket's role, which can't.
- **Pure modules, tested; one entry point, not.** `options`, `input` and `printer` are pure and fully tested, and `local` against a runtime with the scripted fake agent. `main.ts` only wires them to the terminal and is left out of coverage.
- **Built into one file.** Node can't run the workspace's TypeScript as it is, and Bun lacks `node:sqlite`, so Vite+ builds `dist/althar.js` with everything but Node's own modules inlined. The agent adapters stay as packages, since they run as processes of their own.

## Attachment and remaining gaps

- Attached mode uses `@althar/transport-node` over private local sockets or SSH. `attachmentOptions`, `attachmentInput`, `attachmentPrinter` and `attachment` handle target validation, bounded input, sanitized cumulative text, checked feed recovery and commands. It keeps no database or provider credentials locally. Disconnecting cannot stop the host.
- Socket authority cannot answer permissions or questions ([ADR-048](../../docs/decisions/foundations.md#where-the-runtime-runs-and-who-may-reach-it)). Protected desktop pairing and rich remote files/previews remain later work.
- The terminal shows the newest 100 items. Full history navigation remains in the desktop interface.
- The local printer writes the lines it wrote when it read the runtime's own events, from what the API carries: a turn's end from the thread's turns (`ThreadSnapshot.turns`), failed with the class its notice gives (`failure`), interrupted where the person stopped it, here or by its notice (`role: 'interrupted'`), failed where the thread could try it again (`retryable`); a session's end as lost (the notice of an agent that went on its own), superseded or completed; a call an allow rule let through (`allowedBy`) or that was refused; an agent's question as its item says it went. Althar's own notices show too, as `●` lines: the agent moving to another mode, which it always printed, is one of them now. What the API doesn't carry, it can't say:
  - a turn's state where no notice says it (`turn_deliveries.state` and `error_class` are on no item, `TurnTime` or `Changed`), so a failure said elsewhere (a lost session, a passing failure a run carries on) or a turn Althar stopped reads as completed, and a turn with no items on the page has no end line;
  - an ended session's state (`ThreadSnapshot.session` holds only a live one), so one that went quietly reads as completed;
  - the option a permission was answered with, and an allow by anything but an allow rule (a tool call item has only `declined` and `allowedBy`);
  - how a closed permission request went (`attention` lists open ones, `WatchAttention` only nudges and counts), so one that went unanswered here is said to be withdrawn, though the coordinator judging or a change of rules may have answered it.
