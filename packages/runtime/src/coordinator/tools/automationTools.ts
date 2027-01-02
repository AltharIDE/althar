import {
  AUTOMATION_DEFAULTS,
  type AutomationDefinition,
  type AutomationSummary,
  isTimed,
  Schedule,
  scheduleInLine,
} from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { Effect, Schema } from 'effect'

import type { ToolAccess } from '../../agents/tools/toolServer'
import { ToolRefused } from '../../kit/errors/toolErrors'
import { localZone } from '../../kit/time/slots'
import { Instance } from '../../store/instance/instance'
import { addItem } from '../../store/threads/threads'
import { defineTool, POOL } from '../../store/tools/toolDefinition'
import { effort, stepOf, type StepPick } from '../../workflow/plans/stepPick'
import { AutomationRefused, Automations } from '../../workflow/tasks/automations'
import {
  ChangedAutomation,
  DAY_NAMES,
  type EndsIn,
  NamedAutomation,
  newPushes,
  ProposedAutomation,
  reviewRequested,
  type When,
  whenOn,
} from '../automationAsks'
import { personsWords, quoted } from '../taskActions'

/*
 * A project's automations, as its agents read, propose, change, pause and ask for them (docs/plans/automations.md). None
 * turns itself on, and no agent turns one on: that is the person's, from its card.
 */

/** A refusal of the automations' own, said to the coordinator as any tool's is. */
const toldOf = <A, R>(effect: Effect.Effect<A, unknown, R>) =>
  Effect.catch(effect, (error) => Effect.fail(error instanceof AutomationRefused ? new ToolRefused({ message: error.message }) : error))

/** When it runs, from what the coordinator says: days at a time, every hour at a minute past, or an event. */
const scheduleOf = (when: typeof When.Type) =>
  Effect.gen(function* () {
    const asked =
      when.on !== undefined
        ? {
            every: when.on,
            ...(when.on === 'issueLabeled' ? { label: when.label ?? '' } : {}),
            ...(when.on === 'issueLabeled' && when.label_match !== undefined ? { match: when.label_match } : {}),
            ...(when.only === undefined || when.only.length === 0 ? {} : { only: when.only }),
          }
        : when.every_hour_at !== undefined
          ? { every: 'hour', minute: when.every_hour_at }
          : {
              every: 'week',
              days: (when.days ?? DAY_NAMES).map((day) => DAY_NAMES.indexOf(day) + 1),
              at: /^\d:/.test(when.at ?? '') ? `0${when.at ?? ''}` : (when.at ?? ''),
            }
    return yield* Schema.decodeUnknownEffect(Schedule)(asked).pipe(
      Effect.mapError(
        () =>
          new ToolRefused({
            message:
              'Say when as days and a time, such as days ["monday", "friday"] and at "09:00" (leave days out for every day), as every_hour_at, the minutes past the hour, or as on, an event (on issueLabeled with its label), narrowed with only by what that event has.',
          }),
      ),
    )
  })

/** A step as an automation keeps it, from the model the coordinator names, as a plan's are named. */
const keptStep = (projectId: string, pick: typeof StepPick.Type, use: string) =>
  Effect.map(stepOf(projectId, pick, use), (step) => ({
    agentId: step.agentId,
    model: step.model,
    ...(step.effort === undefined ? {} : { effort: step.effort }),
  }))

/** What each run does, from what it ends in and its reviewer. Any agent may lead a review. */
const workOf = (
  projectId: string,
  endsIn: typeof EndsIn.Type,
  review: typeof StepPick.Type | null,
  asked: { readonly requested: boolean | undefined; readonly pushes: boolean | undefined },
) =>
  Effect.gen(function* () {
    if (endsIn === 'reviews')
      return {
        kind: 'review',
        ...(asked.requested ? { reviewRequested: true as const } : {}),
        ...(asked.pushes ? { newPushes: true as const } : {}),
      } as const
    if (asked.requested !== undefined || asked.pushes !== undefined)
      return yield* new ToolRefused({
        message: 'Only an automation that reviews pull requests can filter by requested reviewer or review new pushes.',
      })
    return {
      kind: 'task',
      review: review === null ? null : yield* keptStep(projectId, review, 'its reviewer'),
      end: endsIn === 'nothing' ? null : endsIn,
    } as const
  })

const minutesOf = (minutes: number | undefined) => {
  if (minutes === undefined) return Effect.succeed(AUTOMATION_DEFAULTS.minutes)
  if (minutes < 5 || minutes > 240) return Effect.fail(new ToolRefused({ message: 'minutes is between 5 and 240.' }))
  return Effect.succeed(minutes)
}

