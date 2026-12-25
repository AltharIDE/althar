import { Ids, type ProjectId, newId } from '@althar/domain'
import type { Ledger } from '@althar/persistence-sqlite'
import { Context, Duration, Effect, Layer } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import type { Artifacts } from '../../store/artifacts/artifacts'
import { Background } from '../../kit/background/background'
import { RuntimeConfig } from '../../store/instance/config'
import { defineTool } from '../../store/tools/toolDefinition'
import { ToolServer } from '../../agents/tools/toolServer'
import { ToolRefused } from '../../kit/errors/toolErrors'
import { type ComputerOwner, computerCallOf, computerCallProblem, computerInput } from '../../kit/bridges/computerBridge'
import { keepPicture } from '../../store/artifacts/handed'
import { addItem } from '../../store/threads/threads'

/** The computer tool, as an agent reads it: what is on the display, and how an app is brought to the front, differ by system. */
export const computerDescription = (platform: NodeJS.Platform): string =>
  [
    'Use this computer’s apps as a person would. Start with status, then request access with a short reason saying what you will do: the person allows this computer once for the turn, every app and window, foreground input, and the primary display where it can be shared. Request again later in the turn to find windows opened since; it doesn’t ask again.',
    platform === 'darwin'
      ? 'Launch opens any installed app by its name ("Akiflow"), bundle id or path, or by an app id from the list, whether it is running or not, and brings back its window: the windows it returns have ids to observe. Observe a window for its elements and, with screenshot, a picture; observe "desktop" for a picture of the whole primary display (the Dock, the menu bar, Spotlight, dialogs), whose pixels are the coordinates for input to "desktop".'
      : 'Launch opens any installed app by its name ("Akiflow") or path, or by an app id from the list, whether it is running or not, and brings back its window: the windows it returns have ids to observe. Observe a window for its elements and, with screenshot, a picture; observe "desktop" for a picture of the whole primary display (the system’s bars, its launcher, dialogs), whose pixels are the coordinates for input to "desktop".',
    'Every input acts on the latest observation of its target: click an element or a point, type, key',
    platform === 'darwin'
      ? '(one key such as ["return"], or a chord such as ["cmd","space"]), scroll or drag; then observe again to check what happened. Keys and typing to "desktop" go to the app in front; while Althar’s window is in front only cmd+space (Spotlight) and cmd+tab reach it, so bring the app forward first: click it in the Dock or open it from Spotlight (launch opens an app in the background), or send the input to the app’s window with foreground: true, which also helps where background input to a window doesn’t land. The menu bar and system security prompts (granting a permission, a password) are the person’s: tell them what waits.'
      : '(one key such as ["return"], or a chord such as ["ctrl","l"]), scroll or drag; then observe again to check what happened. Keys and typing to "desktop" go to the app in front; while Althar’s window is in front they don’t reach it, so bring the app forward first: click it in the system’s bar (launch opens an app in the background), or send the input to the app’s window with foreground: true, which also helps where background input to a window doesn’t land. System security prompts (granting a permission, a password) are the person’s: tell them what waits.',
    'Get past what a person would, within this grant: close what’s new and onboarding screens, dismiss prompts and banners, open menus. Leave passwords and secure fields to the person. An app another task is using stays with it until its turn ends; input to the whole display waits while another task holds an app, and once sent, holds every app until this turn ends. Evidence keeps a selected screenshot in the task. Release returns control. Use page_* for the browser beside the conversation.',
  ].join(' ')

