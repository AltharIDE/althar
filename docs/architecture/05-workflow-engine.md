# Workflow Engine

## Decision

Althar needs workflow semantics, but it does not need a general-purpose
workflow product in the MVP.

Build a small durable graph kernel around the workflows Althar actually
ships. Borrow determinism, retries, checkpointing, compensation, and versioning
ideas from mature systems. Do not begin with a visual builder, arbitrary agent
code, or unrestricted self-modifying graphs.

The core rule is:

> A workflow definition is immutable. A run materializes a revisioned execution
> graph. Agents may propose bounded graph patches, but only Althar validates
> and commits a new graph revision.

This permits dynamic work without allowing a model to rewrite history or evade
policy.

## Definitions

| Concept | Meaning |
|---|---|
| `WorkflowDefinition` | Named logical workflow and ownership metadata |
| `WorkflowVersion` | Immutable graph template, schemas, policy requirements, and content hash |
| `WorkflowExecution` | One run's materialized workflow version and current graph revision |
| `ExecutionGraphRevision` | Immutable snapshot of nodes, edges, resolved parameters, and bounds |
| `Node` | Durable unit of orchestration with typed input/output contract |
| `NodeAttempt` | One scheduled try of one node under one controller generation |
| `GraphPatchProposal` | Typed proposed change against an expected graph revision |
| `CompensationPlan` | Explicit action for reducing or reversing a confirmed external effect |

Definitions and executions are different. Editing a definition never mutates an
active execution or historical run.

## Node types

Keep the executable vocabulary small:

1. **Deterministic action** — Althar-owned pure or idempotent control-plane
   work.
2. **Agent** — provider session/turn with an instruction, skill snapshot,
   capability grant, budget, and output schema.
3. **Integration** — one typed connector operation with idempotency and
   reconciliation policy.
4. **Human decision** — opens an attention request and resumes with a typed
   answer.
5. **Condition** — deterministic routing over committed data.
6. **Bounded map/fan-out** — materializes child work from a finite input set
   under a cardinality and concurrency limit.
7. **Join** — waits under an explicit all/any/quorum/allow-partial policy.
8. **Verification** — checks a claimed outcome independently.
9. **Compensation** — reduces or reverses an earlier confirmed effect.
10. **Subworkflow** — invokes a pinned workflow version with mapped inputs.
11. **Bounded loop** — repeats a declared subgraph under iteration, time, cost,
    and exit-condition limits.

Arbitrary shell is not a graph-control primitive. A command may execute inside
a constrained action/verification node with explicit folder, environment,
timeout, output, and approval policy.

## Typed inputs and outputs

Node inputs are immutable references or small values:

- prior node output schema/version;
- artifact ID and content hash;
- repository binding/workspace reference;
- external-resource binding and observed revision;
- decision ID;
- skill-resolution snapshot;
- policy/budget reference.

Large output is stored as an artifact; the node output contains the reference
and digest. A downstream node never depends on a mutable “latest output” path.

Schemas are versioned. A workflow upgrade that changes a schema must supply an
explicit adapter for existing data or start a new execution.

## Graph validation

Before materialization, validate:

- unique node and edge IDs;
- reachable terminal path;
- input/output type compatibility;
- no undeclared cycle;
- bounded loop iteration/time/cost;
- fan-out cardinality and concurrency limits;
- join behavior for failed, skipped, and cancelled branches;
- available provider, integration, skill, and host capabilities;
- required repository bindings and access modes;
- authority and approval requirements;
- cancellation and compensation behavior;
- definition content hash and supported schema version.

A graph may be acyclic except for the explicit `BoundedLoop` construct. Hidden
cycles assembled from conditional edges are rejected.

## Materialization and scheduling

At run admission:

1. resolve a `WorkflowVersion`;
2. snapshot task/repository requirements;
3. resolve skill and capability dependencies;
4. evaluate policy and budget;
5. materialize `ExecutionGraphRevision 1`;
6. persist it before scheduling;
7. enqueue ready nodes transactionally;
8. assign one controller generation to the run attempt.

A node is ready only when:

- all required predecessors meet its join policy;
- inputs are committed and schemas valid;
- its execution host can satisfy repositories, tools, credentials, and runtime;
- concurrency and budget capacity is available;
- no cancellation or unresolved attention gate blocks it.

Scheduler admission and node execution are separate. A process starting is an
observation after admission, not proof that the node succeeded.

## Node attempt lifecycle

```mermaid
stateDiagram-v2
    [*] --> ready
    [*] --> admitted: made as its step is admitted
    ready --> admitted
    admitted --> running
    admitted --> cancelled
    admitted --> held: waits before it starts, for a place, its checkout or a reset
    held --> admitted: a held step given its place
    admitted --> waiting_attention: couldn't start, asks the person
    admitted --> succeeded: its report kept before it ran
    admitted --> failed: handed over before it ran
    running --> succeeded
    running --> waiting_attention
    waiting_attention --> running
    waiting_attention --> held: answered, waits for a place or a reset
    waiting_attention --> succeeded: its report kept while it waits on the person
    waiting_attention --> failed: handed over, or tried again
    running --> verifying
    verifying --> succeeded
    running --> cancelling
    waiting_attention --> cancelling
    cancelling --> cancelled
    cancelling --> uncertain: stop not confirmed
    running --> cancelled: its task stopped, or the step skipped
    waiting_attention --> cancelled: its task stopped, or the step skipped
    running --> failed
    verifying --> failed
    running --> uncertain
    verifying --> uncertain
    uncertain --> reconciling
    reconciling --> succeeded
    reconciling --> failed
    reconciling --> waiting_attention
    running --> held: waiting without a person
    held --> running
    held --> cancelling
    held --> cancelled: its task stopped, or the step skipped
    held --> waiting_attention: held and not handed on, asks the person
    held --> failed: handed over, or tried again
    held --> superseded
    failed --> waiting_attention: its hand-over failed to carry on
    running --> superseded: another agent takes over
    waiting_attention --> superseded
    failed --> [*]
    cancelled --> [*]
    succeeded --> [*]
    superseded --> [*]
```

