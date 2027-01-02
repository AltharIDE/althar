import type { Api } from '@althar/contracts'
import type { Who } from '@althar/contracts/conformance'
import type { TestAsk } from '@althar/contracts/testing'
import type { HostAct } from '@althar/connectors/testing'
import type { Role, Turn } from '@althar/provider-adapters/testing'
import type { Rpc, RpcGroup } from 'effect/rpc'

import type { Enrolling } from '../process/approvals'
import type { CloudAct } from '../process/cloud'
import type { ByHand, Folder } from '../process/home'
import type { Knock } from '../process/devices'
import type { AppAsk, AppDoes } from '../process/processRuntime'
import type { Seed } from '../process/seeds'
import type { WorkerAct } from '../process/workers'
import type { Changed, Put, Recorded, Refusing } from './tables'

/*
 * A scenario is data: the profile a runtime starts on, what its agents do, and the steps a client and the harness take,
 * in order. It is JSON but for a tool's input a test makes of a prompt (`script({ … })`'s functions), so a recorded one
 * is a file. The runner (run.ts) keeps what every step gave; nothing here says what that should be, as the other runtime
 * does.
 */

/** Part of what an earlier step gave, by the name it was kept under: `$task.threadId`, `$board.tasks.0.id`; `$repository.app`, a repository's path, and `$made.notes`, a folder's, `$made.notes/deep`, one in it; `$worktrees/notes`, one in the folder tasks' worktrees go in; `$binding.app`, the id of the seed's of that name; `$last.said`, the item of the message said last, and `$last.asked`, the first thing still asked of the person, `$last.asking`, what they were asked last, answered or not, `$last.question`, the item of the question asked last, `$last.setting`, the line or card of an agent's change to a setting made last, `$last.automation`, its last card of an automation, `$last.plan`, `$last.task` and `$last.thread`, a task's, those made last; `$command.answer`, the id of the command of that name (`command`); `$worker.box`, the public key of the worker of that name (`worker`). */
export type Ref = `$${string}`

type Sent<T> = T extends string | number | boolean | null | undefined
  ? T | Ref
  : T extends ReadonlyArray<infer One>
    ? ReadonlyArray<Sent<One>>
    : { readonly [K in keyof T]: Sent<T[K]> }

type CallOf<R> = R extends Rpc.Any
  ? {
      readonly call: R['_tag']
      /** What it is given; a command's id is made of the scenario's name and the step's place. */
      readonly with?: Sent<Omit<Rpc.Payload<R>, 'commandId'>>
    }
  : never

/** A call of the API, then a settle, so what it answers and what follows from it are each whole. */
export type Call = CallOf<RpcGroup.Rpcs<typeof Api>> & {
  readonly as?: Who
  /** The paired device it is made as (`pair`), over the HTTPS listener. */
  readonly by?: string
  /** It is made over the private socket the person lets the command line in by (`commandLine`). */
  readonly over?: 'the command line'
  /** The challenge it is approved by, which `BeginApproval` gave, signed by the phone it is made as, or by another's key (`signedBy`). */
  readonly approval?: { readonly of: Ref; readonly signedBy?: string }
  /** The command it is, by a name of the scenario's: steps of one name share its id, as a retry does. Each is its own unless said. */
  readonly command?: string
  /** The name its answer is kept under, for the steps after (`Ref`). */
  readonly keep?: string
  /** An agent's turn goes on past it, waiting for words in it (`steered`). */
  readonly during?: true
  /** Asked again until its answer says this, and still does once what brought it is over, which is what is compared: a program that runs takes the computer's own time, whatever the clock says. Of a stream, it is listened to until it says this, and what it said up to there is compared, or, of one that says events, the event that does; one that isn't to say anything, to its end. */
  readonly until?: string
  /** Asked, and not waited for: the steps after are taken while it is still to be answered, until one waits for it by this name (`answered`); nothing settles meanwhile. A stream is listened to from then on, past how things stood, until it says `until`. */
  readonly unanswered?: string
  /** It is to be refused: a scenario that goes otherwise than it says is broken, whatever the runtimes agree on. */
  readonly refused?: true
  /** It may be answered or refused, as both runtimes do alike: for a call made of the contract's own shape (missing.ts). */
  readonly either?: true
}

