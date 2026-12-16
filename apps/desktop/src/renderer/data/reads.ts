import { type EnsureQueryDataOptions, QueryClient, queryOptions } from '@tanstack/react-query'

import type { CoordinatorSnapshot, TablePlace, ThreadSnapshot } from '@althar/contracts'

import { mergeItems, settled } from '../shared/items/items'
import { canCall, type Client } from './client'
import { readModelsAgain } from './models'

/*
 * What the window reads from the runtime, each by a key, kept in one cache
 * for the window's life (TanStack Query). A screen shows what the cache holds
 * at once; the window's watch (`feed.ts`) says when a read is out of date,
 * and only then is it read again. Reads are never out of date by age: the
 * runtime's change feed is the only thing that ends them.
 */

export const keys = {
  projects: ['projects'] as const,
  /** The agents on this Mac, as the runtime last checked them. */
  status: ['status'] as const,
  home: ['home'] as const,
  /** The agents this computer runs at once, as they stand (`usePlaces`). */
  places: ['places'] as const,
  /** The home's workers, as they stand (`useWorkers`). */
  workers: ['workers'] as const,
  board: (projectId: string) => ['board', projectId] as const,
  /** This computer as its home says it: what it runs on, and where the person's chats with no project go. */
  machine: ['machine'] as const,
  /** The chats of a place the person pinned, by task, the latest pinned first. */
  pins: (projectId: string) => ['pins', projectId] as const,
  coordinator: (projectId: string) => ['coordinator', projectId] as const,
  thread: (threadId: string) => ['thread', threadId] as const,
  /**
   * The skills and commands an agent has in a thread, for its composer's `/`, as its session `sessionId` (null: none yet)
   * said them or the runtime found them: read again as a session starts, and as its agent says them again (`usePicks`).
   */
  agentCommands: (threadId: string, agentId: string, sessionId: string | null) => ['agentCommands', threadId, agentId, sessionId] as const,
  /** A task's head alone, as the board stood at `version` (`headVersion`): what the dock shows of a ready task. */
  head: (threadId: string, version: string) => ['head', threadId, version] as const,
  rules: (projectId: string) => ['rules', projectId] as const,
  /** A project's notes, as its coordinator keeps them. */
  notes: (projectId: string) => ['notes', projectId] as const,
  /** A project's repositories' agent settings that run something, with what the person decided of each. */
  agentSettings: (projectId: string) => ['agentSettings', projectId] as const,
  /** A project's merged work by day, for the head of its settings: read again as a card changes, while it shows. */
  pulse: (projectId: string) => ['pulse', projectId] as const,
  /** The person's instructions: every project's, then the project's where one is named. */
  instructions: (projectId: string | null) => ['instructions', projectId] as const,
  vocabulary: (projectId: string) => ['vocabulary', projectId] as const,
  /** A project's repositories, as this Mac has them: read again whenever the project changes. */
  repositories: (projectId: string) => ['repositories', projectId] as const,
  connections: ['connections'] as const,
  /** The tracker a project is bound to (ADR-059). */
  projectTracker: (projectId: string) => ['projectTracker', projectId] as const,
  /** Where issues can be filed on a tracker connected: its teams. */
  containers: (connectionId: string) => ['containers', connectionId] as const,
  /** A code host connection's repositories, to clone one. */
  hostRepositories: (connectionId: string) => ['host-repositories', connectionId] as const,
  hostReach: (connectionId: string) => ['host-reach', connectionId] as const,
  /** Where a code host connection can make a repository. */
  repositoryOwners: (connectionId: string) => ['repository-owners', connectionId] as const,
  settings: ['settings'] as const,
  agentCatalog: ['agentCatalog'] as const,
  /** The settings an agent changed last, with who and when: a project's, or (null) Althar's own (ADR-097). */
  settingChanges: (projectId: string | null) => ['settingChanges', projectId] as const,
  /** Every account's plan usage: kept whole as the runtime sends it. */
  planUsage: ['planUsage'] as const,
  /** This computer's Althar account: who is signed in, read once a window, and set as a sign-in ends or the person signs out. */
  cloudAccount: ['cloudAccount'] as const,
  /** The ways the person signs in to their Althar account, read from the cloud as Settings › Your account opens. */
  cloudSignInWays: ['cloudSignInWays'] as const,
  /** Where the person is signed in to their Althar account, read from the cloud as Settings › Your account opens. */
  cloudPlaces: ['cloudPlaces'] as const,
  /** A project's automations, for its Automations tab and the dot on it. */
  automations: (projectId: string) => ['automations', projectId] as const,
  /** One automation, for its own page. */
  automation: (automationId: string) => ['automation', automationId] as const,
  /** The skills store: read before the skills show, and again as a skill changes, in this window or another (feed.ts). */
  skills: ['skills'] as const,
  /** The person's MCP servers and skills, for every project (null) or one: read again after each change from Settings. */
  agentTools: (projectId: string | null) => ['agentTools', projectId] as const,
  /** A server opened out: each agent's file as it keeps it, and its tools counted. */
  serverDetail: (name: string, repository: string | null) => ['agentTools', 'server', name, repository] as const,
  /** Finished tasks' folders on this computer, and the disk they are on: read again as the feed says they changed. */
  folders: ['folders'] as const,
  /** Tasks found by words, in a project or (null) in every one. */
  search: (projectId: string | null, text: string) => ['search', projectId, text] as const,
  /** What a command printed: kept once it ended, so it never changes. */
  output: (threadId: string, itemId: string) => ['output', threadId, itemId] as const,
  /** A document an agent wrote, as it was after the thread's last call that touched it (`version`). */
  document: (threadId: string, path: string, version: string) => ['document', threadId, path, version] as const,
  /** A page of a CSV or TSV an agent handed back, from where its rows go on (null for its first), as it was at `version`. */
  table: (threadId: string, path: string, version: string, after: TablePlace | null) =>
    ['table', threadId, path, version, after?.byte ?? 0] as const,
  /** How many rows that table has, read to its end for them, as it was at `version`. */
  tableRows: (threadId: string, path: string, version: string) => ['tableRows', threadId, path, version] as const,
  /** A project's canvases (ADR-104), each with its latest version. */
  canvases: (projectId: string) => ['canvases', projectId] as const,
  /** A project's artifacts still drawing their first version, in their own chats. */
  artifactsDrawing: (projectId: string) => ['artifactsDrawing', projectId] as const,
  /** One canvas whole: its versions and comments, read again as it changes. */
  canvas: (canvasId: string) => ['canvas', canvasId] as const,
  /** A version's words, which never change. */
  canvasText: (canvasId: string, version: number) => ['canvasText', canvasId, version] as const,
  /** Where the project's artifacts go when saved to a repository. */
  artifactsPlace: (projectId: string) => ['artifactsPlace', projectId] as const,
  /** A repository's folders, where an artifact could be saved. */
  repositoryFolders: (projectId: string, repositoryId: string) => ['repositoryFolders', projectId, repositoryId] as const,
}

