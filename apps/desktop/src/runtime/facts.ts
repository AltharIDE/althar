import type { Host } from '@althar/runtime/host'
import { Effect } from 'effect'

import { adapterOf, repositoryNames, type RuntimeFacts } from '../main/report/facts'

/*
 * What the runtime knows that a report needs (DEV-61), for the main process,
 * which asks: each agent's version, its adapter's and whether it is signed
 * in; the profile's migrations; the thread the report is about, by its task
 * and project; the latest turns that ended with an error, by their ids; and
 * the names of the person's projects and repositories, only so the main
 * process can hide them. Never what anyone wrote, and never who an agent is
 * signed in as. The runtime reads them (`Host.facts`, `Host.names`); which
 * adapter runs each agent, and which names a report hides, are the app's.
 */

/**
 * The names of the person's projects and repositories, alone, for the main
 * process to hide in a crash report (main/diagnostics/crashReports.ts): the store is the
 * runtime's alone while it runs, so main can't read them itself.
 */
export const runtimeNames = (host: Host) =>
  Effect.map(
    host.names,
    ({ projects, bindings, locations, folders }) =>
      ({
        projects: projects.flatMap((project) => [project.name, project.slug]),
        repositories: repositoryNames({ bindings, locations, folders }),
      }) satisfies Pick<RuntimeFacts, 'projects' | 'repositories'>,
  )

export const runtimeFacts = (host: Host, threadId: string | null) =>
  Effect.gen(function* () {
    const facts = yield* host.facts(threadId)
    const names = yield* runtimeNames(host)
    return {
      agents: facts.agents.map((agent) => ({
        id: agent.id,
        name: agent.name,
        version: agent.version,
        adapter: adapterOf(agent.id),
        signIn: agent.signIn,
      })),
      migrations: facts.migrations,
      ...names,
      thread: facts.thread,
      turns: facts.turns,
    } satisfies RuntimeFacts
  })
