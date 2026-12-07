# @althar/testing after the move

How Althar's tests run, in six folders: a test's time, what it runs under, reporting, quarantine, shards, and what CI runs for a change. `src/` keeps `index.ts`; the other entries (`./budget`, `./vitest`, `./setup`, `./effect`, `./performance`, `./reporter`, `./playwright`, `./shards`, `./sequencer`) point into their folders. Tests mirror the folders; `e2eImports.test.ts` and `lintRules.test.ts`, which test the repository's specs and its lint rules rather than anything in `src/`, stay at the root of `tests/`, and so do `tests/fixtures/`.

## Folders

| Folder | What it holds |
| --- | --- |
| `src/budget/` | A test's time: budgets by size, scaled for the machine (`budget.ts`), its deadline (`deadline.ts`), waiting by it (`wait.ts`, and `until` and `readClock` for Effect, `effect.ts`), what a wait last read (`seen.ts`), times relative to its present (`time.ts`), and measuring (`performance.ts`) |
| `src/setup/` | What a package's tests run under: Vitest's shared settings (`vitest.ts`), the setup file (`setup.ts`), git kept to the test's folder (`git.ts`), the runtime's refused moves (`refused.ts`), and paths (`files.ts`) |
| `src/reporters/` | Vitest's reporter (`reporter.ts`), Playwright's (`playwright.ts`), and the timings both write (`timings.ts`) |
| `src/quarantine/` | Flaky tests: how one is named (`flaky.ts`), quarantine (`quarantine.ts`), filing what CI found (`report.ts`), whether a fix landed (`afterFix.ts`), tending the open ones nightly (`tend.ts`), and what the workflows must say for it (`workflows.ts`) |
| `src/shards/` | Spreading files over shards by their durations (`shards.ts`, `sequencer.ts`), and merging the durations CI measured (`timingHistory.ts`) |
| `src/ci/` | What a change needs from CI (`select.ts`), and the stress run of new and changed tests (`stress.ts`) |

`setup` imports `budget` and `quarantine`; `reporters` imports `quarantine` and `shards`; `quarantine/tend.ts` imports `ci/select.ts`.

## Renames

None.

## Judgment calls

- The entries move into their folders and `package.json`'s `exports` point at them (`./vitest` → `./src/setup/vitest.ts`, and so on), rather than nine of them staying at the root: each is the module of its concern, and the root would otherwise hold ten files of five concerns.
- `files.ts` (canonical and forward-slash paths, removing a tree) is in `setup/`: it serves a test's folder, as `git.ts` does.
- `select.ts` and `stress.ts` are run by CI as scripts (`bun packages/testing/src/select.ts plan …`), so every workflow that runs them changes with the move (below).

## Checks

Every file placed once, no two at one place, no folder over 20, names as the rule says, tests in folders `src/` has, no cycle between folders.

## Paths named elsewhere

- `package.json`: the nine subpath `exports`.
- CI runs and names files by path: `.github/workflows/{harness,desktop,ui,windows}.yml` (`src/select.ts`, `src/sequencer.ts`), `queue.yml` (`src/select.ts`, `src/workflows.ts`), `nightly.yml` (`src/stress.ts`, `src/tend.ts`), `stress.yml` (`src/stress.ts`), `post-merge.yml` (`src/sequencer.ts`, `src/timingHistory.ts`), `e2e.yml` (`src/quarantine.ts`, `src/shards.ts`), `.github/actions/flaky/action.yml` (`src/report.ts`), `.github/actions/flaky/quarantine/action.yml` (`src/quarantine.ts`), `.github/actions/durations/action.yml` (`src/shards.ts`), `.github/scripts/queue-entries.py` and `queue-gate.py` (`src/select.ts`), and `.github/measures.json` (`src/quarantine.ts`).
- Files that find something by their own place: `src/shards.ts` and `src/timingHistory.ts` read `new URL('../durations.json', import.meta.url)` and `shards.ts` the repository at `../../..`; `src/workflows.ts` joins `../../../.github/workflows`; each gains a `../`. `tests/gitIsolation.test.ts`, `tests/reporter.test.ts` and `tests/quarantine.test.ts` join `import.meta.dirname` to `fixtures/…` and `../src/reporter.ts`; `tests/shards.test.ts` to `../../../apps/desktop`.
- `durations.json` keys tests by their paths, for this package and every other whose tests move.
- `tests/fixtures/leak.fixture.ts` names `tests/gitIsolation.test.ts`.
- README (16 mentions), DEVELOPMENT.md (6), `docs/decisions/foundations.md` and `docs/research/small-task-timeline.md`.