export class ComputerTools extends Context.Service<ComputerTools, object>()('@althar/runtime/ComputerTools') {
  static readonly layer = Layer.effect(
    ComputerTools,
    Effect.gen(function* () {
      const { computer, computerEnded } = yield* RuntimeConfig
      const tools = yield* ToolServer
      if (computer === undefined) return ComputerTools.of({})

      const context = yield* Effect.context<SqlClient.SqlClient | Artifacts | Ledger | SecureRandom.SecureRandom>()
      const sql = yield* SqlClient.SqlClient
      const refuse = (message: string) => new ToolRefused({ message })
      const owners = new Map<string, ComputerOwner>()
      if (computerEnded !== undefined) {
        const release = (owner: ComputerOwner) => {
          if (owners.get(owner.taskId) !== owner) return
          owners.delete(owner.taskId)
          computerEnded(owner)
        }
        yield* (yield* Background).every(
          'ComputerTools.release',
          Duration.seconds(1),
          Effect.gen(function* () {
            if (owners.size === 0) return
            const checking = [...owners.values()]
            const live = yield* sql<{ id: string }>`
              SELECT id FROM turn_deliveries WHERE id IN ${sql.in(checking.map((one) => one.turnId))} AND state = 'delivered'
            `.pipe(Effect.orElseSucceed(() => []))
            const active = new Set(live.map((one) => one.id))
            for (const owner of checking) if (!active.has(owner.turnId)) release(owner)
          }),
          { first: 'now' },
        )
      }

      yield* tools.serve([
        defineTool({
          name: 'computer',
          roles: ['lead', 'reviewer'],
          inChat: true,
          description: computerDescription(process.platform),
          input: computerInput,
          privateInput: true,
          cancelWithRequest: true,
          decode: (input) => {
            const parsed = computerCallOf(input)
            return parsed === null ? Effect.fail(refuse(computerCallProblem(input))) : Effect.succeed(parsed)
          },
          call: (parsed, access) =>
            Effect.gen(function* () {
              if (access.taskId === null || access.turnId == null) return yield* refuse('Computer use needs an active task turn.')
              const [task] = yield* sql<{ title: string; projectId: ProjectId }>`
            SELECT t.title, t.project_id FROM tasks t JOIN threads h ON h.task_id = t.id AND h.project_id = t.project_id
            JOIN turn_deliveries d ON d.thread_id = h.id AND d.project_id = t.project_id
            WHERE t.id = ${access.taskId} AND t.project_id = ${access.projectId}
              AND d.id = ${access.turnId} AND d.provider_session_id = ${access.sessionId}
              AND d.state = 'delivered' AND t.state NOT IN ('done', 'abandoned')
          `.pipe(Effect.mapError(() => refuse('Althar could not check the active task.')))
              if (task === undefined) return yield* refuse('Computer use needs an active task turn.')
              const owner = {
                taskId: access.taskId,
                sessionId: access.sessionId,
                threadId: access.threadId,
                turnId: access.turnId,
                title: task.title.slice(0, 240) || 'Task',
              }
              if (parsed.op === 'request' && computerEnded !== undefined) owners.set(owner.taskId, owner)
              const answer = yield* computer(owner, parsed).pipe(Effect.mapError(refuse))
              if (parsed.op === 'release') owners.delete(owner.taskId)
              if (answer.picture === undefined) return answer.text
              if (parsed.op === 'evidence') {
                const id = yield* newId(Ids.threadItem)
                const picture = yield* keepPicture(
                  { projectId: task.projectId, itemId: id, folders: [] },
                  Buffer.from(answer.picture.data, 'base64'),
                  answer.picture.mimeType,
                  parsed.caption,
                )
                if (picture.sha256 === null) return yield* refuse('Althar could not keep that picture.')
                yield* addItem(
                  { projectId: task.projectId, threadId: access.threadId, sessionId: access.sessionId, deliveryId: access.turnId },
                  'pictures',
                  { pictures: [{ caption: parsed.caption, picture }], source: 'computer' },
                  { id },
                ).pipe(Effect.mapError(() => refuse('Althar could not attach the picture to the task.')))
                return `Kept the screenshot in the task conversation. In finish_step evidence use computer_capture: ${id}.`
              }
              return { text: answer.text, image: answer.picture }
            }).pipe(Effect.provideContext(context)),
        }),
      ])
      return ComputerTools.of({})
    }),
  )
}
