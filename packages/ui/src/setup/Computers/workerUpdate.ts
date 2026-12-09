/*
 * A worker's update, as the window offers and runs it, and the whole fleet's
 * in a line: what the bar's Updates and Settings › Computers both say. The
 * consumer works out where each worker's update stands (its release against
 * the newest, and what its home says of an update asked for); this says it.
 */

/** Where a worker's update stands, as the window shows it. */
export type WorkerUpdateView =
  /** A newer release is out, and its home can ask it to update now. */
  | { readonly state: 'offer'; readonly to: string; readonly from?: string | undefined }
  /** A newer release is out, and it can't be asked (one set up by hand, or from before workers could be). */
  | { readonly state: 'byItself'; readonly to: string }
  /**
   * Asked while something runs there: it updates once that ends, before its next task. What it waits for, where its home
   * says: a task's work, a command the person runs in a task's folder, or a task's last work there, not yet back.
   */
  | {
      readonly state: 'afterTask'
      readonly to: string
      readonly waitsFor?: readonly WorkerUpdateWait[] | undefined
      /** False where Update anyway can't move it sooner: its updater waits for its runs whatever it's told. */
      readonly anyway?: boolean | undefined
      /** Told, it said something still runs on it that is none of the tasks its home knows there. */
      readonly busy?: boolean | undefined
    }
  /** Asked while it's offline: it updates once it connects. */
  | { readonly state: 'whenOnline'; readonly to: string }
  /**
   * Told to update: starting while it's connected (nothing says when it gets the release), restarting once it drops; with a note where something
   * pressed meanwhile couldn't be done, such as a Cancel too late.
   */
  | { readonly state: 'running'; readonly to: string; readonly step: 'starting' | 'restarting'; readonly note?: string | undefined }
  | { readonly state: 'done'; readonly version: string }
  | { readonly state: 'failed'; readonly to: string; readonly message: string }

/** What of its home's a worker's update waits for: a task, by its title, and why. */
export interface WorkerUpdateWait {
  readonly title: string
  readonly why: 'work' | 'commands' | 'unsent'
}

/** A worker, as its update needs it: its name, the tasks at work there, and where its update stands. */
export interface UpdatingWorker {
  readonly id: string
  readonly name: string
  readonly tasks?: readonly { readonly title: string }[] | undefined
  readonly update?: WorkerUpdateView | undefined
}

/** The titles of the tasks at work on a worker. */
const titles = (worker: UpdatingWorker) => (worker.tasks ?? []).map((task) => task.title)

/** The command that runs a worker's update now, on it, as its own login: what its timer starts. */
export const WORKER_UPDATE_COMMAND = 'systemctl --user start althar-worker-update.service'

export interface WorkerUpdateText {
  /** What a worker's update is now, in a few words: under where it stands, and in the load popover. */
  short: Record<Exclude<WorkerUpdateView['state'], 'running'>, (to: string) => string>
  step: { starting: (to: string) => string; restarting: (name: string) => string }
  /** Its big word while its updater runs, where Free or At work would be. */
  updating: string
  release: string
  out: (version: string) => string
  offer: { one: (name: string, to: string) => string; many: (count: number, to: string) => string }
  offerLine: {
    free: (from: string | undefined) => string
    /** At work on these tasks, by title: it updates once they're done. */
    atWork: (tasks: readonly string[]) => string
    many: (atWork: number) => string
  }
  byItself: { one: (name: string, to: string) => string; line: string; also: (count: number) => string }
  press: { one: string; atWork: string; all: string; tryAgain: string; cancel: string; anyway: string }
  /** What Update anyway does to what runs there, beside its press. */
  anyway: string
  afterTask: {
    one: (name: string) => string
    /** Asked, and not yet told, with no task of its home's at work there: it's told once nothing runs on it. */
    asking: (name: string) => string
    asked: string
    /** It said something still runs on it that is none of its home's tasks: Update anyway stops it. */
    free: (name: string) => string
    busy: string
    many: (count: number) => string
    line: (tasks: readonly string[]) => string
    /** It waits for what the person runs in these tasks' folders there: theirs to stop. */
    commands: (tasks: readonly string[]) => string
    /** It waits for these tasks' last work there to come back: each task says why it hasn't. */
    unsent: (tasks: readonly string[]) => string
  }
  whenOnline: { one: (name: string) => string; many: (count: number) => string; line: string }
  running: { one: (name: string) => string; many: (count: number) => string; of: (done: number, all: number) => string }
  done: { one: (name: string, version: string) => string; many: (version: string) => string; line: string }
  failed: { one: (name: string) => string; many: (count: number) => string; line: string }
  /** The rest of the fleet, after what leads: joined by a dot. */
  rest: {
    on: (count: number, version: string) => string
    afterTask: (count: number) => string
    whenOnline: (count: number) => string
    failed: (names: string) => string
  }
  /** Run on the worker itself, by hand. */
  byHand: { one: (name: string) => string; many: string; note: string }
}

