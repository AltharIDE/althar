# @althar/skills after the move

Five folders, in the order they build on each other: a skill itself, the store that keeps skills, adding one from GitHub, what a run is given, and the repository's boundary. `src/` keeps `index.ts`. Tests mirror the folders; `tests/support.ts` stays at the root of `tests/`.

## Folders

| Folder | What it holds |
| --- | --- |
| `src/skill/` | A skill as files: their hash, independent of order (`hash.ts`), its `SKILL.md` front matter (`frontmatter.ts`), what counts as executable (`executable.ts`), the rules it is checked by (`validate.ts`) and text that would have an agent push (`lint.ts`) |
| `src/store/` | The content-addressed store and `installs.json` (`store.ts`), the file system as it uses it (`files.ts`), a store an older Althar wrote (`legacy.ts`), and the two ways an operation fails (`errors.ts`) |
| `src/github/` | Adding a skill from GitHub: resolving a ref and fetching its folder (`github.ts`), and the review card, approving, updating, rolling back and removing (`review.ts`) |
| `src/runs/` | The skills a run is given (`selection.ts`) and its read-only copy of them outside every project (`projection.ts`) |
| `src/guard/` | The repository boundary: protected paths and the per-project settings (`guard.ts`) |

`skill` ← `store` ← `github`, `runs`; `guard` stands alone.

## Renames

None.

## Judgment calls

- `hash.ts` is in `skill/`, not `store/`: `lint.ts` hashes a skill's files, and the store imports `validate.ts`, so a hash kept with the store would make `skill` and `store` import each other.
- `errors.ts` is in `store/`: every folder that fails imports it, and `store` is the lowest of them.
- `failures.test.ts` checks which failures are the person's and which are the store's; it mirrors `store/`, where `errors.ts` is.

## Checks

Every file placed once, no two at one place, no folder over 20, names as the rule says, tests in folders `src/` has, no cycle between folders.

## Paths named elsewhere

- `vite.config.ts` takes `tests/*.test.ts`: it becomes `tests/**/*.test.ts`.
- `docs/plans/skills-across-harnesses.md` names one path.
