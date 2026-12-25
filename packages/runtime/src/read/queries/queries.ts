import type {
  AgentCommands,
  BoardSnapshot,
  ChangedSince,
  CodeFound,
  CollectionAsk,
  CollectionChanges,
  CollectionNotFound,
  CollectionRange,
  CodePlace,
  CodeText,
  CoordinatorSnapshot,
  DiffFrom,
  DiffLook,
  DiffRanges,
  DocumentText,
  FeedObject,
  FilePiece,
  FileSide,
  HomeSnapshot,
  WorkspaceWorkers,
  LineComment,
  ObjectsWanted,
  OutputText,
  ProjectList,
  ProjectPulse,
  ProjectSummary,
  ProjectWorker,
  TablePage,
  TablePlace,
  TaskCard,
  TaskFindings,
  TaskLineComments,
  TaskList,
  TaskSummary,
  ThreadItem,
  ThreadSnapshot,
} from '@althar/contracts'
import type { AgentRequestFailed } from '@althar/provider-adapters'
import { Context, Effect, Layer, type Scope } from 'effect'
import type { SqlError } from 'effect/sql'

import type { CodeRoots } from '../../workspace/worktrees/code'
import { Coordinator } from '../../coordinator/coordinator'
import type { FileDiff } from '../../workspace/worktrees/diffs'
import type { PieceAsked } from '../../workspace/worktrees/fileBytes'
import type { DocumentRefused, NotFound, TableRefused } from '../../kit/errors/errors'
import type { KeptLineComment } from '../../connections/codeHosts/lineComments'
import { boardReads } from './board'
import { cardReads } from './cards'
import { watchCards } from './cardWatcher'
import { codeReads } from './code'
import { diffRangeReads } from './diffRanges'
import { collectionReads } from './collections'
import { type LogHead, type LogPlace, type ThreadChange, feedReads } from './feed'
import { fileReads } from './files'
import { homeReads, type Waiting } from './home'
import { itemReads } from './items'
import { queriesKit, type Store } from './kit'
import { linkReads } from './links'
import { objectReads } from './objects'
import { projectSettingsReads } from './projectSettings'
import { taskReads } from './tasks'
import { type LookedAt, threadReads } from './thread'
import { workerReads } from './workers'

/*
 * What screens show, read from the store (docs/architecture/02: queries
 * return projections shaped for screens, not tables). Read-only, but for the
 * one watcher that keeps the board's cards (cardWatcher.ts): nothing
 * else here writes or starts anything.
 *
 * Each read says the change-feed cursor it read at, taken before the rows,
 * and a read a client watches from says where each log stood then
 * (`positionsAt`, as api/kit.ts's `positioned` adds it): a client that
 * watches from there sees every change after, and at worst one it already
 * has.
 *
 * What a screen reads runs on the store's readers (`onReaders` in
 * kit.ts), off the thread that answers the person, and so does the
 * card watcher: it reads what was committed, so a read after a command sees
 * what the command did. The change feed and what waits on the person, which
 * Nudges counts, read on the writer: they have nothing new until a write
 * commits. What a read reads through another service reads with the client
 * that service holds, the writer's.
 *
 * Each screen's reads are a module of queries/, on a kit of what several of
 * them share (kit.ts), and a task's card, which most of them show
 * (cards.ts). This puts them together behind one service: a new read
 * goes in its screen's module, never here.
 */