The same lifecycle is data in `@althar/domain` (`lifecycles.ts`), and the
runtime refuses, under its tests, a move it doesn't draw. An attempt is made
`admitted`, as its step is admitted: `ready` is drawn for one queued before
admission, and nothing writes it yet. An attempt is `held`, with a reason,
when it waits without needing a person, such as for a usage limit to reset,
or for a place among the agents at work before it starts, when it is
admitted again once it has one; `waiting_attention` is only for a person.
`verifying`, for a step checked before it ends, `cancelling`, for a stop
not yet confirmed, and `uncertain` and `reconciling`, for an effect Althar
can't confirm, are drawn, and nothing writes them yet.

Stopping a task, unstarting it, removing its project, skipping its review,
replacing its stopped run with a Ship, and skipping or abandoning a step as
the person answers each end an attempt `cancelled` at once, in the
transaction that decides it, without `cancelling`: its agent is stopped
after, and what it still says finds its attempt ended. A step's report kept
while it waits on the person, or before it ran, as a review's verdict, ends
it `succeeded` from there.

A lead's step handed to another agent goes on in the same attempt, on a new
session. A review handed to another agent, and publishing tried again, end
their attempt `failed`, not `superseded`: the attempt's end is its node's
too, and a node has no `superseded`; a new attempt of the same node takes
over, and the failed one says whom it was handed to (`handedTo`), or that it
goes again. Where the hand-over then fails to carry on, the attempt it ended
waits on the person again, one way whoever asks: the call that asked for it
opens again, or, for a hand-over Althar made itself, a new one asks. Its end
and its node's are taken back, unless another attempt of its node took its
place (`reopenAttempt`); it is the only move out of an end. Nothing writes
`superseded` yet: it is drawn for a switch that hands a node to another
agent mid-attempt.

A retry creates a new `NodeAttempt`. It never erases the failed attempt.

Failure policy is node-specific:

- maximum attempts;
- retryable error classes;
- delay/backoff/jitter;
- timeout and heartbeat;
- whether the operation is idempotent;
- how to reconcile an unknown effect;
- fallback provider/tool;
- verification and compensation requirements.

## Attention request lifecycle

