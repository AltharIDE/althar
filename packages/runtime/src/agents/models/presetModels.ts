import { NEARLY_OUT } from '../accounts/limits'
import type { Route, UsableModel } from './usableModels'

/*
 * The models a preset's plan takes (`planFromPreset`): the agent's own id for a model the preset names, and a reviewer where
 * it needs one. The plan's own reviewer stays, whoever named it, whatever its maker; Althar picks one only where the plan has
 * none, or its own can't review: its agent turned off with no other way to its model, or it is the lead's own model. What it
 * picks is one it can start now (signed in, its provider not refusing the sign-in, its agent on), a plan's before one paid
 * per use, another maker's before the lead's, then with room, then the strongest. A swap says why, for the plan's card.
 */

/** An agent and a model there, as a step names them; a null model is the agent's own. */
export interface ModelPick {
  readonly agentId: string
  readonly model: string | null
}

/**
 * A reviewer as `reviewerFor` gives it, and a line for under its row on the card where the person should know something: where
 * it isn't the one the plan had, that one and why; where it is, but can't start now, what it needs.
 */
export interface ReviewerPick extends ModelPick {
  readonly note?: string
}

/** What a preset's plan needs of the models Althar can use now. */
export interface PresetModels {
  /** A model the preset names, as its agent lists it: `claude-opus-5-5` is the `claude-opus-5` Claude Code offers. Itself where it isn't listed. `reviews`: for a reviewer, whose model goes another way only on an agent that can review. */
  readonly named: (pick: ModelPick, reviews?: boolean) => ModelPick
  /** A model as people know it (Claude Opus 5.5), from what the agents offer; null where none of them offers it. */
  readonly nameOf: (pick: ModelPick) => string | null
  /**
   * A reviewer for a lead: the plan's own, same maker or not, unless it is the lead's own model or on an agent the person
   * turned off with no other way to its model; else one Althar can start now, as this module says it picks. Null where no
   * model but the lead's can be used.
   */
  readonly reviewerFor: (lead: ModelPick, planned: ModelPick | undefined) => ReviewerPick | null
}

/** A model's words without what ids and names write differently: `claude-opus-5-5`, `Claude Opus 5.5` and `anthropic/claude-opus-5.5` are one. */
const squash = (words: string): string => words.toLowerCase().replace(/[^a-z0-9]+/g, '')

/** Whether a model goes by these words: its id on any agent, its name as people know it, or its id in the scores' list. */
const goesBy = (model: UsableModel, words: string): boolean => {
  const wanted = squash(words.slice(words.lastIndexOf('/') + 1))
  if (wanted === '') return false
  return (
    squash(model.name) === wanted ||
    (model.fact !== null && squash(model.fact.slug.slice(model.fact.slug.lastIndexOf('/') + 1)) === wanted) ||
    model.routes.some((route) => squash(route.model.slice(route.model.lastIndexOf('/') + 1)) === wanted)
  )
}

/** The usable model a pick is: by its agent's own id for it, else by its name, either way written as the list writes it. */
const modelOf = (usable: ReadonlyArray<UsableModel>, pick: ModelPick): UsableModel | undefined => {
  if (pick.model === null) return undefined
  const model = pick.model
  return (
    usable.find((one) => one.routes.some((route) => route.agentId === pick.agentId && route.model === model)) ??
    usable.find((one) => one.routes.some((route) => route.agentId === pick.agentId) && goesBy(one, model))
  )
}

const nearlyOut = (route: Route | undefined) => route?.room != null && route.room.leftPercent < NEARLY_OUT

/**
 * A way work can start on now. Usable models are signed in already, on agents that are on; a provider that refused its
 * sign-in lately (OpenCode Zen) would stop the step until the person signs in again, so it is no way Althar takes by itself.
 */
const startable = (route: Route) => route.refusedProvider === undefined

/**
 * `off`: the agents the person turned off as a whole. None of their models is usable, so a preset that names one takes the
 * same model another way where one has it, and a plan's reviewer on one is kept only that way. `noReviewer`: the agents no
 * reviewer runs on (`noReader`), which a lead may be on all the same.
 */
