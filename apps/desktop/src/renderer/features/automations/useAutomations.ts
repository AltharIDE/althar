import { useQuery } from '@tanstack/react-query'
import { useCallback, useRef, useState } from 'react'

import type {
  AppSettings,
  AutomationDefinition,
  AutomationSnapshot,
  AutomationsSnapshot,
  AutomationStep,
  AutomationWork,
  HeardAutomationView,
} from '@althar/contracts'
import { AUTOMATION_DEFAULTS } from '@althar/contracts'

import { canCall, messageOf } from '../../data/client'
import { useGoneAtOnce } from '../../data/goneAtOnce'
import { keys, reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { FIRST_SCHEDULE, FIRST_WORK, needsYou, nextAtAfter, type Starter } from './words'

/*
 * A project's automations, as its Automations tab shows them, and one, as
 * its own page does: read from the window's cache, read again as the feed
 * says they changed. What the person does shows at once (turned on or
 * paused, changed, its reviews posting themselves, all of them paused), and
 * gives way to what the runtime kept once it is read again; what it couldn't
 * keep is said, and what it kept is read. A new one is a draft in the window,
 * blank or from a starter, until it is made: saved, off, or turned on.
 */

/** A review's two choices: only the pull requests that ask for my review, and each again on new pushes. */
export interface ReviewOptions {
  readonly requested: boolean
  readonly pushes: boolean
}

/** What a run does, as a review's choices read it: neither, for work that isn't a review. */
export const reviewOptions = (work: AutomationWork | undefined): ReviewOptions => ({
  requested: work?.kind === 'review' && work.reviewRequested === true,
  pushes: work?.kind === 'review' && work.newPushes === true,
})

/** A review's work, with its choices. */
export const reviewWork = (options: ReviewOptions): Extract<AutomationWork, { readonly kind: 'review' }> => ({
  kind: 'review',
  ...(options.requested ? { reviewRequested: true } : {}),
  ...(options.pushes ? { newPushes: true } : {}),
})

/** What went wrong, said where it was done. */
const failed = (failure: unknown) => messageOf(failure)

/** What turning one on, or off, shows of it at once, on its page and its card in a thread alike, until it is read again. */
export const shownAs = {
  on: { state: 'on' },
  paused: { state: 'paused', nextAt: null },
} as const

/** What changing one shows of it at once: the definition, and the number the runtime gives it, which a press after it is by. */
export const definedAs = <D>(was: { readonly revision?: number | undefined }, definition: D) => ({
  definition,
  ...(was.revision === undefined ? {} : { revision: was.revision + 1 }),
})

export interface AutomationsModel {
  /** Null until it is read. */
  readonly snapshot: AutomationsSnapshot | null
  readonly error: string | null
  /** One of them paused itself: the violet dot on the tab. */
  readonly needsYou: boolean
  /** Pauses every automation, or lets them run again. */
  readonly setAllPaused: (paused: boolean) => void
  /** Deletes one: gone from the tab at once, and back on it, saying why, where the runtime kept it. */
  readonly remove: (automationId: string) => void
}

export const useAutomations = (projectId: string): AutomationsModel => {
  const { client, cache } = useServices()
  // A project not known yet has none to read.
  // Not asked of a workspace that keeps them from this window: its room says so instead.
  const read = useQuery({ ...reads(client).automations(projectId), enabled: projectId !== '' && canCall(client, 'GetAutomations') })
  const [error, setError] = useState<string | null>(null)
  // Those deleted here, gone from the press until a read without them lands.
  const gone = useGoneAtOnce(read.data?.automations, (one) => one.id)
  const snapshot =
    read.data === undefined ? null : gone.shown === read.data.automations ? read.data : { ...read.data, automations: gone.shown ?? [] }
  const { hide, back } = gone
  const remove = useCallback(
    (automationId: string) => {
      setError(null)
      hide([automationId])
      client.deleteAutomation({ automationId }).then(
        () => void cache.invalidateQueries({ queryKey: keys.automations(projectId) }),
        (failure: unknown) => {
          back(automationId)
          setError(failed(failure))
        },
      )
    },
    [cache, client, projectId, hide, back],
  )
  const setAllPaused = useCallback(
    (paused: boolean) => {
      setError(null)
      cache.setQueryData<AutomationsSnapshot>(keys.automations(projectId), (was) =>
        was === undefined ? was : { ...was, allPaused: paused },
      )
      cache.setQueryData<AppSettings>(keys.settings, (was) => (was === undefined ? was : { ...was, automationsPaused: paused }))
      client.setAutomationsPaused({ paused }).then(
        () => void cache.invalidateQueries({ queryKey: ['automation'] }),
        (failure: unknown) => {
          setError(failed(failure))
          void cache.invalidateQueries({ queryKey: keys.automations(projectId) })
          void cache.invalidateQueries({ queryKey: keys.settings })
        },
      )
    },
    [cache, client, projectId],
  )
  return {
    snapshot,
    error: error ?? (read.error === null ? null : failed(read.error)),
    needsYou: snapshot !== null && needsYou(snapshot.automations),
    setAllPaused,
    remove,
  }
}

export interface AutomationModel {
  /** Null until it is read. */
  readonly view: HeardAutomationView | null
  readonly error: string | null
  /** Something asked of it is on its way, short of a change, which shows at once and holds nothing. */
  readonly pending: boolean
  /** The whole of what it is, changed: its name, prompt, schedule, lead, work or limits. */
  /** Whether it went through. */
  readonly change: (definition: AutomationDefinition) => Promise<boolean>
  readonly turnOn: () => void
  readonly pause: () => void
  readonly runNow: () => void
  readonly setPostsReviews: (on: boolean) => void
}

/** What a definition is, whatever order its keys came in: how a read tells it has what was sent. */
const canonical = (value: unknown): string =>
  JSON.stringify(value, (_key, inner: unknown) =>
    typeof inner === 'object' && inner !== null && !Array.isArray(inner)
      ? Object.fromEntries(Object.entries(inner).sort(([a], [b]) => (a < b ? -1 : 1)))
      : inner,
  )

/** An automation as a change to its definition leaves it: its words, and its next run with its schedule, so the label and the date never disagree. */
const editedBy = (was: HeardAutomationView, definition: AutomationDefinition): HeardAutomationView => ({
  ...was,
  definition,
  name: definition.name,
  prompt: definition.prompt,
  schedule: definition.schedule,
  nextAt: nextAtAfter(was.nextAt, was.definition.schedule, definition.schedule),
  work: definition.work.kind,
})

export const useAutomation = (automationId: string): AutomationModel => {
  const { client, cache } = useServices()
  const read = useQuery({ ...reads(client).automation(automationId), enabled: canCall(client, 'GetAutomation') })
  const [error, setError] = useState<string | null>(null)
  // How many asked of it that hold its buttons are on their way.
  const [pending, setPending] = useState(0)
  // Changes in the order they were made: only the latest failing says so.
  const made = useRef(0)
  // The last change on its way: what runs it waits for it, as leaving a field changes it in the press that turns it on.
  const changing = useRef<Promise<unknown> | null>(null)
  // The definition last sent, kept over what is read while it is saved: a read already on its way when Done was pressed answers with
  // what the automation was, and mustn't take the page back to it, or the label and the date apart. It remembers the revision the
  // page stood at, and how many writes of it are still on their way: once they are all done and what is read has it, or is past that
  // revision (a change made elsewhere since), what is read is the page's.
  const [sent, setSent] = useState<{
    readonly definition: AutomationDefinition
    readonly revision: number
    readonly open: number
  } | null>(null)
  // Hold a review's choices over reads that started before the write.
  const [scope, setScope] = useState<ReviewOptions | null>(null)
  const scopeWrite = useRef(0)
  const fresh = read.data?.automation ?? null
  // Only once the writes are done: till then what the window keeps may be its own showing of them, which a late read writes over.
  const confirmed =
    fresh !== null &&
    sent !== null &&
    sent.open === 0 &&
    (canonical(fresh.definition) === canonical(sent.definition) || (fresh.revision ?? 0) > sent.revision)
  const saved = fresh !== null && sent !== null && !confirmed ? editedBy(fresh, sent.definition) : fresh
  const view =
    saved !== null && saved.definition.work.kind === 'review' && scope !== null
      ? {
          ...saved,
          definition: {
            ...saved.definition,
            work: reviewWork(scope),
          },
        }
      : saved
  // What is read has it: what it says is the page's again.
  if (confirmed) setSent(null)

  /** Shows a change at once, as the window keeps the automation. */
  const shown = useCallback(
    (change: (view: HeardAutomationView) => HeardAutomationView) => {
      cache.setQueryData<AutomationSnapshot>(keys.automation(automationId), (was) =>
        was === undefined ? was : { ...was, automation: change(was.automation) },
      )
    },
    [cache, automationId],
  )

  /**
   * Sends it. What it changes is read again as the feed says it changed; one
   * that couldn't be done says why, and reads again what the runtime kept: the
   * page and the tab. But a change made again since, whose whole definition is
   * the later one's to say. `holds`, its page's buttons wait for it.
   */
  const send = useCallback(
    async (action: () => Promise<unknown>, holds = true): Promise<boolean> => {
      const at = holds ? made.current : ++made.current
      setError(null)
      if (holds) setPending((count) => count + 1)
      try {
        await action()
        return true
      } catch (failure) {
        if (!holds && at !== made.current) return false
        // A change that didn't go through: the definition last sent no longer stands over what the runtime kept.
        if (!holds) setSent(null)
        setError(failed(failure))
        const projectId = cache.getQueryData<AutomationSnapshot>(keys.automation(automationId))?.automation.projectId
        void cache.invalidateQueries({ queryKey: keys.automation(automationId) })
        if (projectId !== undefined) void cache.invalidateQueries({ queryKey: keys.automations(projectId) })
        return false
      } finally {
        if (holds) setPending((count) => count - 1)
      }
    },
    [cache, automationId],
  )

  /** The definition its page shows, by its number: with a change made in this same press, before the page has drawn it, the one that makes. */
  const revisionShown = () =>
    changing.current === null ? view?.revision : cache.getQueryData<AutomationSnapshot>(keys.automation(automationId))?.automation.revision

  return {
    view,
    error: error ?? (read.error === null ? null : failed(read.error)),
    pending: pending > 0,
    change: (definition) => {
      const options = reviewOptions(definition.work)
      const previous = reviewOptions(view?.definition.work)
      const choice = scope !== null || options.requested !== previous.requested || options.pushes !== previous.pushes ? options : null
      const write = ++scopeWrite.current
      if (choice !== null) setScope(choice)
      // Shown at once, in what the window keeps of it; and beside it until a read has it, as one already on its way would write over that.
      shown((was) => ({ ...editedBy(was, definition), ...definedAs(was, definition) }))
      setSent((was) => ({
        definition,
        revision: was?.revision ?? view?.revision ?? 0,
        open: (was?.open ?? 0) + 1,
      }))
      const change = client.changeAutomation({ automationId, definition })
      changing.current = change
      return send(() => change, false).then(async (through) => {
        if (changing.current === change) changing.current = null
        setSent((was) => (was === null ? was : { ...was, open: Math.max(0, was.open - 1) }))
        if (choice === null || write !== scopeWrite.current) return through
        await cache.refetchQueries({ queryKey: keys.automation(automationId), exact: true })
        if (write === scopeWrite.current) {
          setScope(null)
          setSent(null)
        }
        return through
      })
    },
    // As its page shows it (`revision`): one the coordinator changed since is refused, and read again.
    turnOn: () => {
      const seen = revisionShown()
      shown((was) => ({ ...was, ...shownAs.on, pausedBy: null, pauseReason: null }))
      void send(async () => {
        await changing.current
        return client.turnOnAutomation({ automationId, ...(seen === undefined ? {} : { revision: seen }) })
      })
    },
    pause: () => {
      shown((was) => ({ ...was, ...shownAs.paused, pausedBy: 'person', pauseReason: null }))
      void send(() => client.pauseAutomation({ automationId }))
    },
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: busy from the press, the run shows once the runtime has started it.
    runNow: () => {
      const seen = revisionShown()
      void send(async () => {
        await changing.current
        return client.runAutomationNow({ automationId, ...(seen === undefined ? {} : { revision: seen }) })
      })
    },
    setPostsReviews: (on) => {
      shown((was) => ({ ...was, postsReviews: on }))
      void send(() => client.setAutomationPostsReviews({ automationId, on }))
    },
  }
}

/** What a new automation starts as: blank, the person's usual lead, every weekday at 9:00, its task ending on this computer, with every limit's default. */
export const blankDefinition = (
  lead: AutomationStep,
  zone: string = Intl.DateTimeFormat().resolvedOptions().timeZone,
): AutomationDefinition => ({
  name: '',
  prompt: '',
  schedule: FIRST_SCHEDULE,
  zone,
  lead,
  work: FIRST_WORK,
  ...AUTOMATION_DEFAULTS,
})

export interface NewAutomationModel {
  readonly definition: AutomationDefinition
  readonly change: (definition: AutomationDefinition) => void
  readonly error: string | null
  readonly pending: boolean
  /** Makes it, on; its id once made, null where it couldn't be. */
  readonly turnOn: () => Promise<string | null>
  /** Makes it, proposed: kept, off until it is turned on, and tried once from its page; its id once made. */
  readonly save: () => Promise<string | null>
}

/** A new one from a starter: its name, prompt, schedule and what it ends in; the rest as a blank one's. */
export const starterDefinition = (lead: AutomationStep, starter: Starter): AutomationDefinition => ({
  ...blankDefinition(lead),
  name: starter.name,
  prompt: starter.prompt,
  schedule: starter.schedule,
  work: starter.work,
})

export const useNewAutomation = (projectId: string, lead: AutomationStep, starter?: Starter): NewAutomationModel => {
  const { client, cache } = useServices()
  const [definition, setDefinition] = useState(() => (starter === undefined ? blankDefinition(lead) : starterDefinition(lead, starter)))
  const [error, setError] = useState<string | null>(null)
  const [pending, setPending] = useState(false)
  const make = async (on: boolean): Promise<string | null> => {
    setError(null)
    setPending(true)
    try {
      return await client.makeAutomation({ projectId, definition: { ...definition, name: definition.name.trim() }, on })
    } catch (failure) {
      setError(failed(failure))
      return null
    } finally {
      setPending(false)
      void cache.invalidateQueries({ queryKey: keys.automations(projectId) })
    }
  }
  return {
    definition,
    change: setDefinition,
    error,
    pending,
    /* oxlint-disable althar/press-at-once -- Opening what only the answer names: its page, by the id it is made under. The form stays, busy, so a refusal lands in it. */
    turnOn: () => make(true),
    save: () => make(false),
    /* oxlint-enable althar/press-at-once */
  }
}

/** What the person does to an automation from its card in the coordinator's thread, each by the card's item where it asks. */
export interface AutomationActions {
  /** As the card showed it (`revision`): one the coordinator changed since is refused. */
  readonly turnOn: (automationId: string, itemId?: string, revision?: number) => Promise<void>
  readonly pause: (automationId: string) => Promise<void>
  readonly runNow: (automationId: string, itemId?: string, revision?: number) => Promise<void>
  readonly undo: (itemId: string) => Promise<void>
  readonly change: (automationId: string, definition: AutomationDefinition) => Promise<void>
}

/** The actions, reading again the automations they move once done: the thread's card reads itself again as the feed says. */
export const useAutomationActions = (projectId: string): AutomationActions => {
  const { client, cache } = useServices()
  const then = (automationId?: string) => {
    void cache.invalidateQueries({ queryKey: keys.automations(projectId) })
    if (automationId !== undefined) void cache.invalidateQueries({ queryKey: keys.automation(automationId) })
  }
  return {
    /* oxlint-disable althar/press-at-once -- The thread's card shows each press at once and holds it until it is read (AutomationInThread): these only read again once answered. */
    turnOn: (automationId, itemId, revision) =>
      client
        .turnOnAutomation({ automationId, ...(itemId === undefined ? {} : { itemId }), ...(revision === undefined ? {} : { revision }) })
        .finally(() => then(automationId)),
    pause: (automationId) => client.pauseAutomation({ automationId }).finally(() => then(automationId)),
    runNow: (automationId, itemId, revision) =>
      client
        .runAutomationNow({ automationId, ...(itemId === undefined ? {} : { itemId }), ...(revision === undefined ? {} : { revision }) })
        .finally(() => then(automationId)),
    undo: (itemId) => client.undoAutomationChange({ itemId }).finally(() => then()),
    change: (automationId, definition) => client.changeAutomation({ automationId, definition }).finally(() => then(automationId)),
    /* oxlint-enable althar/press-at-once */
  }
}
