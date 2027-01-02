# @althar/runtime-conformance

Holds a runtime to the TypeScript one ([docs/plans/native/runtime.md](../../docs/plans/native/runtime.md)). Each is run as a process, on a copy of the same profile, with the same clock, ids and agent's script, side by side; then every answer, the feed, what the agents received and every table of the database are compared.

## Use it

From `packages/runtime-conformance`:

| Command | What it does |
| --- | --- |
| `bun run scenarios` | Every scenario against the pair, and what differs. Without a program named, the TypeScript runtime against itself |
| `ALTHAR_RUNTIME_PROGRAM=<path> bun run scenarios` | The same, with that program under test: an executable, or a bundle Node runs |
| `bun run test tests/conformance.test.ts` | The contract's own cases (`@althar/contracts/conformance`) against the program under test |
| `bun run check` | Format, type-aware lint and type checks |
| `bun run test:coverage` | Everything, with the coverage gate |

`ALTHAR_RUNTIME_REFERENCE` names what it is held to instead of the TypeScript runtime, and `ALTHAR_SCENARIO_TIMES=10` runs each scenario so many times, and `ALTHAR_SCENARIOS_PART=2/3` the second of three parts of them. `ALTHAR_SCENARIOS_SERVED=1` runs only the scenarios whose calls the Rust runtime serves, by what [`owed.json`](../../apps/runtime/owed.json) still lists, and none that says what it `owes`. The TypeScript runtime and the fake agent are built from the sources before the tests.

`bun run test:agents` plays both with the real agents on the `PATH`, signed in to nothing: what each says it offers, and how a lead on one is refused (`ALTHAR_AGENTS=codex,grok`), for those whose own status says they are signed out, where no other is signed in; the rest are skipped, saying why. It is run by hand, with no network so that no one's account can be asked anything: `unshare -rn bun run test:agents`.

## What a runtime needs

It is started as the native app starts it, its parent's channel on fd 3 (`ALTHAR_PARENT=pipe`), and answers the test control on that channel: [`control.ts`](../contracts/src/testing/control.ts) is its wire form. It starts the fake agent as a process, from `ALTHAR_FAKE_AGENT`, and passes `ALTHAR_FAKE_SCRIPT` on to it.

The other runtime of its pair runs beside it on the same ids, so a task or a session it has ended may have its agent at work there: under the test control, a runtime never stops by its mark what runs under its own parent, the harness (`sparedOf`, [`leftBehind.ts`](../runtime/src/workflow/tasks/leftBehind.ts)).

The Rust runtime has the test control only when it is built for it: `cargo build -p althar-runtime --features althar-runtime/testing`. An ordinary build passes over `ALTHAR_TEST_CONTROL`.

## Add a scenario

A scenario is data, in `scenarios/`: a seed, repositories, each role's turns, and steps. A step is a call of the contract's with its input, or something asked of the harness (`{ do: 'advance', ms }`).

```ts
{
  name: 'a project renamed',
  repositories: ['ledger'],
  steps: [
    { do: 'project', path: '$repository.ledger', keep: 'project' },
    { call: 'GetBoard', with: { projectId: '$project' } },
  ],
}
```

- **`seed` is the profile it starts on:** `empty`, `startup` (24 projects and 1,200 tasks) or `opened` (two projects with a repository, and a few tasks), the last two opened by the TypeScript runtime first. What its projects and tasks have on the disk is copied with it for each run, so no run changes what another starts from.
- **`keep` names what a step gave,** and `$name.path.0.id` is that, in a later one. `$binding.ledger` is the id of the seed's repository of that name.
- **A call that is refused says so** (`refused: true`); any other refusal fails the scenario.
- **`$last.said`, `$last.asked`, `$last.asking`, `$last.question`, `$last.setting` and `$last.plan`** are the item of the message said last, the first thing still asked of the person, what they were asked last, answered or not, the item of the question asked last, the line or card of an agent's change to a setting made last and the plan made last, read from the store before each step: no answer names them.
- **Each step ends once the runtime has settled,** its agents' turns over too. What a person says is given to an agent once the clock moves, so an `advance` follows a `Send`.
- **A turn that waits on the person counts as settled.** So does one that waits for words in it, by its script's `{ steered: 'takes' }`, where the step says `during: true`: the next steps find the agent at work. A scenario that ends so says `leftAtWork: true`.
- **`{ relaunch: 'quit' }` and `{ relaunch: 'crash' }`** stop the runtime, as the person quits or as it dies, and launch another on what it left.
- **`{ app: 'told' }`** is what the runtime told the app since it was last asked, and `{ app: 'asked' }` what its agents asked of it: a page, a screenshot, this computer's apps. `does` says what the app does of each, in the order it is asked its kind: `{ asked: 'page', value: { text: '…' } }`, or an `error`. Past the last, it never answers.
- **`{ online: false }`** says the computer is offline, as the app does: nothing takes a place it hasn't, so a run waits whole in Up next.
- **`{ accounts: true }`** says the person's Althar account is on, as the app does; no launch has it on until then, and none reaches Althar's own cloud.
- **`{ pair: 'Phone', code: '$made.code' }`** has a phone read a pairing code and pair by it, over the runtime's own HTTPS listener, once `SetPhoneAccess` let phones in; a call says `by: 'Phone'` to be made as it. `knock` is one request of the listener by hand, with what it is answered, and `cut` waits until the runtime ends a phone's connection.
- **`{ enroll: 'Phone', by: '$enrollment' }`** has a paired phone enroll its approval key with what an Android phone's keystore would prove of it, and `approval: { of: '$challenge' }` beside a call sends it signed with that key. `$command.answer` is the id of the command of that name, for the payload `BeginApproval` binds.
- **Search is waited for before the tables are read:** its index looks at what changed on the computer's own time. Of a scenario that leaves an agent at work, what search and the board keep is read before the runtime stops, as either may still be catching up with what the stop changed.

## What is compared

What two runs of one runtime give differently is made alike in `src/compare/`, each with why: ids are named by where they first come, the run's folder and ports by what they are, and a few columns by their form alone (`dbDiff.ts`). A difference the two runtimes are let have is in [`apps/runtime/accepted.json`](../../apps/runtime/accepted.json) with its reason: where it is, or `receipts`, what one keeps receipts of asking outside Althar and the other doesn't, or `observed`, what one observes for itself and the other doesn't, or `owed`, a kind of follow-up one doesn't do all of yet.
