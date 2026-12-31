# ADR-118: Panels are read-only connectors with a view, devops first: Kubernetes and Prometheus

> A proposal, not built. Where it would fold in:
> [code-hosts.md § Connectors](../code-hosts.md#connectors) (a third kind of
> connector, beside code hosts and trackers), [desktop-app.md § The
> workbench](../desktop-app.md#the-workbench) (a panel beside the
> conversation), and [what-agents-may-do.md § Althar's tools outside the
> sandbox](../what-agents-may-do.md#althars-tools-outside-the-sandbox) (the
> read tools). The plan is [Althar for the whole team](../../plans/whole-team.md).

- **Status:** Proposed
- **Date:** 2026-11-22
- **Owner:** Connector, runtime and desktop maintainers
- **Related:** [ADR-011, connectors](../code-hosts.md#connectors),
  [ADR-029, read only while shown](../scheduling.md#althars-share-of-the-load),
  [ADR-053, the workbench](../desktop-app.md#the-workbench),
  [ADR-097, the person's MCP servers](../the-persons-setup.md#in-every-role),
  [ADR-100, a page beside the conversation](../desktop-app.md#a-web-page-beside-the-conversation),
  [ADR-109, lenses](109-a-role-is-a-lens-not-a-separate-app.md),
  Ops A ([DEV-283](https://linear.app/althar/issue/DEV-283), the Ops
  sandbox profile) and Ops B
  ([DEV-284](https://linear.app/althar/issue/DEV-284): environments, the
  plan/apply gate, locks, a run log).

## Context

Devops takes a feature over once it ships and runs it, and wants to see
what runs, and whether it is well, beside the conversation, as engineering
sees checks and pull requests. Their agents need to read the same, to turn
an alert into an incident task and to check a rollout. Nothing in Althar
reads a cluster or a metric today, and `~/.kube` is one of the places
agents' sandboxes are kept from (`secrets.ts`).

## Decision

**A panel is a read-only connector and a view.** The connector is
Althar's own, on the service's API, as code hosts and trackers are
(ADR-011): sealed credentials, a fake for tests, a contract suite, and
capabilities it declares. The view opens beside the conversation as a
fifth kind in the workbench, after a document, a file, a page and a
canvas, or fills a room (Environments, [ADR-109](109-a-role-is-a-lens-not-a-separate-app.md)).
A lens pins the panels its role wants.

**Read-only, and only reads.** No panel writes, scales, restarts or
applies. A change to a cluster is a task in the repository, through Ops
B's plan/apply gate; a panel only shows what happened.

**Agents read through Althar's tools,** served to the shared pool beside
`canvas_*` and `page_*`, not with credentials in their sandbox. The tools
are reads, so nothing asks: `cluster_read` (a resource, a list, events, a
rollout's status) and `metrics_query` (an instant or range PromQL query,
and the active alerts). The person's own MCP servers for the same services
still reach agents as they do (ADR-097); panels don't replace them.

**First, Kubernetes:**

- **Connected from the person's own kubeconfig:** the file the person
  names in Settings (the default one, or their `KUBECONFIG`), never one
  from a repository, a project's files or anything an agent wrote. They
  pick contexts and namespaces per project, as an environment (`dev`,
  `staging`, `prod`). Althar reads it in the runtime, outside every
  agent's sandbox, as its own git runs.
- **A credential plugin runs only once the person has confirmed it.** A
  context whose user has an `exec` plugin runs a program of the
  kubeconfig's choosing with the runtime's privileges: a new trust
  boundary, since a kubeconfig copied from a colleague or a guide can
  name any command. So adding such a context shows a card with the
  plugin's command, its arguments and the names of the variables it sets,
  and marks the known ones (`aws`, `gke-gcloud-auth-plugin`, `kubelogin`,
  `az`, `oci`); nothing runs until the person confirms it. The
  confirmation is kept against those values, and any change to them asks
  again. A plugin runs with no repository as its folder and nothing from
  an agent in its environment. It is a confirmation rather than an
  allowlist of binaries, as clusters behind a company's own plugin are
  common; the card says plainly when a command isn't one it knows.
- **What a plugin returns stays in the runtime.** The bearer token or
  client certificate it returns is held in memory until the
  `expirationTimestamp` it gives, and never written to disk, a log, a
  tool's answer or an agent's sandbox; where it must outlive a restart,
  it is sealed as code hosts' tokens are. A static token or key in the
  kubeconfig is read from the file when needed, never copied into
  Althar's store.
- **Verbs `get`, `list` and `watch` only,** on workloads, pods, events,
  services, ingresses, jobs and nodes. Secrets and ConfigMaps are never
  read. Neither are pods' logs (`pods/log`), `exec`, `attach`,
  `port-forward` or the API server's proxy: logs are out of scope here,
  read through the person's own MCP server or a page until a later ADR
  takes them up.
- **A read-only identity is recommended, and checked.** The allowlist is
  Althar's own, client-side, and the identity a kubeconfig signs in as
  can usually do much more: a bug in the connector, or a field added
  later, would have all of it. So connecting a context offers a
  ServiceAccount, a ClusterRole with only the verbs and resources above,
  and a kubeconfig context for it, to apply with the cluster's own
  tools. On connecting, Althar asks the cluster what the identity may do
  (`SelfSubjectRulesReview`) and, where it can read Secrets or write
  anything, says so on the environment and in the panel. It warns and
  doesn't refuse: what an identity may do is the cluster's admins' to
  decide, as gates are the code host's (ADR-112).
- **Fields from an allowlist, never raw objects.** The connector maps
  each resource to the fields the view needs, and the panel and
  `cluster_read` return only those:
  - identity: kind, namespace, name, owner, the `app` and `version`
    labels, and each container image's last path segment with its tag or
    digest (`api:1.4.2`), never its registry or the rest of its path;
  - workloads: desired, ready, updated and available replicas, rollout
    revision and progress, condition types, statuses and reasons;
  - pods: phase, readiness, restart counts, the last termination's
    reason and exit code, node;
  - events: type, reason, count and the object it is about, never the
    event's message;
  - nodes: readiness and allocatable against requested CPU and memory.

  Environment variables, `envFrom`, commands and arguments, annotations,
  volumes, other labels, events' messages and the rest of a spec are
  never read into Althar. What's left is numbers, enumerations and names,
  and each string is checked against the shape of its field (a
  Kubernetes name, a `CamelCase` reason, an image tag) and a length cap:
  one that doesn't fit is withheld and shown as withheld, never
  truncated into view. That keeps out the fields made to carry
  configuration and free text, but it can't prove that no secret reaches
  a view: a cluster that puts a token in a name or a tag still shows it.
  The agent's tool returns exactly what the view shows, and no more. A
  field is added to the list in review, like a tool.
- **The view:** each environment's workloads, ready against desired, pods
  restarting or failing, recent warnings, and the rollout of what the
  feature's `ops.md` names.

**Then Prometheus:**

- **A base URL, and a token or basic auth where it needs one,** sealed as
  code hosts' tokens are. Grafana is linked from the view, not read.
- **Queries return series and their values only;** an alert returns its
  name, state, severity, when it started, and the labels on a short list:
  `alertname`, `severity`, `namespace`, `job`, `service`, and any the
  project names for its environments. Other labels, arbitrary keys and
  values, are left out, and a kept label's value is checked against a
  label's shape and a length cap, as the cluster's names are.
  Annotations, which may carry links and text from anywhere, are left
  out too, unless the project names one to show (`summary`), which the
  view then shows as the alert's text and agents aren't given. A query's
  series carry the labels it selects, and the queries are the project's
  own, in `ops.md`, reviewed with it.
- **The view:** the active alerts, and the queries `ops.md` names for the
  feature, as small charts.
- **An alert is offered as a task:** "Look into it" drafts an Incident
  look plan with the alert, the query and the environment. Only on the
  person's press; an automation may do it later (ADR-061).

**Read while shown.** A panel's connector reads only while a window shows
it or an agent asks, off the thread, within its service's limits, as the
load meter does (ADR-029). Nothing is polled with the window closed.

**Until a panel exists,** a page beside the conversation (ADR-100) already
shows Grafana, ArgoCD or a cluster's dashboard; a devops lens pins one.

## Alternatives

- **Only pages:** the service's own dashboard beside the conversation. No
  work, and the stopgap above, but agents can't read it as data and its
  sign-in lives in a browser session.
- **Only MCP servers.** They can't be listened to, differ by version, and
  give no view; the same reason as ADR-011.
- **Credentials in the devops agent's sandbox,** `kubectl` and all.
  That's Ops A's decision for the tasks that need it, with writes; a panel
  needs neither.
- **Only known credential plugins,** a fixed list of binaries. Safer by
  default, but a company's own plugin, or a wrapper script, would never
  connect; the confirmation card names an unknown one plainly instead.
- **Refusing an identity that can do more than read.** Althar would
  decide what the cluster's admins already decide in RBAC, and most
  people's own identity would be refused; it warns instead.
- **Writes from the start.** Rejected: Ops B decides how a change to a
  running system is planned, gated and logged.

## Consequences

- A third connector model beside code hosts and trackers, which later
  panels reuse: ArgoCD or Flux, a cloud's status, Sentry, Datadog; and
  for other lenses, a tracker's cycle (product) or a Figma file (design,
  if links and screenshots fall short).
- Devops sees and reads its systems without any agent holding their
  credentials.
- The runtime runs a program the person's kubeconfig names, a trust
  boundary Althar didn't have: only the person's own file, only once
  confirmed, and its token only in memory.
- The panel is as narrow as its allowlist and the identity it signs in
  as; Althar can recommend and check a read-only identity, not require
  one.

## What an implementation touches

- `packages/connectors/src/model.ts` (a `Source` model beside `CodeHost`
  and `Tracker`), new `kubernetes.ts` and `prometheus.ts` with fakes and
  contract suites, `trackers.ts` as the pattern for capabilities.
- New `packages/runtime/src/Panels.ts`, serving its tools to the pool with
  `ToolServer.ts` (`POOL`), wired in `Runtime.ts`; views in
  `packages/contracts/src/Api.ts`.
- `apps/desktop/src/renderer/shared/ThreadHost.tsx` and
  `packages/ui/src/thread/Workbench/Workbench.tsx` (the panel kind),
  `features/projectSettings/` (connecting environments), and the main
  process's sealed store for the tokens, as code hosts'.
- `packages/provider-adapters/src/secrets.ts` stays as it is: `~/.kube`
  stays out of agents' reach unless Ops A opens it.
