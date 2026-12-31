import { type ApiHandlers, codedError, INSTRUCTIONS_LENGTH } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import type { Commands, Ledger } from '@althar/persistence-sqlite'
import { canTurnOff, connectedTelemetry } from '@althar/provider-adapters'
import { Effect, Option } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { Automations } from '../workflow/tasks/automations'
import { Installs, isInstalled } from '../agents/installs/installs'
import { AgentCatalog } from '../agents/installs/agentCatalog'
import { AgentTelemetry } from '../store/instance/agentTelemetry'
import { Agents } from '../store/instance/config'
import { Changes } from '../workflow/changes/changes'
import { coAuthorLine, coAuthorOn, setCoAuthor } from '../connections/codeHosts/credit'
import { plansAndReviewsOf, newProjectDefaultsOf, setPlansAndReviews, setNewProjectDefaults } from '../policy/plansAndReviews'
import { reviewSeal, setReviewSeal, setReviewSealStyle } from '../workflow/changes/pullRequestReview'
import { FolderCleanup } from '../workflow/tasks/folderCleanup'
import type { Instance } from '../store/instance/instance'
import { Busy } from '../workflow/busy/busy'
import { SettingsTools } from '../coordinator/tools/settingsTools'
import { postTeamReviews, runOutside, sendMidTurn, setPostTeamReviews, setRunOutside, setSendMidTurn } from '../workflow/reviews/reviews'
import { setShipRoute, shipRouteSetting } from '../workflow/runs/shipRoute'
import {
  declinePresetOffer,
  BUILT_IN,
  describe as describePreset,
  presetNames,
  editPreset,
  partsOfTask,
  presetsIn,
  removePreset,
  resetPreset,
  savePreset,
  tunePreset,
} from '../agents/models/presets'
import { Plans } from '../workflow/plans/plans'
import { presetModels } from '../agents/models/presetModels'
import { usableModels } from '../agents/models/usableModels'
import { agentsOff } from '../agents/models/preferences'
import { instructionsFor, instructionsOf, instructionsSaid, setInstructions } from '../policy/instructions'
import { NotFound } from '../kit/errors/errors'
import type { ApiKit } from './kit'

/**
 * The person's settings for every project: the settings read, each switch, presets and applying one.
 * The setting changes an agent asks for or made, answered and undone.
 */
