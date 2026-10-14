# OpenSpec in Althar: adoption, lifecycle, and repository guardrails

**Status:** Assessment and proposed design; implementation is deferred until
the newest Althar lands.

**Research snapshot:** 2026-10-14. OpenSpec `main` was fetched at
`90c95c2a235e0d4088006a879c19cd1febff2a9e`. Althar `upstream/main` was fetched
at `818df85e35ce4aa704334ffd846878750a30702c`. This task branch starts at
`83e6a4ab0b2ffd6ac9d583d69517a70b9b16510f`, 72 commits behind that Althar
snapshot. This design follows the fetched Althar architecture; implementation
must be reconciled with the newer edition when it lands. A final live-ref
check found both upstream refs still at these hashes, so no upstream movement
was observed during this task.

## Recommendation

Treat OpenSpec as an optional, project-scoped format and workflow for durable
change proposals, behavioral requirements, technical design, and an
implementation checklist. Althar remains authoritative for task identity,
execution, permissions, verification, review, rounds, and publication.

OpenSpec is **off by default**. Do not initialize a project, run `openspec
update`, or create or archive OpenSpec artifacts in a user's repository unless
the person explicitly enables repository-backed OpenSpec files for that
project and selects the repository. OpenSpec-generated skill files also need
the separate skill-file opt-in; otherwise keep those outputs Althar-managed.
Enabling OpenSpec alone must never materialize, commit, or publish skill
files.

When OpenSpec is enabled without repository-backed files, keep its artifacts
in Althar-owned project storage. The upstream standalone-store feature is a
possible implementation aid, but it is Beta today and must not be a required
foundation. Read an existing repository's OpenSpec content without changing
it when the person chooses read-only adoption.

## OpenSpec today

OpenSpec is a CLI plus assistant-driven workflows. Its current OPSX core
profile includes `explore`, `propose`, `apply`, `update`, `sync`, and
`archive`. The assistant drafts and revises artifacts; the CLI supplies
scaffolding, artifact instructions, status, validation, and lifecycle
operations. The usual path is fluid rather than a mandatory waterfall:

1. A **proposal** captures the reason, scope, and intended change.
2. **Delta specs** state behavior being added, modified, or removed, with
   concrete scenarios. They amend the current specs rather than restating
   unchanged behavior.
3. **Design** records the technical approach and decisions.
4. **Tasks** are a concrete implementation checklist. In the built-in
   `spec-driven` schema, proposal precedes both specs and design; specs and
   design can be created in either order, and tasks depend on both.
5. **Apply** implements the checklist and records its progress. Artifacts may
   be updated as implementation teaches the team more.
6. **Archive** merges the deltas into the main specs and moves the change folder
   into the archive. `sync` can merge the specs before archive. `verify` is in
   the expanded workflow set, not the default core set.

The usual repository layout is `openspec/specs/` for current behavior and
`openspec/changes/<change>/` for a proposal, delta specs, design, tasks, and
optional metadata. `openspec init` also configures selected agent integrations
and creates their command, skill, and instruction files. `openspec update`
regenerates those integration files after CLI/profile changes. These commands
therefore have a broader write footprint than `openspec/` alone.

OpenSpec also documents standalone planning **stores** selected with
`--store`. They keep the familiar `openspec/` shape in a separate planning
repository, which is useful for cross-repository plans. The current store,
reference, and workset surfaces are explicitly Beta. Store commands do not
clone, fetch, or push; Git sharing is a separate action. Althar should pin and
validate any CLI version it adopts and should not depend on Beta store behavior
without a separate compatibility decision.

Sources at the fetched revision:

