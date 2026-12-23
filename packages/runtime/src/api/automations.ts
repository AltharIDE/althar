import type { ApiHandlers } from '@althar/contracts'
import { Effect } from 'effect'

import { Automations } from '../workflow/tasks/automations'
import type { ApiKit } from './kit'

/**
 * A project's automations: reading, making, changing, turning on, pausing, running and deleting them.
 * Undoing what the coordinator changed of one, and the switches for all of them.
 */
export const automationsHandlers = ({ actorId, api, cursorNow, settingLogged }: ApiKit) =>
  Effect.gen(function* () {
    const automations = yield* Automations
    return {
      GetAutomations: ({ projectId }) =>
        api(
          Effect.gen(function* () {
            const cursor = yield* cursorNow
            return { cursor, automations: yield* automations.list(projectId), allPaused: yield* automations.allPaused }
          }),
        ),
      GetAutomation: ({ automationId }) =>
        api(
          Effect.gen(function* () {
            const cursor = yield* cursorNow
            return { cursor, automation: yield* automations.read(automationId) }
          }),
        ),
      MakeAutomation: ({ projectId, definition, on }) =>
        api(
          Effect.map(
            automations.make({ projectId, definition, ...(on === undefined ? {} : { on }), actorId: actorId }),
            (automationId) => ({ automationId }),
          ),
        ),
      ChangeAutomation: ({ automationId, definition }) => api(automations.change(automationId, definition, actorId)),
      TurnOnAutomation: ({ automationId, itemId, revision }) => api(automations.turnOn(automationId, actorId, itemId, revision)),
      PauseAutomation: ({ automationId }) => api(automations.pause(automationId, actorId)),
      RunAutomationNow: ({ automationId, itemId, revision }) => api(automations.runNow(automationId, actorId, itemId, revision)),
      DeleteAutomation: ({ automationId }) => api(automations.remove(automationId, actorId)),
      UndoAutomationChange: ({ itemId }) => api(automations.undo(itemId, actorId)),
      SetAutomationPostsReviews: ({ automationId, on }) => api(automations.setPostsReviews(automationId, on, actorId)),
      // It wakes the automations' loop as it writes: said after.
      SetAutomationsPaused: ({ paused }) => api(settingLogged('automationsPaused', 'after')(automations.setAllPaused(paused))),
    } satisfies Partial<ApiHandlers>
  })