const nameChecked = (name: string) =>
  name.trim().length === 0 || name.trim().length > 60
    ? Effect.fail(new ToolRefused({ message: 'Give it a name of a few words, at most 60 characters: “Morning review”.' }))
    : Effect.succeed(name.trim())

/** An automation in a line, for the coordinator to read. */
const automationLine = (one: AutomationSummary) => {
  const stands =
    one.state === 'on'
      ? `on${one.nextAt !== null ? `, next at ${one.nextAt}` : isTimed(one.schedule) ? '' : ', looking every few minutes'}`
      : one.state === 'paused'
        ? one.pausedBy === 'itself'
          ? `paused itself: ${one.pauseReason ?? ''}`
          : 'paused by the person'
        : 'waiting for the person to turn it on'
  const last = one.latest[0]
  const work =
    one.work === 'review'
      ? isTimed(one.schedule) || one.schedule.every === 'pullRequestOpened'
        ? `${one.reviewRequested ? 'reviews only pull requests asking for your review' : 'a review of each new pull request'}${one.newPushes ? ', again once new commits are pushed' : ''}`
        : 'a review of the pull request it happened to'
      : 'a task from its prompt'
  return `- “${one.name}” (${one.id}): ${scheduleInLine(one.schedule)}, ${work}; ${stands}${last === undefined ? '' : `; last run ${last.state}${last.reason === null ? '' : `: ${last.reason}`}`}`
}

const listAutomations = (access: ToolAccess) =>
  Effect.gen(function* () {
    const automations = yield* Automations
    const all = yield* automations.list(access.projectId)
    if (all.length === 0) return 'The project has no automations.'
    return ['The project’s automations, on this computer:', ...all.map(automationLine)].join('\n')
  })

const proposeAutomation = (access: ToolAccess, asked: typeof ProposedAutomation.Type) =>
  Effect.gen(function* () {
    const automations = yield* Automations
    const instance = yield* Instance
    const name = yield* nameChecked(asked.name)
    const schedule = yield* scheduleOf(asked.when)
    const lead = yield* keptStep(access.projectId, asked.lead, 'its lead')
    const work = yield* workOf(access.projectId, asked.ends_in, asked.review ?? null, {
      requested: asked.review_requested,
      pushes: asked.new_pushes,
    })
    const definition: AutomationDefinition = {
      name,
      prompt: asked.prompt.trim(),
      schedule,
      zone: localZone(),
      lead,
      work,
      allowEverything: AUTOMATION_DEFAULTS.allowEverything,
      minutes: yield* minutesOf(asked.minutes),
      late: AUTOMATION_DEFAULTS.late,
    }
    yield* toldOf(
      automations.propose({
        projectId: access.projectId as ProjectId,
        threadId: access.threadId,
        definition,
        actorId: instance.coordinatorId,
      }),
    )
    return `Proposed the automation “${name}”, ${scheduleInLine(schedule)}. Nothing runs until the person turns it on from its card, where they can change it first or try it once; they see it there, so don't repeat it. Say in a sentence what each run will do.`
  })

const changeAutomation = (access: ToolAccess, asked: typeof ChangedAutomation.Type) =>
  Effect.gen(function* () {
    const automations = yield* Automations
    const instance = yield* Instance
    const now = yield* toldOf(automations.find(access.projectId, asked.automation))
    const lead = asked.lead === undefined ? now.definition.lead : yield* keptStep(access.projectId, asked.lead, 'its lead')
    const endsIn =
      asked.ends_in ??
      (now.definition.work.kind === 'review' ? 'reviews' : now.definition.work.end === null ? 'nothing' : now.definition.work.end)
    const reviewer =
      asked.review !== undefined
        ? asked.review
        : now.definition.work.kind === 'task' && now.definition.work.review !== null
          ? {
              agent: now.definition.work.review.agentId,
              ...(now.definition.work.review.model === null ? {} : { model: now.definition.work.review.model }),
            }
          : null
    const kept = now.definition.work.kind === 'review' ? now.definition.work : undefined
    const definition: AutomationDefinition = {
      ...now.definition,
      name: asked.name === undefined ? now.definition.name : yield* nameChecked(asked.name),
      prompt: asked.prompt?.trim() ?? now.definition.prompt,
      schedule: asked.when === undefined ? now.definition.schedule : yield* scheduleOf(asked.when),
      lead,
      work:
        asked.ends_in === undefined && asked.review === undefined && asked.review_requested === undefined && asked.new_pushes === undefined
          ? now.definition.work
          : yield* workOf(access.projectId, endsIn, reviewer, {
              requested: asked.review_requested ?? (endsIn === 'reviews' ? kept?.reviewRequested : undefined),
              pushes: asked.new_pushes ?? (endsIn === 'reviews' ? kept?.newPushes : undefined),
            }),
      minutes: asked.minutes === undefined ? now.definition.minutes : yield* minutesOf(asked.minutes),
    }
    const { again } = yield* toldOf(
      automations.changeFor({
        automationId: now.id,
        seen: now.revision,
        threadId: access.threadId,
        definition,
        actorId: instance.coordinatorId,
      }),
    )
    return again
      ? `Changed “${definition.name}”. It reaches further than before, so it waits for the person to turn it on again from its card, which shows what changed, with Undo.`
      : `Changed “${definition.name}”: it holds from its next run. Its card shows what changed, with Undo; there's no need to repeat it.`
  })