const names = (all: readonly string[]) =>
  all.length <= 1 ? (all[0] ?? '') : `${all.slice(0, -1).join(', ')} and ${all[all.length - 1] ?? ''}`
const workers = (count: number) => (count === 1 ? '1 worker' : `${count} workers`)

export const workerUpdateText: WorkerUpdateText = {
  short: {
    offer: (to) => `Can update to ${to}`,
    byItself: (to) => `Can update to ${to} by hand`,
    afterTask: () => 'Updates once it’s free',
    whenOnline: () => 'Updates when it connects',
    done: (to) => `Updated to ${to}`,
    failed: () => 'Couldn’t update',
  },
  step: { starting: (to) => `Starting the update to ${to}`, restarting: (name) => `Restarting ${name}` },
  updating: 'Updating',
  release: 'Release',
  out: (version) => `${version} is out`,
  offer: { one: (name, to) => `${name} can update to ${to}`, many: (count, to) => `${workers(count)} can update to ${to}` },
  offerLine: {
    free: (from) => (from === undefined ? 'It restarts once, in about a minute.' : `From ${from}. It restarts once, in about a minute.`),
    atWork: (tasks) =>
      tasks.length === 1
        ? `It’s at work on ${tasks[0] ?? ''}. It updates once that’s done, before its next task.`
        : `It’s at work on ${tasks.length} tasks. It updates once they’re done, before its next.`,
    many: (atWork) =>
      atWork === 0
        ? 'Each restarts once, between its tasks.'
        : `Each restarts once, between its tasks: ${atWork === 1 ? 'the one at work once it’s' : `the ${atWork} at work once they’re`} done.`,
  },
  byItself: {
    one: (name, to) => `${name} can update to ${to}`,
    line: 'It can’t be asked to update. Run its update on it yourself.',
    also: (count) => (count === 1 ? '1 more can’t be asked to update.' : `${count} more can’t be asked to update.`),
  },
  press: { one: 'Update', atWork: 'Update once free', all: 'Update all', tryAgain: 'Try again', cancel: 'Cancel', anyway: 'Update anyway' },
  anyway: 'Stops the work running there now.',
  afterTask: {
    one: (name) => `${name} updates once its tasks are done`,
    asking: (name) => `Asking ${name} to update`,
    asked: 'It updates once nothing runs on it.',
    free: (name) => `${name} updates once it’s free`,
    busy: 'Something still runs on it.',
    many: (count) => `${workers(count)} update after their tasks`,
    line: (tasks) =>
      tasks.length === 0
        ? 'Before its next task.'
        : tasks.length === 1
          ? `Once ${tasks[0] ?? ''} is done, before its next task.`
          : `Once its ${tasks.length} tasks at work are done, before its next.`,
    commands: (tasks) => `Once what you run in ${names(tasks)} stops. Stop it to update now.`,
    unsent: (tasks) =>
      tasks.length === 1
        ? `Once ${tasks[0] ?? ''}’s last work there comes back to this computer. The task says why it hasn’t yet.`
        : `Once the last work of ${names(tasks)} there comes back to this computer. Each task says why it hasn’t yet.`,
  },
  whenOnline: {
    one: (name) => `${name} updates when it connects`,
    many: (count) => `${workers(count)} update when they connect`,
    line: 'It’s offline now.',
  },
  running: {
    one: (name) => `Updating ${name}`,
    many: (count) => `Updating ${workers(count)}`,
    of: (done, all) => `${done} of ${all}`,
  },
  done: {
    one: (name, version) => `${name} is on ${version}`,
    many: (version) => `Your workers are on ${version}`,
    line: 'Updated just now.',
  },
  failed: {
    one: (name) => `Couldn’t update ${name}`,
    many: (count) => `Couldn’t update ${workers(count)}`,
    line: 'Each takes tasks on its release as before.',
  },
  rest: {
    on: (count, version) => `${count} on ${version}`,
    afterTask: (count) => (count === 1 ? '1 once its tasks are done' : `${count} once their tasks are done`),
    whenOnline: (count) => (count === 1 ? '1 when it connects' : `${count} when they connect`),
    failed: (who) => `${who} couldn’t`,
  },
  byHand: {
    one: (name) => `Update it on ${name} yourself`,
    many: 'Update them yourself',
    note: 'Run it on the worker, as its own login.',
  },
}

