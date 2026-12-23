# @althar/runtime

Althar's runtime: the one writer of the local store. It opens folders as projects, gives each task a worktree of its own, starts agent sessions on a task's thread, and delivers the thread's input to them one turn at a time. Each project has a coordinator that plans tasks, and a task's plan runs as Implement, then Review. Everything that happens is recorded: the thread's items, every turn and how it ended, every permission request and its decision, every agent process and how it stopped. Written with [Effect](https://effect.website).

It runs under plain Node: in Electron's utility process in the desktop app (`apps/desktop`), and inside the command-line client (`apps/cli`).

## Use it

```ts
import { Live, Projects, Runtime, Sessions } from '@althar/runtime'

const program = Effect.gen(function* () {
  const projects = yield* Projects
  const sessions = yield* Sessions
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: '/Users/ada/work/meridian' })
  const task = yield* projects.createTask({ envelope: yield* Runtime.envelope('task.create', {}), projectId: project.projectId, title: 'Retry the checkout' })
  yield* sessions.start({ threadId: task.threadId, agentId: 'claude-code' })
  yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', {}), threadId: task.threadId, body: 'Add a retry to the checkout call.' })
})

Effect.runPromise(Effect.scoped(program).pipe(Effect.provide(Runtime.layer({ database, worktreeRoot, appVersion, deviceName }))))
```

- **`Projects`** opens a folder in a git repository as a project, or finds the one it already is, and creates tasks. A task gets its thread and a worktree at `<worktreeRoot>/<project>/<task>/<repository>`, on the branch `althar/<task>` (ADR-006).
- **`Sessions`** starts an agent on a task's thread, in the task's worktree and in the mode that asks. It accepts input into the thread's queue, delivers it a turn at a time (an `interrupt_and_continue` input stops the turn and goes first, or, where its agent takes words into a turn, is said in the turn running), changes the model, hands the thread to another agent with a brief (ADR-005), and stops sessions.
- **`Permissions`** applies project rules to every permission request, allows routine file work, asks the coordinator in its opt-in mode, and falls back to the person when needed. Always-ask items become attention requests, answered with `answer`. `PermissionJudge` runs at most two fresh sessions at once, only where the agent has verified settings that remove its tools (currently Claude Code), and records the reason and usage. Other agents fall back to the person.
- **`Live`** streams what is happening now: agent events, turns, sessions, and questions for the person.
- **`Coordinator`** is the project's coordinator. `say` starts it, on the agent the person last used, with what they said; it answers questions and turns changes into tasks with Althar's tools.
- **`Plans`** proposes a task's plan (its steps and who does each), and holds, changes or starts it; left alone, it starts when its countdown ends.
- **`Runs`** runs a started plan: the lead implements, another agent reviews, the lead settles what the review found, and the review looks again, up to three rounds.
- A lead can **`wait_for`** PR state, checks on a PR or ref, or a time, with any/all conditions and a deadline. The step stays open while its agent place is released; the runtime watches and resumes it with what changed, including after a restart. Stop cancels the wait. See [the scheduling decision](../../docs/decisions/scheduling.md#waiting-for-an-external-change).

- **`Queries`** reads what a client's screens show: projects, tasks, and a task's thread a page at a time, each with the change-feed cursor it read at.
- **`Folders`** holds the folders the person chose, by grant, so a client opens a project without naming a path.

To serve the API of `@althar/contracts` over a port, as the desktop app does, build `services` once and launch a `connection` per port:

```ts
import { emitterPort } from '@althar/contracts'
import { connection, services } from '@althar/runtime'

const context = yield* Layer.build(services({ database, worktreeRoot, appVersion, deviceName }))
yield* Effect.forkScoped(Layer.launch(connection(emitterPort(port))).pipe(Effect.provideContext(context)))
```

Commands from a person carry a `CommandEnvelope` (`Runtime.envelope` makes one), so a retry is answered from its receipt instead of running again.

`Sessions.undoTurn` restores a delivered task message and the later conversation to its saved file boundary. It needs idle, private task worktrees and refuses overlapping later edits. Commits remain in history; restored files become local changes. A durable recovery journal protects interrupted restores, and the next agent starts from the retained transcript. See [Undo from a task message](../../docs/decisions/desktop-app.md#undo-from-a-task-message).

## Work on it

From `packages/runtime`:

| Command | What it does |
| --- | --- |
| `bun run check` | Format, type-aware lint and type checks |
| `bun run test` | The tests, against in-memory databases, temporary git repositories and the fake agent |
| `bun run test:coverage` | The same, with the coverage gate: 90% of lines and branches |
| `bun run verify` | Check and coverage, as CI runs them |
| `bun run test:agents` | `tests/real/agents/`, on the real agents signed in on this Mac: the coordinator loop (a small repository, one request, and the plan run until the task is ready), and a reader refused a write. It costs usage; set `ALTHAR_ASK` to ask the loop something else |
| `bun run test:performance` | The benchmarks in `tests/**/*.bench.ts`, as `nightly` runs them: one over its budget is a warning, never a failure |
| `bun run test:responsiveness` | The responsiveness run, by hand and never in CI: below |

The code is in folders by layer, then by area, and a file's folder says what it may import ([Where a file goes](ARCHITECTURE.md#where-a-file-goes)). The tests mirror them, each in the folder of what it tests (`tests/workflow/runs/`), with what they share in `tests/support/`; `tests/real/` runs by hand, and `tests/relay/` with the relay built (`bun run test:relay`). The process tests run the fake agent with Bun. To try the runtime with real agents by hand, use the command-line client in `apps/cli`.

### Responsiveness

`tests/real/responsiveness.test.ts` times what the person waits on, on a store of their size (400 tasks, a 5,000-item thread, a 2,000-item coordinator's thread, a million rows of the change feed), with nothing else running and again with every core and the disk busy (`ALTHAR_PHASES=idle,load`). The app's windows follow the feed on threads of their own, each with its own connection to the API, as `follow.ts` says the app's do (it reads the sets from the renderer's sources, and prints what it ran with); agents work in other tasks (`storm.ts`). It times reads from a window, presses from the call to the answer, counts what the agents' work and one tool call's update make the runtime do, and ends with a table of each measurement against its budget (`budgets.ts`); `ALTHAR_STRICT=1` fails the run on one over. The settings are at the top of the file: `ALTHAR_WINDOWS`, `ALTHAR_EDGE`, `ALTHAR_AGENTS`, `ALTHAR_REPEATS` and the rest. Its JSON (`ALTHAR_RESPONSIVENESS_OUT`) is compared row by row with `bun tests/real/compare.ts before.json after.json`. The benchmarks in `tests/read/queries/responsiveness.bench.ts` guard the same paths nightly, on a small store.

The same run measures a team's size and what a card reads ([shape, Phase 0](../../docs/research/shape-phase-0.md)): agents in steps (`ALTHAR_RAMP`, each again with the windows still, `ALTHAR_RAMP_STILL=1`, and each waiting for a quiet machine, `ALTHAR_RAMP_QUIET`), across projects (`ALTHAR_PROJECTS`), the reads a screen makes besides the store (`ALTHAR_COUNT_READS=1`), and the project as objects (`ALTHAR_OBJECTS=1`). `tests/real/gitStatus.test.ts` times a card's git looks on repositories of 10,000 to 300,000 files: `ALTHAR_RUN=git bunx vp test run --config vite.real.config.ts tests/real/gitStatus.test.ts`.

See [ARCHITECTURE.md](ARCHITECTURE.md) for the rules this package follows.