export const presetModels = (
  usable: ReadonlyArray<UsableModel>,
  off: ReadonlyArray<string> = [],
  noReviewer: ReadonlyArray<string> = [],
): PresetModels => {
  /** The same model another way than the agent turned off, only one that can start now: none where every other way is refused. */
  const elsewhere = (model: string | null, takes = startable) =>
    (model === null ? undefined : usable.find((one) => goesBy(one, model)))?.routes.find(takes)
  /** A way a review can start on now. */
  const reviews = (route: Route) => startable(route) && !noReviewer.includes(route.agentId)
  const named = (pick: ModelPick, forReview = false): ModelPick => {
    if (off.includes(pick.agentId)) {
      const route = elsewhere(pick.model, forReview ? reviews : startable)
      return route === undefined ? pick : { agentId: route.agentId, model: route.model }
    }
    const route = modelOf(usable, pick)?.routes.find((one) => one.agentId === pick.agentId)
    return route === undefined ? pick : { agentId: route.agentId, model: route.model }
  }
  const nameOf = (pick: ModelPick) => modelOf(usable, pick)?.name ?? null
  return {
    named,
    nameOf,
    reviewerFor: (lead, planned) => {
      const own = modelOf(usable, lead)
      const isLead = (pick: ModelPick) =>
        (pick.agentId === lead.agentId && pick.model === lead.model) || (own !== undefined && modelOf(usable, pick) === own)
      // Why the plan's own doesn't stay, where it doesn't, for the card.
      let instead: string | undefined
      if (planned !== undefined) {
        const plannedName =
          nameOf(planned) ??
          (planned.model === null ? undefined : usable.find((one) => goesBy(one, planned.model ?? ''))?.name) ??
          planned.model?.split('/').at(-1) ??
          `${planned.agentId}’s own model`
        const cannot = noReviewer.includes(planned.agentId)
        if (cannot || off.includes(planned.agentId)) {
          // Its agent turned off, or no reviewer's: the same model another way, else another reviewer, said so.
          const route = elsewhere(planned.model, reviews)
          if (route !== undefined && !isLead({ agentId: route.agentId, model: route.model }))
            return { agentId: route.agentId, model: route.model }
          instead = `Instead of ${plannedName}: its agent ${cannot ? 'can’t review' : 'is off'}`
        } else if (isLead(planned)) {
          instead = `Instead of ${plannedName}, which leads it too`
        } else {
          // Whoever named it, whatever its maker: it stays, as its agent lists it, even where it can't start now (its provider
          // refused the sign-in, or it isn't listed), as the choice is the person's or a lead's. One whose way was refused
          // lately says so on the card, so they can sign in or pick another before it starts. One its agent turned off can't
          // stay, being no way at all.
          const kept = modelOf(usable, planned)
          if (kept === undefined) return planned
          const route = kept.routes.find((one) => one.agentId === planned.agentId) ?? kept.routes[0]!
          const pick = { agentId: route.agentId, model: route.model }
          // Its way refused lately: kept as named, and the card says what it needs before it can review.
          return route.refusedProvider === undefined
            ? pick
            : { ...pick, note: `Needs ${route.refusedProvider} signed in again before it can review` }
        }
      }
      // Althar picks: only a model with a way it can start now, on that way.
      const ways = usable.flatMap((model) => {
        const route = model.routes.find(reviews)
        return route === undefined || model === own ? [] : [{ model, route }]
      })
      const apart = (model: UsableModel) => own?.maker == null || model.maker !== own.maker
      const [best] = ways.toSorted(
        (a, b) =>
          // A plan's before one paid per use: never spending the person's money where a plan pays.
          Number(b.route.plan) - Number(a.route.plan) ||
          Number(apart(b.model)) - Number(apart(a.model)) ||
          Number(nearlyOut(a.route)) - Number(nearlyOut(b.route)) ||
          (b.model.fact?.intelligence ?? -1) - (a.model.fact?.intelligence ?? -1) ||
          a.model.name.localeCompare(b.model.name),
      )
      if (best === undefined) return null
      const pick = { agentId: best.route.agentId, model: best.route.model }
      return instead === undefined ? pick : { ...pick, note: instead }
    },
  }
}
