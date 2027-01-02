# althar-kit

The runtime's kit in Rust: what `packages/runtime/src/kit` is to the TypeScript runtime, but git, which is `althar-git`'s. It knows nothing of Althar's records, and every layer of the runtime stands on it ([the plan](../../../../docs/plans/native/runtime.md), 1.2 and 6, task 4).

| Module | What it holds | From |
| --- | --- | --- |
| `clock` | What time it is and a sleep on it: the computer's (`SystemClock`), or one a test or the harness moves by hand (`SteppedClock`) | Effect's `Clock` and `TestClock` |
| `background` | Background work by name (`every`, `run`, `fork`) in a `Scope`, its rounds marked, and `settled`, `tick` and `late` for tests; the queues and listeners that wake a loop where the registry sees it; the keyed lock; the lag watchdog; what a launch waits for | `kit/background` |
| `machine` | Commands started in lanes on threads of their own, output capped; process groups and the staged stop, a share of the processor for each worker's (Linux's cgroups), Job Objects on Windows; the process reader | `kit/machine`, `provider-adapters/src/processes` |
| `time` | An automation's slots, in the computer's zone of the moment | `kit/time` |
| `js` | Text as JavaScript measures and trims it, and its patterns (`Pattern`, `patterns!`) | |
| `errors` | The codes of the errors the runtime tells a client of, generated from the TypeScript | `contracts/src/versions/errorCodes.ts`, `kit/errors/errorCodes.ts` |

## Background work starts by name

Every task the runtime runs starts through the registry, `Background`: `every` for a loop on a timer, `run` for one that waits on a queue or the record, and `fork` for what a round hands to a task of its own. A loop marks its rounds (`Loop::round`), sleeps through the registry (`Loop::sleep`, on the runtime's clock), and takes what wakes it through the registry (`Loop::take`, `listen`, `stream`), from a `Queue` the registry can read at any moment, so a wake that has come is the loop's work from that moment to the end of the round it starts. A test waits until nothing is under way with `settled`, runs a timer loop's next round now with `tick`, and makes every round late with `late`, so one woken past the registry fails every time rather than now and again.

`apps/runtime/clippy.toml` refuses `tokio::spawn` and its kin in the runtime's crates: the registry spawns, in one place, and nothing else does, so `settled` knows of all the runtime's work by construction. A loop's work is woken only through the registry's queues and listeners, never a broadcast channel, which hands a value to a waiting taker where the registry can't see it.

`settled` goes one step past the TypeScript's: a sleep whose end the clock has reached is work under way, though its loop hasn't run since, so a test that moves a `SteppedClock` and settles waits for the rounds the move made due. The rest is the TypeScript's, case for case (`tests/background.rs`).

Work runs in a `Scope`: closing it interrupts what was started in it and its children, and waits until each has ended; a scope dropped without being closed still interrupts its work. A round dropped part way, its loop interrupted, still ends as far as the registry knows, and the ticks waiting on it are told why.

## Checks

From the repository root:

```sh
cargo test -p althar-kit
cargo clippy -p althar-kit --all-targets -- -D warnings
cargo fmt -p althar-kit -- --check
```

`.github/workflows/runtime.yml` runs them on Linux, macOS and Windows.