export type Step =
  | Call
  /** What only a harness asks (`@althar/contracts/testing`), its strings references too; then a settle. */
  | (TestAsk & { readonly keep?: string; readonly during?: true })
  /** What the person does on the disk themselves, in order; then a settle. */
  | { readonly byHand: ReadonlyArray<ByHand> }
  /** The answer of a call asked before and not waited for (`unanswered`); then a settle. */
  | { readonly answered: string; readonly during?: true }
  /**
   * Its agents' sessions held as they start, from here on; then one waited for that has come to start, with nothing settled,
   * as what starts it is still under way; then let go, those after too.
   */
  | { readonly starts: 'held' | 'reached' | 'let' }
  /** Waited for until the store says so: how far a call that is still to be answered has got, or an agent at work as it goes on (`during`). */
  | { readonly recorded: Recorded; readonly during?: true }
  /** Waited for until there is such a path, as a hook of a repository's says that git has come to it. */
  | { readonly there: string }
  /**
   * A phone reads a pairing code the runtime made and pairs by it, over its HTTPS listener: what the code says, and what it was
   * answered. `changed` is what it sends otherwise than it signed, and `refused`, that it isn't to pair.
   */
  | {
      readonly pair: string
      readonly code: Ref
      readonly changed?: Readonly<Record<string, unknown>>
      readonly refused?: true
      readonly keep?: string
    }
  /** A paired phone enrolls its approval key by an enrollment made for it (approvals.ts), as an honest one unless said. */
  | (Enrolling & { readonly enroll: string; readonly by: Ref; readonly keep?: string; readonly refused?: true })
  /** A request made of the listener by hand (devices.ts), and what it was answered. */
  | { readonly knock: Knock }
  /** Over once the runtime has cut a paired device's connection to the API. */
  | { readonly cut: string }
  /** The commit a repository's folder is on, for the steps after to name. */
  | { readonly commitAt: string; readonly keep: string }
  /** What other people do on the harness's code host, in order: there when the runtime next asks it anything. */
  | { readonly host: ReadonlyArray<HostAct> }
  /** Rows put into the store, or changed, beside the runtime (`putBeside`): what an agent would have left there, their strings references too; or writes it turns down from here. */
  | { readonly beside: ReadonlyArray<Put | Changed | Refusing>; readonly during?: true }
  /** The app's main process asks for itself what no window does, or takes what it was told, or what agents asked of it (`does`), since it last did: the answer. */
  | { readonly app: AppAsk | 'told' | 'asked'; readonly keep?: string; readonly during?: true }
  /** The app says the computer is online or not (ADR-060), as each launch takes it to be until it is told; then a settle. */
  | { readonly online: boolean; readonly during?: true }
  /** The app says whether the person's Althar account is on, as its feature flag does: off as each launch starts; then a settle. */
  | { readonly accounts: boolean }
  /**
   * The app says whether the person lets the command line in, off as each launch starts; then the socket is open, or shut: what the
   * profile says of it, or why a client finds none.
   */
  | { readonly commandLine: boolean }
  /** Althar Cloud, faked (cloud.ts), from here on as this says; or, `heard`, every call made of it since that was last asked: the answer. */
  | { readonly cloud: CloudAct | 'heard' }
  /** What one of the person's workers does (workers.ts), by its name, its strings references too; then a settle: the answer. */
  | { readonly worker: string; readonly does: WorkerAct; readonly during?: true }
  /** The feed watched on with these threads' items too, from where it stands, as a client that opens a thread does. */
  | { readonly watch: ReadonlyArray<string>; readonly during?: true }
  /** The runtime stopped, as the person quits or as it crashes, and another launched on what it left; then a settle, or, `during`, what it carries on by itself goes on past it. */
  | { readonly relaunch: 'quit' | 'crash'; readonly during?: true }

export interface Scenario {
  readonly name: string
  /** The profile it starts on; `empty` unless said. */
  readonly seed?: Seed
  /** Repositories made for it, each with one commit on main. */
  readonly repositories?: ReadonlyArray<string>
  /** Folders made for it, by name, in the order given: under a folder of the run's, or, one that starts with `~`, under its home. */
  readonly folders?: Readonly<Record<string, Folder>>
  /** What each role's agents do, turn by turn. A `$` in a call's input is of what Althar last answered a call of that tool, `$read_turn.messages.0`, or of what a step kept, or a finding its turn's prompt names, `$found.0`. */
  readonly turns?: { readonly [R in Role]?: ReadonlyArray<Turn> }
  /** How its computer is pressed, whenever the runtime asks: short of memory, or every core busy with work waiting; not at all unless said. */
  readonly pressure?: 'memory' | 'cpu'
  /** Its agents are the real ones on this computer's PATH and in the packages, with no sign-in of anyone's: played by hand (tests/real). */
  readonly realAgents?: true
  /** Its agents are at work as it ends, a turn of theirs waiting for words that never come (`steered`), and those after it. */
  readonly leftAtWork?: true
  /** What of it the Rust runtime doesn't do yet where no call of its says so: a run of what is served leaves it out. */
  readonly owes?: string
  /** What the app does of what agents ask of it, a page or this computer's apps, each in the order it is asked its kind; past the last, it never answers. */
  readonly does?: ReadonlyArray<AppDoes>
  readonly steps: ReadonlyArray<Step>
  /**
   * Where alone the two are compared, by how a difference's place begins (`database › runs`), where a look at the code host
   * goes on beside what is asked, and whether it is written before or after is no part of what either does; or where the Rust
   * runtime doesn't keep something else yet, which the scenario names.
   */
  readonly compared?: ReadonlyArray<string>
  /**
   * What the record holds is compared whichever step it was written in, where two agents are at work beside each other: each
   * object's events in their order still, the objects in any.
   */
  readonly recordInAnyOrder?: true
  /** What the record says of the looks at a task's pull requests on their host is left out of what is compared (`withoutLooks`). */
  readonly looksInOwnTime?: true
}