const pauseAutomation = (access: ToolAccess, asked: typeof NamedAutomation.Type) =>
  Effect.gen(function* () {
    const automations = yield* Automations
    const instance = yield* Instance
    const now = yield* toldOf(automations.find(access.projectId, asked.automation))
    if (now.state !== 'on') return `“${now.name}” isn't on, so there's nothing to pause.`
    yield* automations.pause(now.id, instance.coordinatorId)
    return `Paused “${now.name}”: nothing of it starts until the person turns it on again. A run under way finishes.`
  })

/** Said of one the person hasn't approved as it is: a small card would say only its name and when it runs. */
const waits = (name: string, press: string) =>
  `“${name}” waits for the person already: they haven't approved it as it is now, and nobody but them ${press}, from its own card, which shows it whole, or in Automations. Point them to it in a sentence.`

/*
 * Resuming an automation has it start by itself again, so a card asks the person, whatever they said: only they turn one on,
 * and only as they approved it.
 */
const resumeAutomation = (access: ToolAccess, asked: typeof NamedAutomation.Type) =>
  Effect.gen(function* () {
    const automations = yield* Automations
    const now = yield* toldOf(automations.find(access.projectId, asked.automation))
    if (now.state === 'on') return `“${now.name}” is on already.`
    if (now.state !== 'paused' || !(yield* automations.approved(now.id))) return waits(now.name, 'turns it on')
    yield* toldOf(automations.ask({ automationId: now.id, threadId: access.threadId, what: 'resume' }))
    return `Asked the person to resume “${now.name}” on a card: it runs again once they do. Say so in a sentence.`
  })

/*
 * Running an automation now spends the person's plan: on their word in this turn it happens at once, with a line saying so
 * (ADR-086), where it is on; otherwise a card asks them. One they haven't approved as it is waits for them on its own card.
 */
const runAutomation = (access: ToolAccess, asked: typeof NamedAutomation.Type) =>
  Effect.gen(function* () {
    const automations = yield* Automations
    const instance = yield* Instance
    const now = yield* toldOf(automations.find(access.projectId, asked.automation))
    if (!(yield* automations.approved(now.id))) return waits(now.name, 'runs it')
    const words = yield* personsWords(access)
    if (words === undefined || now.state !== 'on') {
      yield* toldOf(automations.ask({ automationId: now.id, threadId: access.threadId, what: 'run' }))
      return `Asked the person to run “${now.name}” now on a card: it starts once they do. Say so in a sentence.`
    }
    yield* toldOf(automations.runNow(now.id, instance.coordinatorId, undefined, now.revision))
    yield* addItem({ projectId: access.projectId as ProjectId, threadId: access.threadId }, 'notice', {
      source: 'runtime',
      severity: 'info',
      title: `Started a run of “${now.name}”, as you asked: ${quoted(words)}`,
    })
    return `Started a run of “${now.name}” now. A line in your thread says so; say it in a sentence.`
  })