- [Concepts and artifact model](https://github.com/Fission-AI/OpenSpec/blob/90c95c2a235e0d4088006a879c19cd1febff2a9e/docs/concepts.md)
- [Workflows](https://github.com/Fission-AI/OpenSpec/blob/90c95c2a235e0d4088006a879c19cd1febff2a9e/docs/workflows.md)
- [CLI reference: init, update, stores, status, archive](https://github.com/Fission-AI/OpenSpec/blob/90c95c2a235e0d4088006a879c19cd1febff2a9e/docs/cli.md)
- [Machine-readable agent contract](https://github.com/Fission-AI/OpenSpec/blob/90c95c2a235e0d4088006a879c19cd1febff2a9e/docs/agent-contract.md)
- [Beta stores guide](https://github.com/Fission-AI/OpenSpec/blob/90c95c2a235e0d4088006a879c19cd1febff2a9e/docs/stores-beta/user-guide.md)

## Fit with Althar

The fetched Althar main describes a project coordinator that drafts tasks and
plans but is read-only with respect to repositories. A task has one lead and a
durable workflow; verification and review are Althar steps, with a bounded
review/settling loop. A task can have later rounds without replacing its
history. Projects can bind multiple repositories. The project model already
retains artifacts and evidence, and the skills architecture already calls for
versioned skill bindings delivered as a run-level bundle or read-only overlay,
not copied into each repository.

That makes the responsibilities clear:

| OpenSpec concern | Althar counterpart |
|---|---|
| Proposal, delta specs, and design | Durable planning artifacts attached to a project change and its task; revisions remain visible |
| `tasks.md` checklist | Lead's implementation input and progress record; Althar's node attempts remain execution truth |
| Apply | The task lead's implementation step in the task worktree |
| Verify and review | Althar verification and review nodes, including its existing review rounds |
| Update | A visible revision to the accepted planning artifacts; scope or authority expansions return through Althar's existing decision path |
| Sync and archive | A finalization operation on the selected OpenSpec store or repository, gated as a write |

OpenSpec should not become a second workflow engine, task database, or source
of permission decisions. Do not translate each checkbox into a new Althar
task or graph node in the first version. Start with one OpenSpec change linked
to one Althar task/run stream; the checklist is work inside that task. A
multi-repository project needs an explicit planning home (Althar-managed
storage or one selected repository). Splitting one OpenSpec change across
multiple task leads should wait for project-level grouping semantics.

Althar's repository conventions today are `docs/plans/` for temporary plans,
`docs/decisions/` for durable decisions, and `docs/open-questions.md` for
unsettled questions. The fetched Althar main has no root `openspec/` directory.
OpenSpec should not silently replace these conventions, and the absence of an
OpenSpec root is not consent to create one.

## Proposed Althar lifecycle

1. **Adoption.** Each project starts with OpenSpec disabled. The person may
   enable read-only use of existing OpenSpec content, Althar-managed
   OpenSpec artifacts, or repository-backed OpenSpec artifacts. Repository
   mode must name the repository binding it may affect. For a project with
   several repositories, consent to one is not consent to the others.
2. **Draft.** The coordinator reads project context and selected existing
   specs, then asks Althar to persist a proposed change in the project record
   (or the explicitly selected planning store). It never writes repository
   files. Proposal, specs, design, and tasks are presented with their
   dependency/status and revision, following the selected OpenSpec schema.
3. **Review and plan.** The launch card presents the change artifacts beside
   Althar's lead, verification, review, and ending plan. Require the selected
   OpenSpec artifacts to be ready before the existing plan can start, and use
   the card's current hold/change/start behavior rather than adding a second
   approval flow. The lead receives a pinned artifact snapshot and source
   revision/hash, so a later edit cannot silently change what it is applying.
4. **Apply.** The lead works the checklist in its task worktree. Althar records
   step attempts, checks, findings, messages, and rounds as it does today.
   Reviewers see the implemented change and OpenSpec artifacts read-only.
   If implementation requires a changed requirement or material scope,
   update the artifacts as a new revision and show the change in the task
   record before continuing.
5. **Finalize.** Validate the artifacts and task completion. In
   repository-backed mode, sync/archive on the task branch before the final
   review and first publication so the code, updated specs, and archived
   change travel together in the normal diff. In Althar-managed mode, archive
   in Althar's selected store and leave the user's repository untouched.
   Do not archive automatically just because a task or review round ended;
   finalization must be an explicit part of the accepted OpenSpec workflow.
6. **Publish and continue.** Repository-backed artifact files can reach a
   remote only through the project's normal task publication path and only
   while the opt-in remains enabled for that repository. The initial
   publication follows the accepted task plan; later pushes keep Althar's
   existing Push action and head checks. This setting does not change merge
   controls. Follow-up rounds re-use the archived change reference and do not
   silently create or publish another OpenSpec change.

The first Althar adapter should use OpenSpec's structured CLI surfaces for
status, instructions, and validation where practical, rather than relying on
one provider's slash-command or skill syntax. Pin the CLI version and record
it with each artifact snapshot. Build Althar's agent-facing instructions from
the OpenSpec contract and the selected skill snapshot so each supported
harness receives the same task. Do not run `init` or `update` against a user
repository as an implicit prerequisite.

## Repository guardrail: explicit opt-in

Use independent, project-scoped settings, both defaulting off:

- **OpenSpec files in repositories:** `off` by default; when enabled, the
  person selects which repository binding may receive them. Althar-managed or
  read-only modes do not grant repository writes.
- **Skill files in repositories:** `off` by default and separate from
  OpenSpec. Installing or resolving a skill does not enable copying it into a
  repository. Prefer the existing run-level skill delivery design.

Enabling repository mode is a recorded, durable opt-in for the selected
project/repository and file family. A one-time conversational request may
authorize one named operation, but must not silently change the project's
default. The setting is versioned; each task run records the policy revision
it used.

The guard must cover the complete write path:

- **File writes:** gate OpenSpec authoring, `init`, `update`, `sync`,
  `archive`, and generated non-skill OpenSpec commands/instructions with the
  OpenSpec opt-in. Skill output generated by OpenSpec `init`/`update` requires
  both the OpenSpec and skill-file opt-ins. Other skill install/update/copy
  requires the skill-file opt-in. If a required opt-in is off, omit the
  output or deliver it through Althar-managed run instructions. Use an
  Althar-owned store when repository mode is off. Do not rely on the prompt or
  a filtered command-name list:
  Althar's current rules documentation acknowledges that writes performed
  inside some agent sandboxes do not reach its command-rule evaluator. Before
  repository mode ships, prove that the selected agent's filesystem boundary
  can deny protected paths for shell and tool writes, or keep those writes
  outside its repository workspace and materialize them only through a
  guarded Althar operation.
- **Path inventory:** treat `openspec/**` and every selected OpenSpec
  integration output as protected, including provider-specific command,
  skill, and instruction files. Resolve the actual output paths before
  mutation; do not assume all generated content lives below `openspec/` or
  overwrite an existing user-authored instruction file without showing the
  conflict. Use a separate protected path family for installed skills such as
  `.agents/skills/**` and harness-specific skill directories. A generated
  path classified as both OpenSpec output and a skill requires both opt-ins.
- **Commit:** before accepting a task commit or Althar-created commit, inspect
  the changed paths against the applicable opt-ins and repository binding.
  Refuse a commit that adds, edits, moves, or deletes a protected file when
  its required opt-in is off; a generated skill path requires both opt-ins.
  Report the exact paths. Unchanged files already present in the base are not
  a violation. If an agent can invoke Git inside its sandbox, enforce the
  same boundary there; a scan before Althar records or publishes the commit is
  only a backstop, not a replacement for denying the write.
- **Push/publication:** repeat the same check against the exact commits and
  repository head shown in the push/PR action. A generated skill path can be
  published only while both opt-ins remain enabled for that repository. If
  either required setting was disabled or its target changed after the run
  began, pause and show the protected-file diff. Never let a broad `git add`,
  cherry-pick, archive, or follow-up round bypass the gate. Repository opt-in
  does not authorize force push, merge, or any other action beyond the
  existing project policy and user action.
- **Audit and recovery:** record who enabled the setting, its target, policy
  revision, CLI/skill version and hashes, paths written, and resulting commit
  or publication receipt. A failed or partial archive must report what
  changed and provide a recoverable diff; do not blindly retry a potentially
  partial filesystem operation.

This needs a path-aware write boundary, not only a pre-push scan. A scan is a
useful backstop against accidental staging or publication, but cannot satisfy
the promise if an agent was already allowed to write the protected file into
the repository worktree.

## Staged implementation outline

1. **Rebase the assessment onto the newest Althar.** Reconcile these choices
   with the fetched `upstream/main` changes and the final landed architecture;
   confirm current project rules, task rounds, skills, and publication APIs.
2. **Adoption and read-only compatibility.** Add the default-off project
   setting and repository target model. Detect/read existing OpenSpec roots
   without initializing, updating, or rewriting them. Pin a supported OpenSpec
   CLI version and validate upstream's JSON contract against Althar fixtures.
3. **Althar-managed planning.** Persist versioned OpenSpec artifacts and link
   one change to one Althar task. Let the coordinator draft, the user review
   through the task plan, and the lead apply the pinned tasks. Use Althar's
   verification/review loop; record status and archive independently from task
   lifecycle. Decide whether the upstream Beta store is stable enough before
   using it as the backing store.
4. **Hard repository guard.** Prove protected-path denial for agent writes,
   CLI writes, commits, archive/sync, and every publication path across the
   supported harnesses. OpenSpec-generated skill paths require both opt-ins
   at every boundary. Add path previews, policy-revision checks, audit
   records, and recovery behavior before exposing repository mode. Off-by-
   default must pass the same scenarios in Althar-managed and repo worktrees.
5. **Explicit repository-backed mode.** Materialize the selected artifacts
   on the selected task branch, finalize them before the final review, show
   them in the normal diff, and pass them through only the existing commit and
   push gates. Start with one repository per OpenSpec change.
6. **Skill parity and rollout.** Deliver OpenSpec guidance and other skills
   through Althar's versioned, adapter-neutral run snapshot. Keep repository
   skill writes separately off; only consider them later as an independent
   explicit opt-in after the same path protections are proven.

## Open questions

- Does enabling OpenSpec mean Althar-managed artifacts by default, or should
  the person also choose a storage mode during adoption?
- Should read-only discovery of an existing `openspec/` be automatic, or
  require explicit project adoption even though it does not write files?
- Should an Althar-managed store use OpenSpec's current Beta standalone-store
  feature, a stable local directory/CLI root, or Althar's own artifact records
  with OpenSpec-compatible import/export?
- For multi-repository projects, is the planning home a selected source repo,
  a separate planning repository, or Althar-managed storage? How should the
  published plan relate to several code PRs?
- Is one OpenSpec change to one Althar task sufficient for v1, or does Althar
  need a parent/grouping record for several task leads?
- Should repository-backed archive be part of the task branch before review
  (so the PR has final specs), or should it be a separate person-triggered
  commit after implementation? Upstream's archive updates specs and moves the
  change, so this affects the review and PR contract.
- Which generated OpenSpec integration files should Althar own, and which
  should be delivered by its common skill system without materialization?
- What path-level filesystem enforcement is available in every supported
  agent runtime? If any harness cannot deny protected paths inside its
  workspace, repository-backed mode must remain unavailable there until it
  can.
- When a project opts out after artifacts were written, should Althar retain
  them in its store, offer a reviewed removal commit, or leave repository
  cleanup entirely to the person?

## Althar sources consulted

These links pin the fetched Althar snapshot because this task branch predates
it:

- [Project model](https://github.com/AltharIDE/althar/blob/818df85e35ce4aa704334ffd846878750a30702c/docs/architecture/01-concepts-and-project-model.md)
- [Coordinator](https://github.com/AltharIDE/althar/blob/818df85e35ce4aa704334ffd846878750a30702c/docs/architecture/04-coordinator.md)
- [Workflow engine](https://github.com/AltharIDE/althar/blob/818df85e35ce4aa704334ffd846878750a30702c/docs/architecture/05-workflow-engine.md)
- [Integrations and skills](https://github.com/AltharIDE/althar/blob/818df85e35ce4aa704334ffd846878750a30702c/docs/architecture/06-integrations-and-skills.md)
- [Project rules, ADR-013](https://github.com/AltharIDE/althar/blob/818df85e35ce4aa704334ffd846878750a30702c/docs/decisions/013-project-rules.md)
- [Usable plan](https://github.com/AltharIDE/althar/blob/818df85e35ce4aa704334ffd846878750a30702c/docs/plans/usable.md)
- [Open questions](https://github.com/AltharIDE/althar/blob/818df85e35ce4aa704334ffd846878750a30702c/docs/open-questions.md)
