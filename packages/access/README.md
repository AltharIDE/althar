# @althar/access

Who may do what in a shared project, and which setup reaches whom. Althar Cloud and every home that serves an organization run the same code here, so they give the same answer; for projects in the cloud, Althar Cloud's sync service applies the same list a home does. It is pure: no I/O, no clock of its own (callers pass the time), and nothing about SQLite, Postgres or Electron.

The rules are Rust, in [`core/`](core) (the crate `althar-access`). Althar Cloud links the crate; the homes run it as WebAssembly, built from it and checked in here, through the TypeScript under `src/`, which keeps the types and names a home imports. So there is one copy of the rules, not two kept alike.

Its TypeScript is in five folders under `src/`, beside its entry, `index.ts`: `permissions/` (the permissions and the check), `accessList/` (the list a home is given, and its signature), `setup/` (which setup reaches whom), `teamwork/` (what crosses between people's work) and `rules/` (the WebAssembly and the one way into it). [structure.js](structure.js) says what each holds. Each module below calls the Rust module of the same name in `core/src/`.

| Module | What it holds |
| --- | --- |
| [permissions/catalog.ts](src/permissions/catalog.ts) | Every permission, by name, with its scope (organization, team or project) and whether it comes as `own` or `any`, changes repositories, or needs the person's own word |
| [permissions/roles.ts](src/permissions/roles.ts) | The built-in roles: Owner, Admin, Member, Billing manager and Auditor on the organization; View, Contribute, Maintain and Admin on a project; what a team admin may do |
| [permissions/authorize.ts](src/permissions/authorize.ts) | `authorize`: may this person or service account do this, here? Also what someone reaches on a project, which projects they can see, and whether they hold a seat |
| [accessList/list.ts](src/accessList/list.ts) | The access list the cloud compiles for one home, which Althar Cloud's sync service applies too for projects in the cloud: teams, functions, people, service accounts, projects and grants |
| [accessList/sign.ts](src/accessList/sign.ts) | Signing an access list with Ed25519, and the checks a home runs before keeping one |
| [setup/setup.ts](src/setup/setup.ts) | Which presets, skills and MCP servers reach one person on one project, from the organization, its teams, the project and the person |
| [teamwork/overlap.ts](src/teamwork/overlap.ts) | Which other tasks a plan or a running task runs into, by repository and path |
| [teamwork/wakes.ts](src/teamwork/wakes.ts) | The limits on agents messaging and waking teammates' agents, and what a woken agent may do on that request alone |

## The rules it keeps

- **Code checks permissions, never a role's name.** A custom role later is data on the same tables.
- **Access only adds up.** Grants, teams' grants, the owning team's default and the organization's base access combine, and the highest wins. There are no deny rules.
- **Membership counts upward, administration reaches downward.** Someone in FX Manager also counts as in Markets, which it sits in. An admin of Markets runs FX Manager's projects.
- **A private project is reached by grants alone.** Base access, a team's default and an organization admin's role don't reach it.
- **A grant can be limited** to some repositories, and can end on a date.
- **A service account never gives the person's word.** It can't answer an ask, merge or loosen rules, whatever its role.
- **Setup follows the project.** A team's people can carry recommendations onto other teams' projects, never requirements.
- **Answer "not found" for what someone can't see,** never "forbidden".

## The Rust and the WebAssembly

A home calls the rules with one JSON request and has one JSON answer ([core/src/ops.rs](core/src/ops.rs)); nothing else crosses, so the module needs no glue. An indexed list stays in the module under a handle, so a list is read and indexed once, not on every call. If the module ever faults, it is dropped, the next call starts a fresh one, and lists are indexed again as they are asked of ([src/rules/](src/rules)).

The rules answer as JavaScript did, where it shows: a string's length in UTF-16 units, names ordered by code unit, JavaScript's whitespace, numbers written as `JSON.stringify` writes them. [core/tests/vectors.json](core/tests/vectors.json) holds the answers the TypeScript rules gave before the Rust replaced them, and the crate's tests ask the Rust each of them again. They differ from the TypeScript only where it was wrong:

- An instant that is no real one (30 February, month 13, 24:00, second 60) is refused, where `Date.parse` rolled it over.
- Ties are ordered by code unit, where `localeCompare` went by the machine's locale: overlaps of equal strength, and the setup that reaches someone.
- A signature is checked strictly (no weak keys, no second form of the same signature), and the signer refuses a key whose public half isn't its private one's, or a bad key id.
- `indexList` and `decodeAccessList` throw on a list that isn't one, saying where, and `now` must be a number.

After changing `core/`, build the WebAssembly again with `bun run build:rules`: it builds the crate for `wasm32-unknown-unknown` (`rustup target add wasm32-unknown-unknown` once), writes `src/rules/wasm.ts`, and writes the catalog, roles and limits under `src/` from what the module itself says, so they can't drift. The build is reproducible: the same source and toolchain give the same bytes, on any machine. CI's `access` workflow builds it again and fails if what is checked in differs.

## Work on it

From `packages/access`:

| Command | What it does |
| --- | --- |
| `bun run check` | Format, type-aware lint and type checks |
| `bun run test` | The tests |
| `bun run test:coverage` | The tests with the coverage gate: 90% of lines and branches |
| `bun run verify` | Check and coverage, as CI runs them |
| `bun run build:rules` | Build the WebAssembly from `core/` and write what is generated from it |
| `bun run check:rules` | Fail if what is checked in isn't what `core/` builds |
| `cargo test -p althar-access` | The Rust's tests, the old answers among them (from the repository's root) |
| `cargo llvm-cov -p althar-access --fail-under-lines 90` | The Rust's tests with their coverage gate, as CI runs them: 90% of lines (it needs cargo-llvm-cov and the toolchain's `llvm-tools`) |