/** The automations' tools, in the order an agent is shown them. */
export const automationTools = [
  defineTool({
    name: 'list_automations',
    roles: POOL,
    description:
      "The project's automations on this computer: work Althar starts by itself on a schedule, or on an event. Each with its id, when it runs, what each run does, where it stands (on with its next time, paused, paused itself and why, or waiting for the person to turn it on), and how its last run went.",
    input: { type: 'object', properties: {} },
    call: (_, access) => listAutomations(access),
  }),
  defineTool({
    name: 'propose_automation',
    roles: POOL,
    description:
      'Proposes an automation, when the person asks for work that should start by itself on a schedule ("every weekday at 9, review the new pull requests", "every Friday write release notes from what merged") or on an event ("review each pull request as it opens", "when checks fail on a pull request, fix them", "when an issue is labelled bug, look into it"). It runs on this computer while Althar is open, each run an ordinary task, starting after the person\'s own work. Give it a name of a few words; the prompt each run is asked, as the person said it, with what a lead needs; when (days and a time where the computer is, or every hour at a minute, never more often; or on an event, a run for each thing it happens to after it is turned on); the lead, as list_models writes it; and what each run ends in: nothing outside this computer (a report), a draft pull request, one ready for review, or reviews (on a schedule or pullRequestOpened, one review of each pull request opened by anyone but the person and not reviewed yet; on another pull request’s event, one of the pull request it happened to; its lead only reading, its review waiting for the person until they let it post). Nothing runs until the person turns it on from its card. Its task allows everything but pushing to the default branch.',
    input: {
      type: 'object',
      properties: {
        name: { type: 'string', maxLength: 60, description: 'A few words: “Morning review”.' },
        prompt: { type: 'string', description: "What each run's lead is asked, as the person would say it." },
        when: {
          type: 'object',
          description: 'Days and a time, every hour at a minute past, or an event.',
          properties: {
            days: {
              type: 'array',
              items: { type: 'string', enum: [...DAY_NAMES] },
              description: 'The days it runs; every day when left out.',
            },
            at: { type: 'string', description: 'The time it runs on those days, on a 24-hour clock: "09:00".' },
            every_hour_at: {
              type: 'integer',
              minimum: 0,
              maximum: 59,
              description: 'Instead of days and a time: every hour, at these minutes past.',
            },
            ...whenOn,
          },
        },
        lead: {
          type: 'object',
          properties: { model: { type: 'string', description: 'As list_models writes it.' }, effort },
          required: ['model'],
        },
        review: {
          type: ['object', 'null'],
          description: "A run's reviewer, which only reads, for a run that ends in a pull request; null or left out for none.",
          properties: { model: { type: 'string', description: 'As list_models writes it.' }, effort },
          required: ['model'],
        },
        ends_in: { type: 'string', enum: ['nothing', 'draft', 'ready', 'reviews'] },
        review_requested: reviewRequested,
        new_pushes: newPushes,
        minutes: { type: 'integer', minimum: 5, maximum: 240, description: 'How long a run may work at most; 45 when left out.' },
      },
      required: ['name', 'prompt', 'when', 'lead', 'ends_in'],
    },
    decode: ProposedAutomation,
    call: (asked, access) => proposeAutomation(access, asked),
  }),
  defineTool({
    name: 'change_automation',
    roles: POOL,
    description:
      "Changes one of the project's automations, by its id or its name, as the person asks: only what you give changes. Its card shows what it was, with Undo. A change that reaches further than before (anything but a shorter time) needs the person to turn it on again.",
    input: {
      type: 'object',
      properties: {
        automation: { type: 'string', description: 'Its id, as list_automations gives it, or its name.' },
        name: { type: 'string', maxLength: 60 },
        prompt: { type: 'string' },
        when: {
          type: 'object',
          properties: {
            days: { type: 'array', items: { type: 'string', enum: [...DAY_NAMES] } },
            at: { type: 'string' },
            every_hour_at: { type: 'integer', minimum: 0, maximum: 59 },
            ...whenOn,
          },
        },
        lead: { type: 'object', properties: { model: { type: 'string' }, effort }, required: ['model'] },
        review: { type: ['object', 'null'], properties: { model: { type: 'string' }, effort }, required: ['model'] },
        ends_in: { type: 'string', enum: ['nothing', 'draft', 'ready', 'reviews'] },
        review_requested: reviewRequested,
        new_pushes: newPushes,
        minutes: { type: 'integer', minimum: 5, maximum: 240 },
      },
      required: ['automation'],
    },
    decode: ChangedAutomation,
    call: (asked, access) => changeAutomation(access, asked),
  }),
  defineTool({
    name: 'pause_automation',
    roles: POOL,
    description:
      'Pauses one of the project’s automations, by its id or its name, when the person asks: nothing of it starts until they turn it on again. A run under way finishes.',
    input: { type: 'object', properties: { automation: { type: 'string' } }, required: ['automation'] },
    decode: NamedAutomation,
    call: (asked, access) => pauseAutomation(access, asked),
  }),
  defineTool({
    name: 'resume_automation',
    roles: POOL,
    description:
      'Asks the person to turn a paused automation on again, by its id or its name, when they want it back: a small card they press, whatever they said, since only they turn one on. One they haven’t approved as it is now waits on its own card.',
    input: { type: 'object', properties: { automation: { type: 'string' } }, required: ['automation'] },
    decode: NamedAutomation,
    call: (asked, access) => resumeAutomation(access, asked),
  }),
  defineTool({
    name: 'run_automation_now',
    roles: POOL,
    description:
      'Runs one of the project’s automations once now, by its id or its name, when the person asks: at once in a turn their message started, where it is on, else a small card they press, since a run spends their plan. One they haven’t approved as it is now waits on its own card.',
    input: { type: 'object', properties: { automation: { type: 'string' } }, required: ['automation'] },
    decode: NamedAutomation,
    call: (asked, access) => runAutomation(access, asked),
  }),
]