export type FleetState = 'offer' | 'byItself' | 'waiting' | 'running' | 'failed' | 'done'

/** The fleet's update, in a line: what leads (what failed, what runs, what can update, what waits, what's done) and the rest. */
export interface FleetUpdate {
  readonly state: FleetState
  readonly title: string
  readonly line: string
  /** Where it's about one worker alone: that one. */
  readonly one: UpdatingWorker | null
  /** Where one runs: its step; where several, how many are done of all. */
  readonly step?: { readonly at: number; readonly names: readonly string[] }
  readonly done?: number
  readonly of?: number
  /** What the press says, where there is one, and the workers it asks. */
  readonly press?: string
  readonly ids: readonly string[]
  /** One asked and not started, that can be taken back. */
  readonly cancel?: string
  /** Those waiting for the tasks at work there, which Update anyway updates now, stopping that work. */
  readonly anyway?: readonly string[]
  /** The command to run by hand: where it can't be asked, or failed. */
  readonly byHand: boolean
}

const of = <S extends WorkerUpdateView['state']>(all: readonly UpdatingWorker[], state: S) =>
  all.filter((one) => one.update?.state === state)

/** The fleet's update, said; null where no worker has one. */
export function fleetUpdate(list: readonly UpdatingWorker[], text: Partial<WorkerUpdateText> = {}): FleetUpdate | null {
  const t = { ...workerUpdateText, ...text }
  const all = list.filter((one) => one.update !== undefined)
  if (all.length === 0) return null
  const offer = of(all, 'offer')
  const byItself = of(all, 'byItself')
  const afterTask = of(all, 'afterTask')
  const whenOnline = of(all, 'whenOnline')
  const running = of(all, 'running')
  const done = of(all, 'done')
  const failed = of(all, 'failed')
  const to = (one: UpdatingWorker | undefined) => {
    const update = one?.update
    return update === undefined ? '' : update.state === 'done' ? update.version : update.to
  }
  const newest = to(offer[0] ?? byItself[0] ?? running[0] ?? afterTask[0] ?? failed[0] ?? done[0] ?? all[0])
  const rest = [
    ...(done.length > 0 ? [t.rest.on(done.length, to(done[0]))] : []),
    ...(afterTask.length > 0 ? [t.rest.afterTask(afterTask.length)] : []),
    ...(whenOnline.length > 0 ? [t.rest.whenOnline(whenOnline.length)] : []),
  ].join(' · ')
  const single = all.length === 1 ? (all[0] ?? null) : null
  const ids = (some: readonly UpdatingWorker[]) => some.map((one) => one.id)
  const steps = (name: string) => [t.step.starting(newest), t.step.restarting(name)]

  if (single !== null) {
    const update = single.update!
    const { name } = single
    switch (update.state) {
      case 'offer':
        return {
          state: 'offer',
          one: single,
          title: t.offer.one(name, update.to),
          line: titles(single).length === 0 ? t.offerLine.free(update.from) : t.offerLine.atWork(titles(single)),
          press: titles(single).length === 0 ? t.press.one : t.press.atWork,
          ids: [single.id],
          byHand: false,
        }
      case 'byItself':
        return { state: 'byItself', one: single, title: t.byItself.one(name, update.to), line: t.byItself.line, ids: [], byHand: true }
      case 'afterTask': {
        const waits = (why: WorkerUpdateWait['why']) => (update.waitsFor ?? []).filter((one) => one.why === why).map((one) => one.title)
        const [unsent, commands] = [waits('unsent'), waits('commands')]
        // No task to name: asked and not yet told, or told and something still runs on it; never tasks it hasn't.
        const free = titles(single).length === 0 && (update.waitsFor ?? []).length === 0
        return {
          state: 'waiting',
          one: single,
          title: !free ? t.afterTask.one(name) : update.busy === true ? t.afterTask.free(name) : t.afterTask.asking(name),
          // What it truly waits for, and what the person can do about it, before the tasks at work there.
          line:
            unsent.length > 0
              ? t.afterTask.unsent(unsent)
              : commands.length > 0
                ? t.afterTask.commands(commands)
                : !free
                  ? t.afterTask.line(titles(single))
                  : update.busy === true
                    ? t.afterTask.busy
                    : t.afterTask.asked,
          ids: [],
          cancel: single.id,
          ...(update.anyway === false ? {} : { anyway: [single.id] }),
          byHand: false,
        }
      }
      case 'whenOnline':
        return {
          state: 'waiting',
          one: single,
          title: t.whenOnline.one(name),
          line: t.whenOnline.line,
          ids: [],
          cancel: single.id,
          byHand: false,
        }
      case 'running':
        return {
          state: 'running',
          one: single,
          title: t.running.one(name),
          line: update.note ?? (update.step === 'starting' ? t.step.starting(update.to) : t.step.restarting(name)),
          step: { at: update.step === 'starting' ? 0 : 1, names: steps(name) },
          ids: [],
          byHand: false,
        }
      case 'done':
        return { state: 'done', one: single, title: t.done.one(name, update.version), line: t.done.line, ids: [], byHand: false }
      case 'failed':
        return {
          state: 'failed',
          one: single,
          title: t.failed.one(name),
          line: update.message,
          press: t.press.tryAgain,
          ids: [single.id],
          byHand: true,
        }
    }
  }

  if (failed.length > 0 && running.length === 0) {
    const first = failed[0]
    const lone = failed.length === 1 && first !== undefined
    return {
      state: 'failed',
      one: lone ? first : null,
      title: lone ? t.failed.one(first.name) : t.failed.many(failed.length),
      line: [lone && first.update?.state === 'failed' ? first.update.message : t.failed.line, rest].filter((part) => part !== '').join(' '),
      press: t.press.tryAgain,
      ids: ids(failed),
      byHand: true,
    }
  }
  if (running.length > 0) {
    const asked = running.length + done.length + afterTask.length + whenOnline.length + failed.length
    return {
      state: 'running',
      one: null,
      title: t.running.many(asked),
      line: [rest, ...(failed.length > 0 ? [t.rest.failed(names(failed.map((one) => one.name)))] : [])]
        .filter((part) => part !== '')
        .join(' · '),
      done: done.length,
      of: asked,
      ids: [],
      byHand: false,
    }
  }
  if (offer.length > 0) {
    const atWork = offer.filter((one) => titles(one).length > 0).length
    return {
      state: 'offer',
      one: offer.length === 1 ? (offer[0] ?? null) : null,
      title: offer.length === 1 ? t.offer.one(offer[0]?.name ?? '', newest) : t.offer.many(offer.length, newest),
      line: [
        offer.length === 1
          ? offer[0] === undefined || titles(offer[0]).length === 0
            ? t.offerLine.free(undefined)
            : t.offerLine.atWork(titles(offer[0]))
          : t.offerLine.many(atWork),
        ...(byItself.length > 0 ? [t.byItself.also(byItself.length)] : []),
      ].join(' '),
      press: offer.length === 1 ? t.press.one : t.press.all,
      ids: ids(offer),
      byHand: false,
    }
  }
  if (byItself.length > 0)
    return {
      state: 'byItself',
      one: byItself.length === 1 ? (byItself[0] ?? null) : null,
      title: byItself.length === 1 ? t.byItself.one(byItself[0]?.name ?? '', newest) : t.offer.many(byItself.length, newest),
      line: t.byItself.line,
      ids: [],
      byHand: true,
    }
  const waiting = [...afterTask, ...whenOnline]
  const movable = afterTask.filter((one) => one.update?.state !== 'afterTask' || one.update.anyway !== false)
  if (waiting.length > 0)
    return {
      state: 'waiting',
      one: waiting.length === 1 ? (waiting[0] ?? null) : null,
      title:
        waiting.length === 1
          ? afterTask.length === 1
            ? t.afterTask.one(waiting[0]?.name ?? '')
            : t.whenOnline.one(waiting[0]?.name ?? '')
          : afterTask.length > 0
            ? t.afterTask.many(waiting.length)
            : t.whenOnline.many(waiting.length),
      line: done.length > 0 ? t.rest.on(done.length, to(done[0])) : t.afterTask.line([]),
      ids: [],
      ...(waiting.length === 1 && waiting[0] !== undefined ? { cancel: waiting[0].id } : {}),
      ...(movable.length > 0 ? { anyway: ids(movable) } : {}),
      byHand: false,
    }
  return { state: 'done', one: null, title: t.done.many(to(done[0])), line: t.done.line, ids: [], byHand: false }
}

/** A worker's update in a few words, under where it stands; none while it's on the newest. */
export const shortUpdate = (update: WorkerUpdateView | undefined, name: string, text: Partial<WorkerUpdateText> = {}) => {
  const t = { ...workerUpdateText, ...text }
  if (update === undefined) return null
  if (update.state === 'running') return update.step === 'starting' ? t.step.starting(update.to) : t.step.restarting(name)
  return t.short[update.state](update.state === 'done' ? update.version : update.to)
}
