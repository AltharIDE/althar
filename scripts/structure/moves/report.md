# @althar/report after the move

The report service in two folders, a report and Linear, with the fake Linear in `testing/` as it is. `src/` keeps the Worker's entry, `index.ts` (wrangler's `main`). Tests mirror the folders; `support.ts` and `config.test.ts` (the handler's configuration, `index.ts`'s) stay at the root of `tests/`.

## Folders

| Folder | What it holds |
| --- | --- |
| `src/reports/` | A report: read and checked field by field, with its files (`report.ts`), described as an issue (`describe.ts`), how many may come in a minute (`limits.ts`), and checks for values whose shape isn't known yet (`values.ts`) |
| `src/linear/` | The GraphQL calls that turn a report into an issue (`linear.ts`) |
| `src/testing/` | Unchanged: a fake Linear and its storage (`fakeLinear.ts`) |

`linear` and `testing` read `reports/values.ts`.

## Renames

| Before | After |
| --- | --- |
| `scripts/fake-linear.ts` | `scripts/fakeLinear.ts` (kebab-case `.ts`) |

## Judgment calls

- `values.ts` sits with the report: Linear's answers and the fake read it too, but it is first what a report is checked with.
- `validation.test.ts` checks a report's fields and mirrors `reports/`.

## Checks

Every file placed once, no two at one place, no folder over 20, names as the rule says, tests in folders `src/` has, no cycle between folders.

## Paths named elsewhere

- `package.json`'s `fake-linear` script runs `scripts/fake-linear.ts`; `src/testing/fakeLinear.ts` names it in a comment, and `packages/testing/README.md` three times.
- `wrangler.jsonc`'s `main` (`src/index.ts`) and `vite.config.ts` (`src/testing/**`) are unchanged.