A call is an attention request: progress waiting on the person, for a
permission, a question, a step that is stuck, a plan or a checkout
([01](01-concepts-and-project-model.md#core-lifetimes)). It waits open, and
ends answered, by the person or by the rules; expired; or withdrawn: taken
back by its agent, its turn or task stopped, or nothing left to answer it
for. Ended, it stays ended, and what is asked again is a new call, with one
exception: a stuck step's call whose answer failed to carry on, as a
hand-over to an agent that couldn't start, is open again, its step waiting
on it, to be answered anew. The lifecycle is data in `@althar/domain`
(`attentionRequestLifecycle`). `expired` is drawn for a call with a deadline,
and nothing writes it yet.

```mermaid
stateDiagram-v2
    [*] --> open
    open --> answered
    open --> expired
    open --> withdrawn
    answered --> open: its answer failed to carry on
    answered --> [*]
    expired --> [*]
    withdrawn --> [*]
```

## Task and run lifecycle

A task's course is the person's to steer, from its menu. Each action is
offered only where it applies, and the runtime works that out in one place
(`Tasks.actionsOf`), for the menu and for the commands alike, so a command
that no longer applies does nothing and two presses are one. A task's
commands run one at a time, through stopping its agents and starting them,
so a Resume pressed while a Stop waits for its agents runs once they have
gone, and an agent on its way out is never carried on with. Both lifecycles
are data in `@althar/domain` (`taskLifecycle`, `runLifecycle`).

A task is made a draft, with its plan, or `open` where it has no plan to
wait for: asked for so, as a review, or as a worktree another tool made,
brought in. A run is made `running`, as its plan starts, as a round of work
after it opens and as a Ship; `admitted` is drawn for one let in before it
runs, and nothing writes it yet. Settling a merged task moves it to `done`
only from `open` or `abandoned`, as settling read it before git looked: one
reopened as a draft meanwhile is left a draft, and the next settle reads it
again; one abandoned meanwhile is done all the same.

```mermaid
stateDiagram-v2
    [*] --> draft
    [*] --> open: asked for with no plan to wait for, a review, or brought in
    draft --> open: its run starts
    draft --> abandoned
    open --> done: every repository merged
    open --> abandoned
    abandoned --> open: reopened
    abandoned --> draft: reopened, its plan never started
    abandoned --> done: its pull requests merged on the host after all
    done --> open: its lead goes back to work on it, or a Ship of it begins
    open --> done: a round of work made nothing new, or its next pull request merged
```

```mermaid
stateDiagram-v2
    [*] --> admitted
    [*] --> running: its plan starts, a round of work opens, or a Ship
    admitted --> running
    admitted --> cancelled
    running --> suspended: stopped, or its task abandoned
    suspended --> running: resumed
    suspended --> cancelled: its project removed
    running --> succeeded
    running --> failed
    running --> cancelled
    succeeded --> [*]
    failed --> [*]
    cancelled --> [*]
```

A task's plan is proposed, and waits on the person, counting down or held:
holding it, changing it or placing it keeps it proposed. A new proposal for
its task replaces it, a start accepts it, and letting its task go, or
removing its project, declines it. An acceptance that made no run, as where
Althar stopped between them, or one held while its first step waited for a
place, is proposed again, held, for the person to start. A plan replaced or
declined stays so: a task reopened before its plan started proposes it anew.
The lifecycle is data in `@althar/domain` (`planLifecycle`), and a plan's
state is written only by the runtime's `planStates.ts`, each move with the
fact that says it.

```mermaid
stateDiagram-v2
    [*] --> proposed
    proposed --> accepted: started
    proposed --> replaced: another proposed for its task
    proposed --> declined: its task let go, or its project removed
    accepted --> proposed: held, its run not made, or unmade as its first step waited
    accepted --> declined: its task let go before its run was made
    replaced --> [*]
    declined --> [*]
```

- **Start now** applies while the task's plan waits to start, counting down
  or held.
- **Stop** applies while the task's run runs or an agent is on any of its
  threads. It suspends the run in one transaction: each node attempt it was
  on ends `cancelled`, marked as stopped; its run attempt ends `interrupted`;
  the call a step waited on is withdrawn. Then every agent on the task stops,
  its lead's and its steps', so no step takes an agent going as one that
  went. Nothing new is admitted on a suspended run, an agent a step was
  starting as it stopped is stopped once it is up, a step's report that
  arrives from before the stop (and a resume) is dropped and said in the
  record, since what may write to a run is fenced by its run attempt, and
  publishing Althar had
  begun on the host says what it did there when it ends, without ending the
  run or asking the person anything. Nothing runs, and nothing waits on the
  person, until it is resumed; publishing again then adopts what is there.
- **Resume** applies while the run is suspended. The run runs again on a new
  run attempt, from the step stopping cut short: the lead's step (Implement,
  or settling a review) on a new attempt, on its last lead or the agent the
  person picked, told to carry on; a review's round again, on its reviewer;
  publishing, tried again. A step handed to another agent resumes on that
  agent. Stopped between two steps, the lead carries its
  own step on. Writing to a stopped task resumes it the same way, with what
  the person wrote as the lead's first word; beside a review, the lead
  starts too, so it is read now. Resume never starts an agent with nothing
  to do: there is always the step to carry on.
- **Abandon** applies to any task not yet settled, and asks first. In one
  transaction its plan, if still waiting, or accepted with no run made of
  it yet, is declined; its calls are
  withdrawn; its run, if it runs, is suspended as by Stop; the task becomes
  `abandoned` and settles. Then every agent on it stops. Its worktree and its
  branch stay where they are: Althar never removes the person's worktrees
  for them ([01](01-concepts-and-project-model.md)), and nothing is pushed,
  deleted or closed on the host. A pull request it opened stays open there,
  and should every one merge there after all, the task is done.
- **Reopen** applies only to an abandoned task, never to a merged one: a task
  is `done` once every repository is merged, and nothing after its pull
  requests is left out of them, abandoned or not. A merged task opens again
  only as its lead goes back to work on it, below. Reopen opens the task
  again, on the same worktree and branch, without replaying the plan: a
  worktree whose folder went is put back from its branch first (and with the
  branch gone too, it can't be reopened); a plain task's that never had a
  branch is put back with none, where it started. Where its run was cut short, the
  run is still suspended, so it resumes like a stopped one; a run that had
  passed is ready again; a task abandoned before its plan started is a
  draft again, its plan proposed anew and held. Nothing starts on its own.
  While a task is abandoned no agent starts on it; writing to it reopens it
  first, refused as Reopen is, and what was written is the lead's first word.
- **Abandon, on a merged task**, leaves out the commits after its last pull
  request that are in none yet, which put it in Needs you, while no round
  of work or agent's turn may add to them: `actionsOf` offers `leaveOut` in
  place of `abandon` for a `done` task, and for an open one merged in
  every repository, as settling it asks (a repository with no pull request
  merged where its branch is in its default branch)
  ([ADR-034](../decisions/tasks.md#rounds-back-to-work-and-shipping-again)).
  The menu says Abandon for both, and the dialog that it stays merged.
  Where each worktree is is kept in a ref of Althar's, and only what is
  committed after counts again; the task settles as a merge does, `done`,
  at the time it first settled where it had one. The commits stay on its
  branch, in its worktree. Commits the default branch has already, merged
  in or cherry-picked under another hash, never count.

### Rounds of work after the plan

A task is a conversation that outlives its plan
([ADR-034](../decisions/tasks.md#rounds-back-to-work-and-shipping-again)).
When a turn of its lead delivers the person's own words and its latest run is
over, Althar opens a **round**: a run with no plan, whose steps and ending
are the plan's run's, its Implement step under way on the lead's session as
the turn begins; a merged task is open again for it. Althar's own messages to
the lead (what its pull request heard, a conflict to resolve) open none. A
round ends as any of the lead's steps does, with `finish_step`, its review
where the plan has one (the person can skip it from the menu); with nothing
new, when the lead finishes or its turn ends, it closes and the task is back
where it was, a merged one done at the time it first settled. A round never
publishes by itself (but for the one a quick task is made a change in,
below): what it commits goes to the task's open pull request when the person
pushes it, or, once the last merged or closed, into a **new pull request**
the person opens from the task, on a new branch from the default branch as
the host has it, its new commits cherry-picked onto it, never forced. A
quick task's round offers none. Between turns a round takes no place among the agents at work
([ADR-032](../decisions/scheduling.md#how-many-agents-work-at-once)). Whenever an
agent on a task is in a turn, starting, or waiting for a place, its card says
Running, whatever the task was.

A **Ship** of a merged task opens it again too, in the write that admits its
run: a step that waits for a place, a reset or the connection is only looked
at on a task that isn't settled. The task is done again once nothing of it is
left to merge. A Ship nothing would carry on is put right as Althar starts.
One with no step yet, as Althar stopped just after admitting it, is cancelled.
So is one an earlier Althar left waiting to begin on a task still done. Each
is said in the thread, with nothing sent and its commits still held for the
next Ship. One left there waiting to go on, after a restart or for its lead to
settle its review, finishes that review with its task open, and sends nothing:
the person ships again. One at work as Althar stopped goes on as asked.

### A quick task's first write, and making it a change

A task the coordinator starts with `start_task` is a quick task: its plan
stays on this Mac (`here`) and ends in nothing, and its worktree has no
branch, detached where it started
([ADR-035](../decisions/tasks.md#kinds-read-from-what-a-task-has)).
Whenever its lead's turn ends, or its session goes, and when it calls
`finish_step`, Althar looks at what it has: new commits, or changes not
committed that aren't evidence it handed (its scratch folder git ignores).
With either, it makes the task's branch there (`git switch -c` in each of its
worktrees, the first free of the planned name), so commits made with no
branch and changes not committed are on it; under the task's lock, one at a
time with publishing it. It records `folder.branched` (`from: null`),
says so in the thread, and reads the task's card and search row again.
Nothing else changes: the step, the lead's session and its folder are the
same, the task is still plain, and its run ends without publishing anything,
nor offering to, as does a follow-up round of it. With no branch, its lead's
report needs only its summary.

It becomes a change only when the person asks its lead to make it one, and
the lead calls `make_it_a_change`: a title, a reviewer, and a draft pull
request or one ready for review. Its branch is made then where it has none.
In one transaction the task is renamed, and its plan, the run of its plan
(which a later round copies) and the run under way take the review and the
ending and no longer stay here, with a patch to the run's graph; its thread
and the coordinator's news say so. A round under way then publishes when it
is done, as its plan's run would (`publishes`), its start moved back to where
the task's worktrees started, so all the quick task's work is the round's,
reviewed whole and in the pull request. Where the last run had ended and no
round is under way, one opens on the lead's session with that ending. The
lead's next `finish_step` goes through the review, and the run publishes as
any change does.

## Dynamic graph evolution

Dynamic work is necessary: an agent may discover another repository, a new
verification requirement, a dependency, or a need to split work. The unsafe
implementation is to let it directly edit the live graph.

Instead the agent emits a typed `GraphPatchProposal`:

```ts
type GraphPatchProposal = {
  id: string
  executionId: string
  expectedGraphRevision: number
  rationaleArtifactId: string
  operations: Array<
    | { kind: "add_node"; node: ProposedNode }
    | { kind: "add_edge"; edge: ProposedEdge }
    | { kind: "skip_node"; nodeId: string; reason: string }
    | { kind: "replace_pending_node"; nodeId: string; node: ProposedNode }
    | { kind: "expand_bounded_map"; nodeId: string; items: ArtifactRef[] }
  >
  requestedAuthorityDelta: AuthorityDelta
  requestedBudgetDelta: BudgetDelta
}
```

Validation rules:

1. The expected graph revision must still be current.
2. Completed, running, and externally-effectful nodes are immutable.
3. A pending node may be replaced only with compatible downstream outputs or
   an explicit downstream migration.
4. Added nodes must use registered node types and valid schemas.
5. Every new loop and fan-out remains bounded.
6. New repositories, tools, credentials, networks, integrations, visibility, or
   external mutations are authority expansions and re-enter policy/approval.
7. Budget expansion is explicit.
8. New graph topology must retain a reachable terminal path.
9. The patch and validation result are durable artifacts.
10. Acceptance creates a complete `ExecutionGraphRevision N+1`; rejection
    leaves revision N unchanged.

Natural-language replanning can generate a proposal, not bypass this path.

## Self-repair

“Self-healing” is only credible when the repair authority is narrower than the
failure domain.

Use this repair ladder:

1. **Transient retry** — same node contract, same authority, bounded attempts.
2. **Session continuation** — resume the provider session if supported and
   safe.
3. **Repair node** — diagnose/repair known local state, then rerun verification.
4. **Equivalent substitution** — use a pre-approved provider, tool, or
   implementation with the same contract and no authority expansion.
5. **Bounded graph patch** — add or replace pending work through validation.
6. **Compensation** — address a confirmed partial external effect.
7. **Human attention** — present evidence, uncertainty, options, and their
   consequences.

Repair has its own attempt count, elapsed time, and cost budget. Failure of a
repair node does not recursively create unbounded repair agents.

### A turn that stalls or goes round in circles

A turn that never ends gives no event to react to, so the runtime looks at
every running turn instead, every 30 seconds.

- **Signs of life.** A turn is alive while its agent says anything, and, while
  one of its tools runs, while its processes use CPU, so a long build or test
  run isn't taken for a stall. With no tool running, CPU doesn't count: the
  agent is waiting on its model, which says so as it goes, and what it left
  running in the background, such as a dev server, isn't the turn at work.
  A turn waiting on the person is neither stalled nor at work. A look that
  comes long after the last one means the machine slept, and the silence
  doesn't count.
- **The ladder.** After 10 minutes with no sign of life (20 while a tool such
  as a command runs), the turn is stopped and the agent told to carry on,
  naming the command that held it up. Stalled again, or not stopping when
  asked, the agent is started afresh on the thread, briefed from it. Stalled
  once more, the person is asked. Each rung says so in the thread.
- **Going round in circles.** The same tool call to the same end, three times
  failing or four however it went, or two calls taking turns, gets the agent
  told to try another way; doing it again, the person is asked. A call is the
  same as another by its command, or by its whole input and what its diffs
  change, never by its title: an agent titles every edit to a file alike, and
  Claude Code leaves an edit's text out of its input for Althar, so only the
  diff tells two edits apart. A diff's change is kept as a digest, not its text.
- **A budget.** A step's agents may work 6 hours, or take 40 turns, since the
  person last said anything on the thread or the step began. Past that, the
  person is asked whether it carries on.
- **The agent's own limits.** A turn cut off at the agent's output or step
  limit carries on where it was, a few times, before the step is reminded to
  report. A refusal goes to the person at once.
- **A step without its report.** A turn that ends without the step's report
  (`finish_step`, or a review's `report_review`) gets the agent reminded once:
  report, or say what blocks it, and say so where the tool isn't among its
  tools. Ending again without it, the step goes by itself to the best model
  of another agent that is free, by the rules a usage limit hands work on by
  (room, a plan, a review away from the lead's maker), briefed from the
  thread so far; the thread says who missed and who takes over, and the
  workspace counts it as something Althar dealt with. Only with no other agent
  free, or handed on for this once already in the step's round, is the
  person asked, the call saying it was handed on. An automation's run goes
  the same way. Each miss is in the record (`node_attempt.no_report`, by
  agent and model), and a week's count is beside each model in list_models
  and in the pickers, so a model that keeps missing can be left out.
- **A turn that did nothing.** A turn that ended having used no tokens and
  said nothing never reached the agent's model: Claude Code's turns end so
  while another of its processes renews the sign-in they share, as an agent
  started when Althar starts, after a gap longer than the sign-in lasts, may
  find. That is no step left unreported: a minute later, unless another turn
  came or waits meanwhile, the agent is told to carry on, up to three such
  turns in a row, before it counts as stalled and the person is asked. A
  quick task's round, which may only have been asked something, is told to
  carry on with what it was last asked, and no report is asked for (ADR-034).
  Carrying on assumes the agent keeps what it was given in the turns that did
  nothing, as Claude Code keeps them in its transcript, and reads them with
  the next; it isn't given them again.

On a step, asking the person is a call with what Althar tried; elsewhere, such
as the coordinator's thread, the thread says why. An agent that stalled even
after a fresh start is stopped. One that went round in circles or ran past its
budget only has its turn stopped, and keeps what it knows for whatever the
person says, or for carrying on.
Stopping an agent never waits on it for ever: one that doesn't end its turn
when asked is stopped with its process.

### Unknown external effect

The hardest case is not a known failure; it is a lost response after an
external mutation may have succeeded.

The node becomes `uncertain`. Before retry:

1. use provider request/idempotency identifiers;
2. query current external state;
3. compare expected pre/postconditions;
4. store the reconciliation evidence;
5. confirm success, safely retry, compensate, or ask a human.

Never automatically repeat a non-idempotent deploy, message, merge, payment,
issue transition, or destructive Git action merely because the client timed
out.

## Compensation

Compensation is not rollback.

- A published comment may be edited or followed up, but history may remain.
- A merged PR may require a revert, not an “unmerge”.
- A deployed version may be rolled forward or back under a new deployment.
- A created branch may be deleted only if ownership and head digest still
  match.

Each integration node declares whether compensation exists, what authority it
requires, and which confirmation proves it applies. Compensation attempts are
first-class history.

## Workflow upgrades

Workflow versions are immutable.

- New runs select the latest allowed version by project policy.
- Active runs stay pinned to their materialized version and graph revision.
- Security policy may block new scheduling on a vulnerable version without
  rewriting completed history.
- Migrating an active execution is an explicit command at a declared safe
  checkpoint.
- A migration records source/target versions, state mapping, validation,
  decision, and rollback limitations.
- Deleting a definition hides it from new selection but retains all referenced
  versions.

Provider, connector, MCP, and skill versions are independently snapshotted.
“Workflow v4” alone is insufficient for reproducibility.

## Chat input, steering, and interruption

User input is an external event to the active workflow, not an unstructured
side channel.

An agent node may accept steering if its contract declares it. The durable
thread queue determines ordering even when a provider offers native live
steering.

For `interrupt_and_continue`:

1. persist the input and `InterruptRequested` event;
2. acknowledge acceptance to the client;
3. request provider-native interruption or stop at the next safe boundary;
4. fence further writes from the interrupted turn if replacement is required;
5. record partial outputs and possible external effects;
6. materialize the next delivery with the original unfinished obligations plus
   the interrupting message;
7. continue the same task/run unless the user explicitly cancels or supersedes
   it.

This is not failure-retry: the user intentionally changed information or
priority. It is also not cancellation: prior work remains part of the workflow.

If input affects a pending graph node, the controller may create a
`GraphPatchProposal`. It cannot mutate completed nodes or hide already-exercised
authority.

## Task lead, steps, and the task thread

Decided in conversation on 2026-09-26; revisit once the harness runs real
workflows.

**The lead is the implementer.** Each task has one lead: the main execution
agent, chosen per task, and the one the user talks to. It triages, plans, and
implements in its own agent nodes. There is no separate manager agent between
the coordinator and the work.

**Other agents run as steps.** Review, security audit, and similar nodes run
other agents, which may be other models. A step is Althar's, not the lead's:
it is a node in the execution graph. An agent's own sub-agents (ACP child
sessions) stay inside that agent's node and are not graph nodes.

**Steps report back; they do not write into the task thread.** The task thread
is the conversation between the user and the lead. A step appears there as one
line: started, running, then its typed result. Only three things from a step
break into the thread:

- an attention request (permission or question), labelled with its step;
- a failure that stops the graph after the repair ladder;
- an artifact the user needs to read.

The step's full session remains readable from its own thread.

**Anyone can be talked to.** The main composer always addresses the lead.
Opening a step's thread lets the user steer that step directly, if its contract
accepts steering. A step has one thread per step name within an execution, not
one per loop iteration, so a reviewer keeps its thread, and can keep its
session, across review rounds and check its own earlier findings. The task thread records the steer as one line. Talking to an
agent's own sub-agents goes through that agent.

**Redirecting.** Input to the lead during its own node is ordinary
`interrupt_and_continue`. If the new direction affects pending nodes, the lead
emits a `GraphPatchProposal`. A step made obsolete by the redirect has its
attempt cancelled. The cancelled attempt stays visible in the graph; there is no
"cancel node". A compensation node appears only if an external effect must be
reduced.

**Graph changes need as little attention as possible.** A validated patch
within the run's existing authority and budget commits immediately, and the
thread shows a one-line summary. Undo is available only for a short window
(10 seconds in the prototype). Nodes the patch adds are held until the window
closes, so undoing costs nothing. After that the revision stands, and a
different graph is a new request to the lead. A patch that expands authority or
budget waits as an attention request, and its proposed nodes render as pending
until then. Open: whether a cancellation inside the patch is also held.

**Correcting a step with context it lacked.** A review finding can be wrong
because the reviewer lacked business context (a decision made offline, say).
Findings are individual items in the review's typed output. By default the
lead settles them itself: it fixes what holds, and sets aside what doesn't with
a reason (for example, it contradicts the task's spec). Each is recorded
against the finding. A finding reaches the user only when the lead cannot
settle it, for example when reviewers disagree and nothing on the task decides
between them. A project setting can instead show every finding before the lead
acts. A third mode, which asks less as the user agrees with the lead's calls, is
an open idea. The user can still dismiss any finding, with or without a reason,
on the finding or by telling the lead. A dismissal is a `Decision` that the lead
receives. With a reason, it is also a candidate `KnowledgeClaim`, so later
reviewers get the context.

**Permissions are answered below the user where possible.** Althar is the
ACP client that answers `session/request_permission`, and every session starts
in a mode that asks, so it can answer from policy before anything reaches a
person ([03](03-agent-runtime-and-auth.md), Permission routing).

With **The coordinator decides** selected, the coordinator answers requests
outside the explicit always-ask and never rules in a fresh session, after
routine reads, searches and own-file edits pass through without a judgment
([ADR-019](../decisions/what-agents-may-do.md#ask-about-more-and-the-coordinator-decides)). The project's
allow rules answer before it: what one covers is let through by the rule,
with no judgment, and a call the coordinator leaves to the person offers Allow
always, so the next one needs no judgment either
([ADR-018](../decisions/what-agents-may-do.md#the-persons-rules)). It uses the
coordinator's agent and model, with the task's recent context, only where the
registry has verified settings that remove its tools (currently Claude Code).
Other agents fall back to the person. At most two judgments run at once, and
none waits for the coordinator's conversation to become idle. Readers
remain read-only. Invalid, uncertain, failed or timed-out judgments go to the
person. Each answer records its reason, cost when reported, token usage and
latency; the thread shows who decided, and the workspace counts coordinator answers.

Existing modes remain: allow what no rule keeps, ask the person, or allow
everything subject to never rules ([ADR-013](../decisions/what-agents-may-do.md#the-persons-rules)).
Existing projects keep their mode. The project's rules are checked again before
a coordinator decision is committed, so a rule changed while it thinks wins,
an allow rule kept meanwhile included.

**Usage limits pause an account, not an agent.** A limit belongs to one of an
agent's accounts ([ADR-012](../decisions/agents.md#accounts)),
so it pauses every node running on that account at once: the lead, any steps,
and their sub-agents. The agent's other accounts carry on. How Althar
detects a limit is in [03](03-agent-runtime-and-auth.md), Usage limits.

**Before a limit is reached, new work steers by the plans' windows** as last
read ([03](03-agent-runtime-and-auth.md), Usage limits). Work starts on the
account with the most room where the project rotates through an agent's
accounts, room for the model it runs where that model has a window of its own
(Opus's week), and a conversation keeps its account unless it is nearly out
(under 5% of its tightest window): a session kept for a new step, as the lead
for its fixes or the reviewer for a later round, goes on on another of its
agent's accounts that has room. A new step whose agent is nearly out on
every account it could run on goes by the project's rule as if it were out,
the lead's fixes after a review and a review that waited for a place
included: moved
to an agent with room (or, with none, started on what is left), held until
the reset, or asked about, with the agent itself among the ways on; the
thread says why ("Codex has 3% of its five-hour limit left, until 14:00, so
Claude Code takes the review instead, on Sonnet 5.5"). A step already running
is never stopped for it. The coordinator's `list_models` says each model's
room, so it plans with it, and leaves out a way to a model with nothing left
as last read, as it does an account out.

A plan says so before it starts. Where a step's agent has under 10% left on
every account it could run on here (`SHORT`, `Limits.short`), or is out, the
plan's card says under that step what is left, until when, and what the
project's rule then does, and `propose_plan`'s answer tells the coordinator
the same, so it can ask the person or choose another model. It is only a
warning: the plan counts down and starts as it would have, and where a step
goes is still decided as it starts, under 5%. It goes by the readings Althar
has, starting none and no sign-in check, and says nothing of an agent with an
account whose usage isn't read.

Under the default project rule, the paused work moves on, in this order:
1. the same agent's next account that the project allows;
2. the best free model on a plan, carrying its account and model together.

Free routes must be signed in, allowed, unblocked and have usage left. A
subscription on the model's provider counts even when the account otherwise
pays per use; session startup uses the same rule. First comes the
model the work was on, through another agent with room (one model whatever
agent offers it, by the model list's id or its name); only where none has
room does it go to another model, which the thread's line says. Then
prefer models from a different maker than the other step, keeping review
cross-maker whenever possible. Then prefer models not nearly out. Within
five score points of the strongest model in that class, prefer a known
other maker than the one being replaced, then higher score, then the plan's
or person's recent choice. Strength uses the same Artificial Analysis
coding, agentic and intelligence scores as `list_models`. Unknown scores
and makers do not outrank substantially stronger scored models. An agent
with only its own default is eligible unless that default is blocked.

Either way the new session takes the work over from a brief in the same
folder (03, Switching model or agent): the step's brief, commit subjects,
changes and recent thread. The thread shows one line per move naming the
agent, model and reason; a same-maker review fallback is said as such, not
as an agent reviewing its own work. The replacement finishes the current
step even if the original account resets meanwhile. At the next step the
planned lead returns if it has room. Under the wait rule, or where nothing else was free to move it to, the
work is held until the reset, and the thread says which it was. An account
marked out is back before its reset when it shows it works: a reading of its
plan taken after the limit with room in every window, or a turn that completed
on it after (`Limits.outOf`, the one rule the model list, picking an account,
the pickers and the cards go by); a step held for it goes on at once then, not
at the reset, and the model list asks an out account's plan again before it
leaves its models out. A held step
keeps who could take it over, so the task offers them while it waits, without
asking: the person can move it to one (as answering the call below would; a
lead's step waits its turn for a place among the agents at work, as work
under way), keep waiting, or skip a review. Moving it ends the hold, so the
reset brings nothing back. A review held so has no reviewer at it, so changing
its reviewer moves it too, at once and the same way (`changeTeam`, through
`handOverHeld`), from the Change the team dialog, `change_lead` or
`change_part`; the coordinator's `answer_stuck_step` hands on any held step.
Whichever comes first, the change, Hand over or the reset, has the round, so
there is one review; a change that comes after waits for the next round. The
one named may be out too: the round is then held for its own limit, and says
so. Under the ask
rule, or when the agent didn't say when it resets, the work needs the person:
an attention request names whose limit it is, when it resets, and each
account that could take the work over, with the model it would run. The
window marks which of them are free as it asks. The person moves the work to
one, waits for the reset, or, where the reset isn't known, tries the agent
again. Each task the limit paused asks once.

**Typed step results.** Each step type declares its output schema, for example:

- a review returns a verdict (`pass`, `changes_requested`, `blocked`), a list of
  findings (severity, location, claim, confidence), and a one-line summary;
- implementation returns changed files, tests run with outcomes, and a summary.

The thread's collapsed step line, graph routing, the lead's input, and
per-finding dismissal all read the same typed result, not prose.

**Built-in step types and review instructions.** Althar ships a small set of
default step types with fixed output schemas. Review is the first, and may be
the only one in v1. Users do not change a built-in type's output shape. They
steer how it works with per-project instructions: a Markdown file in the repo
(for review, `.althar/review.md`) that every reviewer receives with its
prompt. Accepted dismissals are appended to that file under a heading for
context reviewers miss, each with its source task. That way the correction is
reviewable in a diff and travels with the repo, not only in the knowledge
store. Open question: whether that append waits for the knowledge candidate to
be accepted or happens at dismissal. It leans toward waiting, with the file
showing the pending line in the meantime.

**Parallelism in v1 is read-only.** The first fan-out is parallel review:
several reviewers, possibly on different models, feeding an aggregation step.
That step merges duplicate findings and reports agreement, then joins under the
default all-required policy. Disagreement a rule cannot settle becomes an
attention request. Parallel writers wait for per-branch folders and an
explicit merge or select step.

**Lead recommendation.** The coordinator ([04](04-coordinator.md)) recommends
a lead model per task, never an agent: an agent is only a way to a model
([ADR-015](../decisions/agents.md#how-models-are-picked)). It
weighs the kind of work, each model's scores, past outcomes on similar tasks,
runtime availability and usage limits, and cost. The user can override it. The recommendation and
its reasons are recorded on the task.

## Implementing, verifying, and reviewing

**The lead keeps its session across its nodes.** Implementing and settling
findings are turns in one provider session, so the lead remembers why it made
a change. A new session starts only on a switch, after a crash when the
session can't be loaded, or when its context is full. One provider session can
therefore span several node attempts.

**Verification runs the project's own checks, with no agent.** A verification
node runs the project's check command in the task's folder after the lead
changes code. Later steps, such as review, receive its result.

**Review and settling loop, within a bound.** After a review, the lead settles
the findings. If settling changed code, verification and review run again, up
to a bound (3 rounds unless Settings' Tasks say 1, 2 or 5). Past the bound, with changes no review has
read, Settings' "When rounds run out" decides. By default the task goes on to its ending once the lead has settled every
finding (fixed, or set aside with a reason); a finding left open makes it Stuck, as "Ask me" does for any task out of
rounds. A task that goes on says in its thread and its pull request that the last fixes weren't reviewed, and carries no
review seal; merging stays the person's word.

**A later review round builds on the earlier ones.** The reviewer in round 2
or later is briefed on every earlier round: its findings, and how each was
settled, with the lead's response (what it changed, or why it set the finding
aside) and any person's decision. The reviewer checks that fixes hold, and does
not raise a finding the lead set aside or a person dismissed again unless it
has new evidence; then it says which earlier finding it repeats, and why the
evidence is new. Because the reviewer's thread spans rounds, it may also keep
its session, but the brief carries the lead's responses either way.

**Reviewers are read-only.** A reviewer works in the task's folder but may
run only read-only commands (diff, search, log). Running tests belongs to
verification: tests write caches and snapshots into the folder, and would
duplicate it.

**The default reviewer** follows the person's preferences first (GPT-6.1
Sol or Terra, with DeepSeek V4.1 Flash on OpenCode Go as the backup, never
Luna); within them, a model from a different maker than the lead's when one
can be used, picked by what the review needs
([how models are picked](../decisions/agents.md#how-models-are-picked)). The plan shows the
choice, and it can be changed. If the lead and reviewer end up the same model,
the thread says so quietly.

The MVP runs these as one fixed graph ([MVP plan](../plans/mvp.md)).

## Concurrency and joins

Fan-out declares:

- source collection artifact and immutable digest;
- maximum item count;
- maximum active children;
- stable child key/idempotency;
- per-child and aggregate budgets;
- cancellation propagation.

Join policy declares:

- all, any, quorum, or allow-partial;
- behavior on skipped/cancelled/failed/uncertain children;
- timeout;
- whether late results are ignored, recorded, or incorporated through a new
  graph revision.

Default to **all required, fail closed**. Partial completion is a product
decision visible in the graph, never an accidental consequence of promises or
process races.

## Cancellation

Cancellation has scopes:

- node attempt;
- branch/subworkflow;
- run attempt;
- task.

The command records target, actor, reason, and propagation policy. It:

1. prevents new admissions in scope;
2. requests cooperative provider/tool cancellation;
3. terminates owned processes after a bounded period;
4. records uncertain external effects;
5. schedules required compensation or cleanup;
6. leaves historical facts and artifacts intact.

Interrupting a chat turn is not any of these cancellation scopes.

## Edge-case matrix

| Edge case | Required behavior |
|---|---|
| Runtime crashes before process start | Admission exists; safe retry creates/continues attempt according to start receipt |
| Runtime crashes after process start but before PID/session commit | Reconcile owned process/session; do not launch duplicate |
| Provider emits duplicate/out-of-order events | Deduplicate by provider sequence/adapter receipt; reject impossible transition |
| User input arrives during completion | Transactional sequence decides inclusion in next delivery; never drop |
| Multiple interrupts arrive | Preserve arrival order and one active controller |
| Skill is revoked mid-run | Stop new nodes using it; active node follows security policy; snapshot remains historical |
| Credential expires mid-node | Pause/reconcile; reauth never silently changes principal |
| Integration connection is revoked | No new calls; reconcile pending effects and retain evidence |
| Repository moves after preflight | Fail before action or use already-prepared managed folder |
| Fan-out partially succeeds | Apply declared join/compensation policy; show per-child outcomes |
| Join times out | Durable timeout outcome; do not forget late external effects |
| Graph patch races another patch | Expected revision conflict; regenerate proposal |
| App upgrades during run | Active execution remains on supported pinned semantics or pauses for explicit migration |
| Definition/skill deleted | Historical content-addressed snapshot remains readable |
| Verification contradicts agent claim | Verification observation wins for workflow routing; retain both |
| Cancellation cannot confirm process death | Mark uncertain and require reconciliation |
| User redirects the lead while a later step is pending | Interrupt and continue; lead proposes a patch for pending nodes; obsolete attempts are cancelled, not deleted |
| User messages the lead while another agent's step runs | Lead answers without disturbing the step; forwards a steer or cancels the attempt only if the message concerns it |
| Review finding rests on missing business context | User dismisses the finding with a reason; the decision reaches the lead and is a knowledge candidate |
| Lead's runtime hits a usage limit mid-node | Attempt interrupted; a new attempt on another agent takes over from a brief, in the same folder |
| User switches the lead to another agent mid-task | The current session is superseded; a new attempt on the new agent takes over everything from a brief |
| Parallel reviewers disagree | Aggregation reports the disagreement; a rule settles it or it becomes an attention request |

## Authoring model

The source of truth is a versioned, reviewable workflow definition with typed
nodes and policies. The UI must be able to show:

- nodes and current attempts;
- input/output artifact links;
- why a node is ready, blocked, or skipped;
- provider, skills, tools, repositories, and authority used;
- retry/repair lineage;
- graph revisions and patches.

A visual or natural-language editor, if provided, edits this semantic model. It
produces a definition diff rather than mutating an active execution. Before a
new immutable version is published, the user can inspect node contracts,
authority, budget, failure behavior, and compensation.

The viewer is architecturally required because execution must be explainable.
An editor is optional. Spatial graph arrangement must never substitute for
complete execution semantics.

## Relationship to existing workflow systems

### LangGraph

LangGraph is the closest match for dynamic agent graphs, checkpointing,
interrupts, retries, and command-based routing. It could later implement
agent-owned subgraphs. It does not supply Althar's project/repository
authority, integration reconciliation, skill policy, multi-repository
folders, or product record.

Recommendation: borrow semantics and keep an engine port. Do not introduce it
into the MVP unless the fixed workflow proves custom checkpointing would exceed
the small kernel.

### Temporal

Temporal is excellent for durable, deterministic, long-running workflows,
activities, timers, retries, and versioned workers. It is operationally and
conceptually heavy for an offline desktop MVP and does not define agent,
repository, skill, or approval semantics.

Recommendation: do not embed it locally. Keep node activities and history
clean enough that a future cloud execution engine could use it.

### OpenAI Agents SDK

The SDK is useful inside agent nodes for tool-based specialization and
handoffs. It is not a durable cross-run workflow authority.

### Archon

Archon is useful product prior art for YAML DAGs, approvals, loops, bash/script
nodes, MCP, skills, and visual workflow ambitions. Its existence supports the
need, not the correctness of any specific execution model. A builder or fixture
can look convincing before version migration, unknown external effects,
fencing, and deterministic repair are solved.

Recommendation: learn from its authoring surface and failure reports; do not
adopt its YAML or visual builder as Althar's substrate.

### Restate and similar durable execution systems

These may be valuable cloud implementations when the product has real
long-running service workflows. As with Temporal, hide them behind a workflow
execution port rather than leaking their object model into Althar's domain.

## Verification gates

- Restart at every node transition produces one valid outcome.
- A retry never erases or reuses an attempt.
- A stale controller cannot advance a node.
- Duplicate events and commands are idempotent.
- A non-idempotent unknown external effect is reconciled before retry.
- A graph patch cannot change running/completed nodes.
- Authority and budget expansion requires fresh policy evaluation.
- Every fan-out and loop reaches a configured bound.
- Join semantics are tested for success, failure, skip, cancel, timeout, and
  late completion.
- Workflow updates do not change active executions.
- An interrupted chat turn acknowledges the interrupt and continues prior
  unfinished work with the new input.
- Cancellation, interruption, supersession, and retry remain distinct facts.

## References

- [LangGraph: Thinking in LangGraph](https://docs.langchain.com/oss/javascript/langgraph/thinking-in-langgraph)
- [Temporal workflow definition](https://docs.temporal.io/workflow-definition)
- [OpenAI Agents SDK orchestration](https://developers.openai.com/api/docs/guides/agents/orchestration)
- [Archon repository](https://github.com/coleam00/Archon)
- [Archon workflow authoring](https://archon.diy/guides/authoring-workflows/)
- [Restate service concepts](https://docs.restate.dev/concepts/services/)