/**
 * The window's cache: nothing goes stale by itself, and a failed read isn't
 * tried again on its own. A read marked out of date is read again when a
 * screen first shows it (`refetchOnMount`): that is what catches a thread
 * up on a change heard after its route read it but before its screen
 * listened, since a screen starts showing a read and listening in the same
 * moment, after it paints.
 */
export const makeQueryClient = () =>
  new QueryClient({
    defaultOptions: {
      queries: { staleTime: Infinity, retry: false, refetchOnMount: true, refetchOnWindowFocus: false, refetchOnReconnect: false },
    },
  })

/**
 * A thread read again keeps the earlier pages already read, as long as the
 * new page meets them and nothing in them could have moved since: a tool
 * call still running, a message still queued, a task not yet settled. One
 * that doesn't meet them (many items came since), or whose earlier pages
 * hold something unsettled, starts over from the new page, and "Show
 * earlier" reads the rest again.
 */
export const continued = <S extends ThreadSnapshot | CoordinatorSnapshot>(was: S | undefined, fresh: S): S => {
  const first = fresh.items[0]
  const last = was?.items.at(-1)
  if (was === undefined || first === undefined || last === undefined || first.sequence > last.sequence + 1) return fresh
  if (was.items.some((item) => item.sequence < first.sequence && !settled(item))) return fresh
  // The view was cleared, opened or restored, or the conversation forgotten, since the pages held were read: they are of another thread.
  if ('view' in was && 'view' in fresh && was.view.version !== fresh.view.version) return fresh
  if ('conversationVersion' in was && 'conversationVersion' in fresh && was.conversationVersion !== fresh.conversationVersion) return fresh
  return { ...fresh, items: mergeItems(was.items, fresh.items), earlier: was.earlier }
}

