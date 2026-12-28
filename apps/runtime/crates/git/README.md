# althar-git

The runtime's git in Rust: what `packages/runtime/src/kit/git` is to the TypeScript runtime, and the hooks folder a lead's git runs (`policy/rules/pushGuard.ts`). It runs the git command line through the kit's spawner, with the same arguments, environment and deadlines as the TypeScript, and reads the same out of what git says ([the plan](../../../../docs/plans/native/runtime.md), 1.2 and 1.7).

| Module | What it holds | From |
| --- | --- | --- |
| `runner` | `Git`, which runs a command: its deadline, its lane, its output's limit, and one more try where a mender mended the worktree | `git.ts` |
| `environment` | What git runs with: nothing that asks, in English, and no config but a read copy's own | `git.ts` |
| `failure`, `said`, `redact` | A command that failed, its words in a line, and those words with no secret in them | `errors.ts`, `gitSaid.ts` |
| `address`, `forks`, `ssh_hosts` | What a remote's URL names, whether a clone is of a fork, and the real host behind an ssh alias | `git.ts`, `forks.ts`, `sshHosts.ts` |
| `remotes`, `sign_in` | What is asked of a remote, fetched and pushed, and how Althar signs in | `git.ts` |
| `checkouts`, `worktree_links`, `mending` | Repositories, worktrees and read copies made and put back, and a worktree's broken link told and mended | `git.ts`, `worktreeLinks.ts` |
| `commits`, `index`, `identity` | Commits read and made, a worktree's tree by a copy of its index, and who a commit is written as | `git.ts`, `commitIdentity.ts` |
| `kept`, `ref_stamps`, `stands_on` | Answers kept while the files they stand on don't move | `git.ts`, `refStamps.ts`, `standsOn.ts` |
| `same_content` | Whether two histories hold the same work | `sameContent.ts` |
| `push_guard` | The hooks folder that stops a lead's git where it can't be undone | `policy/rules/pushGuard.ts` |

## Where it isn't the TypeScript's shape

The TypeScript carries who asks, what only looks and what an answer stands on in Effect's context. Here they are the handle's: `git.foreground()`, `git.looking()` and `git.noting(…)` each give a `Git` that runs so, and `git.untouched(cwd, …)` hands one that works on a copy of the worktree's index.

A count git didn't write as a number is a failure (`commits_ahead`, `count_between`), where the TypeScript gives `NaN`.

## A repository isn't trusted

Its hooks, config, attributes and refs' names are somebody else's. What each could make git do is held by name in `tests/git/trust.rs`, on real repositories that try it, and beside it in `prompts.rs` (nothing asks), `push_guard.rs` and `hostile.rs` (no text makes a reader panic). A change to `environment.rs` or to a command's arguments goes with a case there.

## Checks

From the repository root:

```sh
cargo test -p althar-git
cargo clippy -p althar-git --all-targets -- -D warnings
cargo fmt -p althar-git -- --check
```

`tests/vectors` is what the TypeScript does, kept by `packages/runtime/tests/kit/git/vectors`: `commands.json` is each command as a `git` that writes down its arguments, environment and input saw it started, `answers.json` what is made of git's answers and failures, and `parsers.json` what is read of a text. After a change to the TypeScript, in `packages/runtime`:

```sh
ALTHAR_WRITE_VECTORS=1 bunx vitest run tests/kit/git/vectors --maxWorkers=1
```

`.github/workflows/runtime.yml` runs all of it: the tests on Linux, macOS and Windows, and the vectors held to the TypeScript.