export class Queries extends Context.Service<
  Queries,
  {
    projects: Effect.Effect<ProjectList, SqlError.SqlError>
    /** One project as the projects list it, and how many tasks it settled; none where it is archived or gone. */
    projectListed(
      projectId: string,
    ): Effect.Effect<{ readonly project: ProjectSummary; readonly settledTotal: number } | undefined, SqlError.SqlError>
    tasks(projectId: string): Effect.Effect<TaskList, SqlError.SqlError>
    task(taskId: string): Effect.Effect<TaskSummary, SqlError.SqlError | NotFound>
    /** The thread, with the newest `limit` items before `before`; `fresh` reads the files its task changed from git, whatever is kept. */
    thread(
      threadId: string,
      page?: { readonly before?: number; readonly limit?: number; readonly fresh?: boolean },
    ): Effect.Effect<ThreadSnapshot, SqlError.SqlError | NotFound>
    item(threadId: string, itemId: string): Effect.Effect<ThreadItem, SqlError.SqlError | NotFound>
    /**
     * A place someone may look at, as who looks is told it: a thread, with its project, its task where it is one's, and
     * whose it is where it is a coordinator's; or a project alone. None where it is gone or its project archived.
     */
    lookedAt(place: { readonly projectId?: string; readonly threadId?: string }): Effect.Effect<LookedAt | undefined, SqlError.SqlError>
    /** The skills and commands an agent has in a thread, for its composer's `/`: as its session said, else as found in its folders. */
    agentCommands(threadId: string, agentId: string): Effect.Effect<AgentCommands, SqlError.SqlError>
    /** One item as a window reads it, by id: null for one the thread keeps for Althar and never shows. */
    shown(threadId: string, itemId: string): Effect.Effect<ThreadItem | null, SqlError.SqlError | NotFound>
    /** What a command in a thread printed, as kept when it ended. */
    output(threadId: string, itemId: string): Effect.Effect<OutputText, SqlError.SqlError | NotFound>
    /** A markdown document an agent in a thread wrote, as it is now in the task's worktrees. */
    document(threadId: string, path: string): Effect.Effect<DocumentText, SqlError.SqlError | NotFound | DocumentRefused>
    /** A page of a CSV or TSV an agent in a thread handed back, as it is now: from its start, or from where the last page said the next starts. */
    table(threadId: string, path: string, after?: TablePlace): Effect.Effect<TablePage, SqlError.SqlError | NotFound | TableRefused>
    /** How many rows that table has past its head. */
    tableRows(threadId: string, path: string): Effect.Effect<{ readonly rows: number }, SqlError.SqlError | NotFound | TableRefused>
    /** One file a task changed, as a diff from its base to its worktree; with `untouched`, one it left as it was, as a finding may name. */
    fileDiff(taskId: string, path: string, untouched?: boolean): Effect.Effect<FileDiff, unknown>
    /** One file a task changed since a point it offers (diffRanges), to its worktree now (decisions: desktop-app § A diff since you looked). */
    fileSince(taskId: string, path: string, from: Exclude<DiffFrom, { kind: 'base' }>): Effect.Effect<FileDiff, unknown>
    /** The files a task changed from a point to its worktree now, and how many it changed only before; from its base, all of them. */
    changedSince(taskId: string, from: DiffFrom | undefined): Effect.Effect<ChangedSince, unknown>
    /**
     * The points a task's diff can be measured from besides its base: since the person last looked, and since each
     * round; with `looked`, since that look (null, none), as the diff open now is measured from the look before it.
     */
    diffRanges(taskId: string, looked?: DiffLook | null): Effect.Effect<DiffRanges, unknown>
    /** What the reviews of a task's latest run found, each where it is in the change now and what became of it. */
    findings(taskId: string, review?: string): Effect.Effect<TaskFindings, unknown>
    /** The comments the person sent on a task's diff, each where its lines are now and whether a commit since changed them (decisions: desktop-app § Comments on the diff). */
    lineComments(taskId: string): Effect.Effect<TaskLineComments, unknown>
    /** Comments on a task's diff about to be sent in a thread, each with the tree of its worktree's files as they are now; none for a thread with no task. */
    keepLineComments(threadId: string, comments: ReadonlyArray<LineComment>): Effect.Effect<ReadonlyArray<KeptLineComment>, unknown>
    /** Where a thread's agent works, for the code it names: its task's worktrees here, or the project's repositories at their default branches. */
    codeRoots(threadId: string): Effect.Effect<CodeRoots, SqlError.SqlError | NotFound>
    /** What the names in a thread's messages name there, each message as it was when said where it is an item of the thread. */
    findCode(
      threadId: string,
      messages: ReadonlyArray<{ readonly itemId?: string | undefined; readonly names: ReadonlyArray<string> }>,
    ): Effect.Effect<
      { readonly place: CodePlace; readonly messages: ReadonlyArray<{ readonly found: ReadonlyArray<CodeFound> }> },
      SqlError.SqlError | NotFound
    >
    /** A file there, as findCode named it: as it is now, or at a commit its default branch was at when a message was said. */
    readCode(threadId: string, path: string, commit?: string, line?: number): Effect.Effect<CodeText, SqlError.SqlError | NotFound>
    readCodeImage(threadId: string, path: string): Effect.Effect<CodeText, SqlError.SqlError | NotFound>
    /** A piece of a file a thread shows, as its viewer draws it: where its agent works, as it is now or was before the task, or one sent with a message. */
    filePiece(
      threadId: string,
      path: string,
      side: FileSide | undefined,
      asked: PieceAsked,
    ): Effect.Effect<FilePiece, SqlError.SqlError | NotFound | DocumentRefused | AgentRequestFailed>
    /** A piece of a canvas version's entry, from the artifact store. */
    canvasPiece(canvasId: string, number: number, asked: PieceAsked): Effect.Effect<FilePiece, SqlError.SqlError | NotFound>
    /** A task's card, as its board shows it: where it stands and what it makes. */
    card(taskId: string): Effect.Effect<TaskCard, unknown>
    /** A project's board: its tasks, by card, and the calls that wait on the person. */
    board(projectId: string, cached?: boolean): Effect.Effect<BoardSnapshot, unknown>
    /** The next page of a project's settled tasks, as cards: the ones settled before `before` (`taskId` breaking a tie), most recent first. */
    olderSettled(projectId: string, before: string, taskId: string): Effect.Effect<ReadonlyArray<BoardSnapshot['tasks'][number]>, unknown>
    /** The workspace: every project, and across them what waits on the person, what runs, and what the loop did since `since` or they last left it. */
    home(since?: string, deviceId?: string, cached?: boolean): Effect.Effect<HomeSnapshot, unknown>
    /**
     * What waits on the person, across every project not archived: each task the home shows, as the card watcher last worked
     * its card out, and the calls that wait. What the Dock's badge and the notifications go by; it works no card out.
     */
    readonly waiting: Effect.Effect<Waiting, unknown>
    /** This device's place for the person's chats with no project, by its id; null where the workspace keeps none (home.ts). */
    readonly computerPlace: Effect.Effect<string | null, SqlError.SqlError>
    /** The tasks a person pinned in a project, latest first: theirs alone (home.ts). */
    pins(actorId: string, projectId: string): Effect.Effect<ReadonlyArray<string>, SqlError.SqlError>
    /** The projects a link names, newest first: the one whose id it is, else each with the repository it names (links.ts). */
    projectsNamed(named: string): Effect.Effect<ReadonlyArray<string>, SqlError.SqlError>
    /** A project's pulse, as the head of its settings shows it: when it was made, and its tasks merged each day of the last 26 weeks. */
    pulse(projectId: string): Effect.Effect<ProjectPulse, SqlError.SqlError | NotFound>
    /** The project's coordinator thread, with the newest `limit` items before `before`. */
    coordinator(
      projectId: string,
      page?: { readonly before?: number; readonly limit?: number },
    ): Effect.Effect<CoordinatorSnapshot, unknown>
    /** The `limit` changes after `cursor`, oldest first, each with its place in its log and its thread. */
    changesSince(cursor: number, limit: number): Effect.Effect<ReadonlyArray<ThreadChange>, SqlError.SqlError>
    /** Every log of the workspace's, its own and each project's, as it stands now. */
    readonly logs: Effect.Effect<ReadonlyArray<LogHead>, SqlError.SqlError>
    /** The change at a place in a log, if the log has one there. */
    place(
      log: string,
      sequence: number,
    ): Effect.Effect<{ readonly cursor: number; readonly checkpoint: string } | undefined, SqlError.SqlError>
    /** Where each log a client may see stood at `cursor`, and whether its change is there: what a read says it read at. */
    positionsAt(cursor: number): Effect.Effect<{ readonly found: boolean; readonly places: ReadonlyArray<LogPlace> }, SqlError.SqlError>
    /** The newest cursor in the feed. */
    readonly cursor: Effect.Effect<number, SqlError.SqlError>
    /**
     * What a watch's batch of changes moved of the objects it asked for (objects.ts), made once on the readers however
     * many watch: by the cursor of the change each goes with, the last of the batch that moved it.
     */
    objectsFor(changes: ReadonlyArray<ThreadChange>, wanted: ObjectsWanted): Effect.Effect<ReadonlyMap<number, ReadonlyArray<FeedObject>>>
    /**
     * Collections a client asks for, each read as the feed makes its members (collections.ts), at one place in the workspace's
     * order: in the order asked.
     */
    collections(
      asks: ReadonlyArray<CollectionAsk>,
    ): Effect.Effect<
      { readonly cursor: number; readonly collections: ReadonlyArray<CollectionRange | CollectionChanges | CollectionNotFound> },
      unknown
    >
    /** While the scope is open, a watch asks for these kinds of object: what no watch asks for is neither kept nor made. */
    askingObjects(wanted: ObjectsWanted): Effect.Effect<void, never, Scope.Scope>
    /** When the clock alone moves a task's card next, as its card was last worked out: null where nothing it read turns on time. */
    turnsAt(taskId: string): Effect.Effect<number | null>
    /** The workspace's workers as Settings › Computers lists them: each it enrolled, whether it is connected, what it runs and where. */
    readonly workers: Effect.Effect<WorkspaceWorkers, SqlError.SqlError>
    /** A project's workers as Runs on lists them: those connected, how busy and what each lacks of its needs, and those away. */
    projectWorkers(projectId: string): Effect.Effect<ReadonlyArray<ProjectWorker>, SqlError.SqlError>
  }