/*
 * Where the home reads what the loop did from, for each window: while the
 * home is open, from where its first read started, so nothing goes while the
 * person looks; once they leave, from whenever they last left.
 */
const homeFrom = new WeakMap<Client, { since?: string }>()
export const homeSince = (client: Client) => {
  const found = homeFrom.get(client)
  if (found !== undefined) return found
  const made = {}
  homeFrom.set(client, made)
  return made as { since?: string }
}

export const reads = (client: Client) => ({
  /** Whether the window's home lets it make a call: every one, in this computer's own window. */
  allows: (tag: string) => canCall(client, tag),
  projects: () => queryOptions({ queryKey: keys.projects, queryFn: () => client.listProjects() }),
  status: () => queryOptions({ queryKey: keys.status, queryFn: () => client.status() }),
  home: () =>
    queryOptions({
      queryKey: keys.home,
      queryFn: () => {
        const { since } = homeSince(client)
        // The cards as the runtime keeps them, not worked out again for this read.
        return client.getHome({ ...(since === undefined ? {} : { since }), cached: true })
      },
    }),
  board: (projectId: string) =>
    queryOptions({ queryKey: keys.board(projectId), queryFn: () => client.getBoard({ projectId, cached: true }) }),
  // Its disk and git change slowly, and where its chats go never: read once a minute at most, and kept for the window's life.
  machine: () =>
    queryOptions({ queryKey: keys.machine, queryFn: () => client.getMachine(), staleTime: 60_000, gcTime: Number.POSITIVE_INFINITY }),
  // Nothing on the feed says another window pinned one: read as the home opens, and again after a pin of this window's.
  pins: (projectId: string) => queryOptions({ queryKey: keys.pins(projectId), queryFn: () => client.getPins({ projectId }) }),
  coordinator: (projectId: string) =>
    queryOptions({
      queryKey: keys.coordinator(projectId),
      queryFn: async ({ client: cache }) =>
        continued(cache.getQueryData<CoordinatorSnapshot>(keys.coordinator(projectId)), await client.getCoordinator({ projectId })),
      gcTime: 10 * 60_000,
    }),
  thread: (threadId: string) =>
    queryOptions({
      queryKey: keys.thread(threadId),
      queryFn: async ({ client: cache }) =>
        continued(cache.getQueryData<ThreadSnapshot>(keys.thread(threadId)), await client.getThread({ threadId })),
      gcTime: 10 * 60_000,
    }),
  head: (threadId: string, version: string) =>
    queryOptions({ queryKey: keys.head(threadId, version), queryFn: () => client.getThread({ threadId, limit: 0 }), gcTime: 60_000 }),
  rules: (projectId: string) => queryOptions({ queryKey: keys.rules(projectId), queryFn: () => client.getProjectRules({ projectId }) }),
  notes: (projectId: string) => queryOptions({ queryKey: keys.notes(projectId), queryFn: () => client.getProjectNotes({ projectId }) }),
  agentSettings: (projectId: string) =>
    queryOptions({ queryKey: keys.agentSettings(projectId), queryFn: () => client.getAgentSettings({ projectId }) }),
  pulse: (projectId: string) => queryOptions({ queryKey: keys.pulse(projectId), queryFn: () => client.getProjectPulse({ projectId }) }),
  instructions: (projectId: string | null) =>
    queryOptions({
      queryKey: keys.instructions(projectId),
      queryFn: () => client.getInstructions(projectId === null ? {} : { projectId }),
    }),
  // Read once a window, as someone first dictates in the project: the names change slowly, and nothing on the feed says when.
  vocabulary: (projectId: string) =>
    queryOptions({ queryKey: keys.vocabulary(projectId), queryFn: () => client.getVocabulary({ projectId }) }),
  repositories: (projectId: string) =>
    queryOptions({ queryKey: keys.repositories(projectId), queryFn: () => client.getRepositories({ projectId }) }),
  connections: () => queryOptions({ queryKey: keys.connections, queryFn: () => client.listConnections() }),
  projectTracker: (projectId: string) =>
    queryOptions({ queryKey: keys.projectTracker(projectId), queryFn: () => client.getProjectTracker({ projectId }) }),
  // Asked of the tracker itself, so kept a while: its teams change slowly.
  containers: (connectionId: string) =>
    queryOptions({ queryKey: keys.containers(connectionId), queryFn: () => client.listContainers({ connectionId }), staleTime: 60_000 }),
  hostRepositories: (connectionId: string) =>
    queryOptions({
      queryKey: keys.hostRepositories(connectionId),
      queryFn: () => client.listHostRepositories({ connectionId }),
      staleTime: 60_000,
      retry: false,
    }),
  // Asked beside its list, and kept as long: what a connection was let reach changes only as it is changed on its host.
  hostReach: (connectionId: string) =>
    queryOptions({
      queryKey: keys.hostReach(connectionId),
      queryFn: () => client.readHostReach({ connectionId }),
      staleTime: 60_000,
      retry: false,
    }),
  repositoryOwners: (connectionId: string) =>
    queryOptions({
      queryKey: keys.repositoryOwners(connectionId),
      queryFn: () => client.listRepositoryOwners({ connectionId }),
      staleTime: 5 * 60_000,
      retry: false,
    }),
  settings: () => queryOptions({ queryKey: keys.settings, queryFn: () => client.getSettings() }),
  settingChanges: (projectId: string | null) =>
    queryOptions({ queryKey: keys.settingChanges(projectId), queryFn: () => client.getSettingChanges({ projectId }) }),
  // The runtime sends it whole on the feed whenever it changes, so it is read once a window, and again only by asking.
  planUsage: () => queryOptions({ queryKey: keys.planUsage, queryFn: () => client.getPlanUsage() }),
  cloudAccount: () => queryOptions({ queryKey: keys.cloudAccount, queryFn: () => client.getCloudAccount() }),
  cloudSignInWays: () => queryOptions({ queryKey: keys.cloudSignInWays, queryFn: () => client.getCloudSignInWays() }),
  cloudPlaces: () => queryOptions({ queryKey: keys.cloudPlaces, queryFn: () => client.getCloudPlaces() }),
  automations: (projectId: string) =>
    queryOptions({ queryKey: keys.automations(projectId), queryFn: () => client.getAutomations({ projectId }) }),
  automation: (automationId: string) =>
    queryOptions({ queryKey: keys.automation(automationId), queryFn: () => client.getAutomation({ automationId }), gcTime: 5 * 60_000 }),
  skills: () => queryOptions({ queryKey: keys.skills, queryFn: () => client.listSkills() }),
  agentCommands: (threadId: string, agentId: string, sessionId: string | null) =>
    queryOptions({
      queryKey: keys.agentCommands(threadId, agentId, sessionId),
      queryFn: () => client.listAgentCommands({ threadId, agentId }),
    }),
  agentTools: (projectId: string | null) =>
    queryOptions({ queryKey: keys.agentTools(projectId), queryFn: () => client.getAgentTools({ projectId }) }),
  serverDetail: (name: string, repository: string | null) =>
    queryOptions({
      queryKey: keys.serverDetail(name, repository),
      queryFn: () => client.getServerDetail({ name, repository }),
      // Counting its tools starts the server: read once as it opens, and again only when it is opened again.
      staleTime: 60_000,
      gcTime: 60_000,
    }),
  // Read again every second or so while their sizes are still being measured; after that, as the feed says.
  folders: () =>
    queryOptions({
      queryKey: keys.folders,
      queryFn: () => client.getTaskFolders(),
      refetchInterval: (query) => (query.state.data?.measuring === true ? 1500 : false),
    }),
  // What is found changes with everything a task holds, and nothing on the feed says when: read again as the finder opens, and kept a moment.
  search: (projectId: string | null, text: string) =>
    queryOptions({
      queryKey: keys.search(projectId, text),
      queryFn: () => client.searchTasks({ text, ...(projectId === null ? {} : { projectId }) }),
      staleTime: 0,
      gcTime: 30_000,
    }),
  output: (threadId: string, itemId: string) =>
    queryOptions({ queryKey: keys.output(threadId, itemId), queryFn: () => client.readOutput({ threadId, itemId }), gcTime: 5 * 60_000 }),
  document: (threadId: string, path: string, version: string) =>
    queryOptions({
      queryKey: keys.document(threadId, path, version),
      queryFn: () => client.readDocument({ threadId, path }),
      gcTime: 5 * 60_000,
    }),
  table: (threadId: string, path: string, version: string, after: TablePlace | null = null) =>
    queryOptions({
      queryKey: keys.table(threadId, path, version, after),
      queryFn: () => client.readTable({ threadId, path, ...(after === null ? {} : { after }) }),
      gcTime: 5 * 60_000,
    }),
  tableRows: (threadId: string, path: string, version: string) =>
    queryOptions({
      queryKey: keys.tableRows(threadId, path, version),
      queryFn: () => client.countTableRows({ threadId, path }),
      gcTime: 5 * 60_000,
    }),
  canvases: (projectId: string) => queryOptions({ queryKey: keys.canvases(projectId), queryFn: () => client.listCanvases({ projectId }) }),
  artifactsDrawing: (projectId: string) =>
    queryOptions({ queryKey: keys.artifactsDrawing(projectId), queryFn: () => client.listArtifactsDrawing({ projectId }) }),
  canvas: (canvasId: string) => queryOptions({ queryKey: keys.canvas(canvasId), queryFn: () => client.getCanvas({ canvasId }) }),
  artifactsPlace: (projectId: string) =>
    queryOptions({ queryKey: keys.artifactsPlace(projectId), queryFn: () => client.getArtifactsPlace({ projectId }) }),
  repositoryFolders: (projectId: string, repositoryId: string) =>
    queryOptions({
      queryKey: keys.repositoryFolders(projectId, repositoryId),
      queryFn: () => client.listRepositoryFolders({ projectId, repositoryId }),
      // Read when Save to repo opens; a folder made since shows the next time it opens.
      staleTime: 60_000,
    }),
  canvasText: (canvasId: string, version: number) =>
    queryOptions({
      queryKey: keys.canvasText(canvasId, version),
      queryFn: () => client.readCanvasText({ canvasId, version }),
      // A version never changes.
      staleTime: Number.POSITIVE_INFINITY,
      gcTime: 5 * 60_000,
    }),
})

