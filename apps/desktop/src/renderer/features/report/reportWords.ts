import { words } from '@althar/words'
import type { ReportItem } from '@althar/ui/chrome'

import type { AgentSignIn } from '../../../main/report/facts'
import type { ReportContext, ReportPreview } from '../../../main/report/bundle'
import type { ProblemAbout } from '../../data/Services'
import { device } from '../../shared/words/device'

/*
 * Report a problem's words, and how what the person is reporting reads:
 * where in the window it was asked from (from what it is about and the
 * place in the window's address), and every item that goes with it, as See
 * what's sent lists them.
 */

const said = words.app.projects.report

export const text = {
  ...said,
  value: {
    ...said.value,
    signIn: { ...said.value.signIn, not_installed: said.value.signIn.not_installed(device.this) } satisfies Record<AgentSignIn, string>,
    notHere: said.value.notHere(device.this),
  },
}

/** Where the window is, from the place in its address (the router keeps it in the hash): the screen and the ids it names. */
export const placeOf = (hash: string): Pick<ReportContext, 'screen' | 'projectId' | 'threadId'> => {
  const path = hash.replace(/^#/, '').split('?')[0] ?? ''
  const thread = /^\/threads\/([^/]+)/.exec(path)
  if (thread !== null) return { screen: 'task', projectId: null, threadId: decodeURIComponent(thread[1] ?? '') }
  const project = /^\/projects\/([^/]+)(?:\/(rules|repositories))?/.exec(path)
  if (project !== null) return { screen: project[2] ?? 'project', projectId: decodeURIComponent(project[1] ?? ''), threadId: null }
  if (/^\/settings(?:\/|$)/.test(path)) return { screen: 'settings', projectId: null, threadId: null }
  return { screen: 'home', projectId: null, threadId: null }
}

/** What the report says about where it was asked from. */
export const contextOf = (about: ProblemAbout, hash: string): ReportContext => {
  switch (about.kind) {
    case 'update':
      return { screen: 'update', projectId: null, taskId: null, threadId: null, about: text.aboutUpdate(about.reason) }
    case 'failed':
      return { screen: 'task', projectId: about.projectId, taskId: about.taskId, threadId: about.threadId, about: about.what }
    case 'asked':
      // The menu and the quick settings float over any screen, so it is where the window is: the Settings tab, a project, a task.
      return { ...placeOf(hash), taskId: null, about: null }
  }
}

/** The screen and its ids, as a line. */
const screenLine = (context: ReportContext) =>
  [text.screens[context.screen] ?? context.screen, context.taskId, context.threadId, context.projectId]
    .filter((part): part is string => part !== null)
    .join(', ')

/** Every item that goes, as See what's sent lists them; the switches decide which of the last ones go. */
export const itemsOf = (preview: ReportPreview): ReadonlyArray<ReportItem> => [
  { id: 'app', label: text.item.app, value: text.value.app(preview.app.version, preview.app.electron) },
  { id: 'system', label: text.item.system, value: text.value.system(preview.app.os, preview.app.arch) },
  ...(preview.agents === null
    ? [{ id: 'agents', label: text.item.agents, value: text.value.noRuntime }]
    : preview.agents.map((agent) => ({
        id: `agent-${agent.id}`,
        label: agent.name,
        value:
          agent.signIn === 'not_installed'
            ? text.value.notHere
            : text.value.agent([
                text.value.version(agent.version),
                ...(agent.adapter === null ? [] : [text.value.adapter(agent.adapter)]),
                text.value.signIn[agent.signIn],
              ]),
      }))),
  { id: 'screen', label: text.item.screen, value: screenLine(preview.context) },
  ...(preview.migrations === null
    ? []
    : [{ id: 'profile', label: text.item.profile, value: text.value.migrations(preview.migrations.count, preview.migrations.last) }]),
  { id: 'install', label: text.item.install, value: preview.installId },
  ...(preview.screenshot
    ? [{ id: 'screenshot', label: text.item.screenshot, value: text.value.screenshot, with: 'screenshot' as const }]
    : []),
  { id: 'errors', label: text.item.errors, value: text.value.errors(preview.errors), with: 'logs' as const },
  ...preview.logs.map((log) => ({
    id: `log-${log.name}`,
    label: `${log.name}.log`,
    value: text.value.log(log.bytes),
    with: 'logs' as const,
  })),
]