export const settingsHandlers = ({ actorId, api, envelope, settingLogged }: ApiKit) =>
  Effect.gen(function* () {
    const plans = yield* Plans
    const sql = yield* SqlClient.SqlClient
    // What bringing a task's removed folder back needs (ADR-056).
    const folderStore = yield* Effect.context<SqlClient.SqlClient | Ledger | Instance | SecureRandom.SecureRandom>()
    const store = yield* Effect.context<SqlClient.SqlClient | Ledger | Commands | SecureRandom.SecureRandom>()
    /** A project the person's instructions are of: there, or not found. */
    const projectThere = (projectId: string) =>
      Effect.gen(function* () {
        const [project] = yield* sql<{ id: ProjectId }>`SELECT id FROM projects WHERE id = ${projectId}`
        if (project === undefined) return yield* new NotFound({ kind: 'project', id: projectId })
        return project.id
      })
    const cleanup = yield* FolderCleanup
    const pullRequests = yield* Changes
    const busy = yield* Busy
    const automations = yield* Automations
    const settingsTools = yield* SettingsTools
    const telemetry = yield* AgentTelemetry
    const agents = yield* Agents
    const installs = yield* Installs
    const catalog = yield* AgentCatalog
    /**
     * The agents here Althar can't turn telemetry off for, by name: a copy too old to heed it among them, or one that
     * doesn't say its version in time, and each connection the person saved, before its check first starts it.
     */
    const unstopped = Effect.gen(function* () {
      const { connections } = yield* catalog.read()
      const saved = new Set<string>(connections.map(({ connection }) => connection.id))
      const here = agents.list.map(({ definition }) => definition).filter((one) => !saved.has(one.id) && isInstalled(installs, one))
      const named = yield* Effect.forEach(
        here,
        (one) => {
          const { telemetry } = one.strategy
          const version =
            telemetry.kind === 'switched' && telemetry.since !== undefined
              ? Effect.map(Effect.timeoutOption(installs.version(one), '2 seconds'), Option.getOrNull)
              : Effect.succeed(null)
          return Effect.map(version, (said) => (canTurnOff(telemetry, said) ? [] : [one.name]))
        },
        { concurrency: 'unbounded' },
      )
      return [
        ...named.flat(),
        ...connections.flatMap(({ connection }) => (canTurnOff(connectedTelemetry(connection.registryId), null) ? [] : [connection.name])),
      ]
    })
    return {
      GetSettings: () =>
        api(
          Effect.gen(function* () {
            const on = yield* coAuthorOn
            const atOnce = yield* busy.atOnce
            const shipRoute = yield* shipRouteSetting
            return {
              plansAndReviews: yield* plansAndReviewsOf,
              newProjects: yield* newProjectDefaultsOf,
              coAuthor: { on, line: coAuthorLine },
              reviewSeal: yield* reviewSeal,
              postTeamReviews: yield* postTeamReviews,
              runOutside: yield* runOutside,
              sendMidTurn: yield* sendMidTurn,
              ...(shipRoute === undefined ? {} : { shipRoute }),
              automationsPaused: yield* automations.allPaused,
              folderWait: yield* cleanup.wait,
              agentTelemetry: {
                on: telemetry.on(),
                held: telemetry.held,
                noKnownWay: yield* unstopped,
              },
              agentsAtOnce: {
                count: atOnce.count,
                own: atOnce.own,
                machine: { count: atOnce.machine.count, cores: atOnce.machine.cores, memory: atOnce.machine.memory },
              },
            }
          }),
        ).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
      GetInstructions: ({ projectId }) =>
        api(
          Effect.gen(function* () {
            if (projectId === undefined) return [yield* instructionsOf(null)]
            return yield* instructionsFor({ projectId: yield* projectThere(projectId) })
          }),
        ).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
      SetInstructions: ({ commandId, projectId, body }) =>
        api(
          Effect.gen(function* () {
            // As long as a brief holds: the window stops there, so only a client of its own gets this far.
            if (instructionsSaid(body).length > INSTRUCTIONS_LENGTH)
              return yield* codedError({ _tag: 'InstructionsRefused', why: 'long', most: INSTRUCTIONS_LENGTH })
            const of = projectId === undefined ? null : yield* projectThere(projectId)
            const said = yield* envelope('settings.instructions', { projectId: of, body }, commandId)
            yield* Effect.provideContext(setInstructions({ envelope: said, projectId: of, body }), store)
          }),
        ).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
      SetCoAuthor: ({ on }) => api(settingLogged('coAuthor')(setCoAuthor(on))).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
      SetReviewSeal: ({ on }) => api(settingLogged('reviewSeal')(setReviewSeal(on))).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
      SetReviewSealStyle: ({ style }) =>
        api(settingLogged('reviewSeal')(setReviewSealStyle(style))).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
      // It wakes what waits for a place as it writes: said after.
      SetAgentsAtOnce: ({ count }) => api(settingLogged('agentsAtOnce', 'after')(busy.set(count))),
      SetPlansAndReviews: ({ commandId: _commandId, ...change }) =>
        api(settingLogged('plansAndReviews')(setPlansAndReviews(change))).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
      SetNewProjectDefaults: ({ commandId: _commandId, ...change }) =>
        api(settingLogged('newProjects')(setNewProjectDefaults(change))).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
      SetPostTeamReviews: ({ on }) =>
        api(settingLogged('postTeamReviews')(setPostTeamReviews(on))).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
      SetAgentTelemetry: ({ on }) => api(settingLogged('agentTelemetry', 'after')(telemetry.set(on))),
      SetSendMidTurn: ({ to }) =>
        api(settingLogged('sendMidTurn')(setSendMidTurn(to))).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
      SetShipRoute: ({ route }) =>
        api(settingLogged('shipRoute')(setShipRoute(route))).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
      SetRunOutside: ({ to }) => api(settingLogged('runOutside')(setRunOutside(to))).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
      AnswerSettingChange: ({ itemId, yes }) => api(settingsTools.answer(itemId, yes)),
      UndoSettingChange: ({ itemId }) => api(settingsTools.undo(itemId)),
      GetSettingChanges: ({ projectId }) => api(settingsTools.changed(projectId)),
      ApplyPreset: ({ planId, preset }) =>
        api(
          Effect.gen(function* () {
            const [plan] = yield* sql<{
              projectId: string
              taskId: string
            }>`SELECT project_id, task_id FROM task_plans WHERE id = ${planId}`
            const end = plan === undefined ? undefined : yield* pullRequests.endFor(plan.projectId, plan.taskId)
            return yield* plans.applyPreset(planId, preset, actorId, end)
          }),
        ),
      ListPresets: ({ projectId }) =>
        api(
          Effect.gen(function* () {
            const all = yield* presetsIn(projectId ?? null)
            // Each lead as people know its model, where the agents offer it.
            const models = presetModels(yield* usableModels(projectId ?? undefined).pipe(Effect.orElseSucceed(() => [])), yield* agentsOff)
            // The projects they're kept to, or can be, by name, for Settings to say.
            const named = new Map(
              (yield* sql<{ id: string; name: string }>`SELECT id, name FROM projects`).map((one) => [one.id, one.name] as const),
            )
            return all.map(({ fromProjectId, ...one }) => {
              const keptTo = one.projectId === null ? undefined : named.get(one.projectId)
              const from = fromProjectId == null ? undefined : named.get(fromProjectId)
              const built = one.tuned === true ? BUILT_IN.find((preset) => preset.id === one.id) : undefined
              return {
                ...one,
                about: describePreset(one.parts, models),
                ...presetNames(one.parts, models),
                ...(built === undefined ? {} : { asBuilt: { parts: built.parts, about: describePreset(built.parts, models) } }),
                ...(keptTo === undefined ? {} : { keptTo }),
                ...(from === undefined ? {} : { from }),
              }
            })
          }).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
        ),
      EditPreset: ({ id, name, parts, projectOnly }) =>
        api(Effect.provideContext(editPreset({ id, name, parts, ...(projectOnly === undefined ? {} : { projectOnly }) }), store)),
      SavePreset: ({ name, taskId, parts, projectOnly, asNew }) =>
        api(
          Effect.provideContext(
            Effect.gen(function* () {
              const from = taskId === undefined ? null : yield* partsOfTask(taskId)
              const kept = parts ?? from?.parts
              if (kept === undefined) return yield* codedError({ _tag: 'PresetRefused', why: 'nothing_kept' }, { reason: 'Invalid' })
              return yield* savePreset({
                name,
                parts: kept,
                projectId: projectOnly === true ? (from?.projectId ?? null) : null,
                fromTaskId: taskId ?? null,
                actorId: actorId,
                asNew,
              })
            }),
            folderStore,
          ),
        ),
      TunePreset: ({ id, tuning }) => api(Effect.provideContext(Effect.asVoid(tunePreset(id, tuning)), store)),
      ResetPreset: ({ id }) => api(Effect.provideContext(Effect.asVoid(resetPreset(id)), store)),
      RemovePreset: ({ id }) => api(Effect.provideContext(removePreset(id), folderStore)),
      DeclinePresetOffer: ({ taskId }) => api(Effect.provideContext(declinePresetOffer(taskId, actorId), folderStore)),
    } satisfies Partial<ApiHandlers>
  })