export type Reads = ReturnType<typeof reads>

/**
 * Asks every agent again rather than trust the runtime's last answer, and keeps what they say; then their models, which
 * one just found signed in or installed may only now say.
 */
export const recheckStatus = (client: Client, cache: QueryClient) =>
  client.status({ recheck: true }).then((status) => {
    cache.setQueryData(keys.status, status)
    readModelsAgain(client)
    return status
  })

/** Waits for what a screen shows to be read before it shows; a read that fails lets it open anyway, to say so. */
export const readFirst = (...reading: ReadonlyArray<Promise<unknown>>): Promise<void> => Promise.allSettled(reading).then(() => undefined)

/**
 * What the window holds of a read, at once, or, never read, the read itself:
 * what a route waits on before its screen shows. What the window holds and
 * the feed has said is out of date is read again behind it, and the screen
 * takes the new one as it lands, so a place the person has been never waits
 * on the runtime, however busy it is.
 */
export const held = (cache: QueryClient, options: Read): Promise<unknown> => cache.ensureQueryData({ ...options, revalidateIfStale: true })

/** A read, whatever it reads, as a place's are listed. */
export type Read = EnsureQueryDataOptions<any, any, any, any>

/** Local reads a project needs before opening. Agents and repository host details fill in afterwards. */
export const projectReads = (read: Reads, projectId: string): ReadonlyArray<Read> => [
  read.projects(),
  read.coordinator(projectId),
  read.board(projectId),
  // What the window's home keeps from it isn't asked: the screens that would show it say so instead.
  ...(read.allows('GetProjectRules') ? [read.rules(projectId)] : []),
  read.connections(),
  ...(read.allows('GetAutomations') ? [read.automations(projectId)] : []),
]

/** The home reads its local projects, work and calls before opening. Agent checks run afterwards. */
export const homeReads = (read: Reads): ReadonlyArray<Read> => [read.projects(), read.home()]

/** The task reads its thread before opening; agents fill in afterwards. */
export const threadReads = (read: Reads, threadId: string): ReadonlyArray<Read> => [read.thread(threadId)]

/** Reads what a place shows that the window doesn't hold, or holds out of date, without waiting: as a tab is pointed at, or the window starts. */
export const readAhead = (cache: QueryClient, reading: ReadonlyArray<Read>) => {
  for (const options of reading) void cache.prefetchQuery(options)
}