>()('@althar/runtime/Queries') {
  static readonly layer: Layer.Layer<Queries, never, Store> = Layer.effect(
    Queries,
    Effect.gen(function* () {
      const kit = yield* queriesKit
      const cards = cardReads(kit)
      const items = itemReads(kit, cards)
      const home = homeReads(kit, cards)
      // What the feed sends a watch that asks for objects: the cards as the watcher works them out, and what reads make.
      const objects = objectReads(kit, cards, { shown: items.shown, projectListed: home.projectListed })
      yield* watchCards(kit, cards, objects)

      // The coordinator's list_tasks and read_task say how each task's pull request stands, from the same reads as the card.
      yield* (yield* Coordinator).reading((taskId) => kit.run(kit.pullRequestsOf(taskId)).pipe(Effect.orElseSucceed(() => undefined)))

      const code = codeReads(kit)
      return Queries.of({
        ...taskReads(kit),
        ...threadReads(kit, cards),
        ...items,
        ...code,
        ...fileReads(kit, code.codeRoots),
        ...diffRangeReads(kit),
        card: cards.card,
        ...boardReads(kit, cards),
        ...home,
        objectsFor: objects.objectsFor,
        askingObjects: objects.asking,
        ...collectionReads(kit, cards, { shown: items.shown, projects: home.projects }),
        turnsAt: (taskId) => Effect.sync(() => cards.turnsAt(taskId)),
        ...linkReads(kit),
        ...projectSettingsReads(kit),
        ...feedReads(kit),
        ...(yield* workerReads(kit)),
      })
    }),
  )
}
