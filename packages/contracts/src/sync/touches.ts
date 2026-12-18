/*
 * One rule for what a change touches (docs/plans/sync.md, 0.2): the places on a client's screens a change on the feed
 * can move, from its kind, its record and where it is. Every client reads again, or patches, what a change touches by
 * this rule, rather than a map of its own kept by hand; it is the desktop's (apps/desktop/src/renderer/data/feed.ts)
 * as it decided before, said once here. A place of a project names it; one named with a null project is every project's
 * (a connection moves where every project's code goes, say). A kind this client doesn't know touches nothing it shows.
 */

/** A change as the feed says it: what it is of, and the project and thread it is in, where it is in one. */
export interface Touching {
  readonly aggregateType: string
  readonly aggregateId: string
  readonly projectId: string | null
  readonly threadId: string | null
}

/** A place on a client's screens a change can move. */
export type Place =
  /** Home: every project's cards and calls, and what the loop did. */
  | { readonly place: 'home' }
  /** The projects as listed: their names, tasks, who works and what waits. */
  | { readonly place: 'projects' }
  /** A project's board: its cards and calls. */
  | { readonly place: 'board'; readonly projectId: string }
  /** A project's coordinator, whose cards and head move with its tasks; null, every project's. */
  | { readonly place: 'coordinator'; readonly projectId: string | null }
  /** A thread: its items and its head. */
  | { readonly place: 'thread'; readonly threadId: string }
  /** Every thread of a project, whose heads say its name and its rules. */
  | { readonly place: 'threads'; readonly projectId: string }
  /** The connections to code hosts and trackers, and where each project's code is. */
  | { readonly place: 'connections' }
  /** A project's repositories, and how many tasks change each; null, every project's. */
  | { readonly place: 'repositories'; readonly projectId: string | null }
  /** A project's tracker; null, every project's. */
  | { readonly place: 'tracker'; readonly projectId: string | null }
  /** A project's rules; null, every project's. */
  | { readonly place: 'rules'; readonly projectId: string | null }
  /** A project's notes. */
  | { readonly place: 'notes'; readonly projectId: string }
  /** A project's automations, as their tab lists them. */
  | { readonly place: 'automations'; readonly projectId: string }
  /** An automation's own page; null, every one of the project's, as a run names its occurrence and not its automation. */
  | { readonly place: 'automation'; readonly projectId: string; readonly automationId: string | null }
  /** A project's canvases. */
  | { readonly place: 'canvases'; readonly projectId: string }
  /** One canvas. */
  | { readonly place: 'canvas'; readonly canvasId: string }
  /** A project's artifacts: what its chats are drawing, and where its artifacts are kept. */
  | { readonly place: 'artifacts'; readonly projectId: string }
  /** The skills each lead is given. */
  | { readonly place: 'skills' }
  /** The tools each lead is given: its MCP servers and skills, by role and in each project. */
  | { readonly place: 'agentTools' }
  /** The settings, as their screens show them. */
  | { readonly place: 'settings' }
  /** Who changed which setting last (ADR-097). */
  | { readonly place: 'settingChanges' }
  /** The person's instructions, for every project and each. */
  | { readonly place: 'instructions' }
  /** The agents: their catalog and their status. */
  | { readonly place: 'agents' }
  /** The person's preferences of agents and models: what the pickers offer. */
  | { readonly place: 'models' }
  /** The presets. */
  | { readonly place: 'presets' }
  /** The devices paired with the workspace. */
  | { readonly place: 'devices' }
  /** Finished tasks' folders. */
  | { readonly place: 'folders' }
  /** A project's merged work by day, which its settings show. */
  | { readonly place: 'pulse'; readonly projectId: string }

/** What moves a project's board: a task's card, and the project itself. */
const BOARD = new Set(['card', 'project'])
/** What moves Home: what moves a board, and a permission its rules answered. */
const HOME = new Set([...BOARD, 'decision'])
/**
 * What moves the projects as listed: a name, their rules, their tasks and runs, who works, what waits on the person. A
 * turn starting or ending says whether an agent is at work, which is what turns a project's ring.
 */
