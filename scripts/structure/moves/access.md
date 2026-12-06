# @althar/access after the move

Who may do what in a shared project, in four folders: the permissions and the check, the list a home is given, which setup reaches whom, and what crosses between people's work. `src/` keeps its entry, `index.ts`. Tests mirror the folders; `tests/fixtures.ts`, which every test shares, stays at the root of `tests/`.

## Folders

| Folder | What it holds |
| --- | --- |
| `src/permissions/` | Every permission by name (`catalog.ts`), the built-in roles (`roles.ts`), and `authorize`: may this person or service account do this, here (`authorize.ts`) |
| `src/accessList/` | The access list the cloud compiles for one home (`list.ts`), and its signature and the checks a home runs before keeping one (`sign.ts`) |
| `src/setup/` | Which presets, skills and MCP servers reach one person on one project (`setup.ts`) |
| `src/teamwork/` | What crosses between people's work: tasks that run into each other (`overlap.ts`), and agents messaging and waking teammates' agents (`wakes.ts`) |

`accessList` imports `permissions` (the roles, the catalog), `setup` imports both; `permissions` reads the list's types only. No folder imports one above it.

## Renames

None: every file keeps its name.

## Judgment calls

- `list.ts` and `sign.ts` are apart from the permissions: the list is data a home is handed, and its signature is about trusting that data, not about deciding.
- `setup.ts` is a folder of its own rather than in `teamwork/`: it is decided by grants, like the permissions, and its test (`setup.test.ts`) is the package's largest worked example.
- `teamwork.test.ts` covers `overlap.ts` and `wakes.ts` together, so it mirrors `teamwork/`.

## Checks

Every file placed once, no two at one place, no folder over 20, names as the rule says, tests in folders `src/` has, and no cycle between folders (none today either).

## Paths named elsewhere

- `vite.config.ts` already takes `tests/**/*.test.ts` and `src/**/*.ts`.
- The README's table of modules links each file by its path (8 links).