const PROJECTS = new Set(['project', 'policy', 'card', 'task', 'run', 'provider_session', 'turn_delivery', 'attention_request'])
/** What moves a project's repositories as listed: the project, and its tasks, which count the ones they change. */
const REPOSITORIES = new Set(['project', 'task'])
/** What moves the connections: a connection, and a project, by whose repositories they say where its code is. */
const CONNECTIONS = new Set(['connection', 'project'])
/** What moves a card in a coordinator's conversation: a task's card, and what moves its head. */
const CARDS = new Set(['card', 'provider_session', 'attention_request', 'task_plan', 'run', 'task', 'folder'])
/** What moves a project's automations: one of them, one of its runs, or what one asks. */
const AUTOMATIONS = new Set(['automation', 'automation_occurrence', 'attention_request'])

/** The places a change can move, each once. */
export const touches = (change: Touching): ReadonlyArray<Place> => {
  const { aggregateType: kind, aggregateId: id, projectId, threadId } = change
  const places: Array<Place> = []
  const of = (place: Place) => places.push(place)
  if (PROJECTS.has(kind)) of({ place: 'projects' })
  if (HOME.has(kind)) of({ place: 'home' })
  if (CONNECTIONS.has(kind)) of({ place: 'connections' })
  if (kind === 'skill') of({ place: 'skills' })
  // A skill installed or removed is listed among the tools, and who is given a server or a skill is a setting of its own.
  if (kind === 'skill' || (kind === 'setting' && id === 'settings:agentTools')) of({ place: 'agentTools' })
  if (kind === 'connection') {
    // Where every project's code goes, and its tracker, and every coordinator's head, which says what is connected.
    of({ place: 'repositories', projectId: null })
    of({ place: 'tracker', projectId: null })
    of({ place: 'coordinator', projectId: null })
  }
  if (kind === 'setting') {
    // An agent's change to a setting (ADR-097), whichever screen shows it, of any project, and who changed what last.
    of({ place: 'settings' })
    of({ place: 'skills' })
    of({ place: 'settingChanges' })
    of({ place: 'rules', projectId: null })
    of({ place: 'repositories', projectId: null })
    of({ place: 'tracker', projectId: null })
    of({ place: 'instructions' })
    if (id.startsWith('acp-catalog:')) of({ place: 'agents' })
  }
  // What was written and logged nowhere before (docs/research/what-spans-projects.md): the pickers, the presets, the devices.
  if (kind === 'model_preference') of({ place: 'models' })
  if (kind === 'preset') of({ place: 'presets' })
  if (kind === 'client_device') of({ place: 'devices' })
  if (kind === 'folder' || kind === 'task') of({ place: 'folders' })
  if (threadId !== null) of({ place: 'thread', threadId })
  if (projectId !== null) {
    if (BOARD.has(kind)) of({ place: 'board', projectId })
    // Its merged work by day, which a task merging changes.
    if (kind === 'card') of({ place: 'pulse', projectId })
    if (REPOSITORIES.has(kind)) of({ place: 'repositories', projectId })
    if (kind === 'project') of({ place: 'tracker', projectId })
    if (kind === 'policy') of({ place: 'rules', projectId })
    if (kind === 'project_note') of({ place: 'notes', projectId })
    if (AUTOMATIONS.has(kind)) {
      of({ place: 'automations', projectId })
      of({ place: 'automation', projectId, automationId: kind === 'automation' ? id : null })
    }
    // A canvas published, commented or archived (ADR-104); a task, as an artifact's own chat starts or settles as one does.
    if (kind === 'canvas' || kind === 'task') of({ place: 'canvases', projectId })
    if (kind === 'canvas') of({ place: 'canvas', canvasId: id })
    if (kind === 'canvas' || CARDS.has(kind)) of({ place: 'artifacts', projectId })
    if (CARDS.has(kind) || AUTOMATIONS.has(kind) || kind === 'project') of({ place: 'coordinator', projectId })
    // Its name and its rules, which every thread of it says.
    if (kind === 'project' || kind === 'policy') of({ place: 'threads', projectId })
  }
  return places
}

/** Whether a change moves a place of this kind, anywhere. */
export const touchesAny = (change: Touching, place: Place['place']): boolean => touches(change).some((one) => one.place === place)
