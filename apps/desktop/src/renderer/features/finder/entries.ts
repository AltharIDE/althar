import { words } from '@althar/words'
import type { ProjectSummary, SearchDocument, ThreadSnapshot } from '@althar/contracts'
import { modKey, Room } from '@althar/ui/foundations'
import { SHORTCUT as DICTATE } from '../../shared/dictation/text'
import { sectionText } from '../settings/setting/sections'
import type { Context, Entry, Act, Go, Stand } from './model'

const text = words.app.projects.finderEntries

/** The states an issue's tracker names that are finished with. */
const FINISHED = new Set(['Merged', 'Done', 'Abandoned'])

const STANDS: Readonly<Record<string, Stand>> = {
  running: { word: text.stands.running, tone: 'live' },
  waiting: { word: text.stands.waiting, tone: 'signal' },
  ready: { word: text.stands.ready, tone: 'signal' },
  planned: { word: text.stands.planned, tone: 'quiet' },
  held: { word: text.stands.held, tone: 'quiet' },
  stopped: { word: text.stands.stopped, tone: 'quiet' },
  kept: { word: text.stands.kept, tone: 'quiet' },
  done: { word: text.stands.done, tone: 'quiet', over: true },
  abandoned: { word: text.stands.abandoned, tone: 'quiet', over: true },
  open: { word: text.stands.open, tone: 'quiet' },
  draft: { word: text.stands.draft, tone: 'quiet' },
  merged: { word: text.stands.merged, tone: 'quiet', over: true },
  closed: { word: text.stands.closed, tone: 'quiet' },
}

/** Where a row stands: a task's or pull request's state in the app's words, an issue's in its tracker's own. */
const standOf = (doc: SearchDocument): Stand | undefined =>
  doc.kind === 'issue'
    ? doc.state === ''
      ? undefined
      : { word: doc.state, tone: 'quiet', ...(FINISHED.has(doc.state) ? { over: true } : {}) }
    : STANDS[doc.state]

/** Stable identities for opening, folding a linked item into its task, and usage. */
const documentEntry = (doc: SearchDocument, projects: ReadonlyArray<ProjectSummary>): Entry => {
  const project = projects.find((one) => one.id === doc.projectId)
  const go: Go =
    doc.kind === 'note'
      ? { to: 'project', project: doc.projectId, room: Room.Settings, section: 'notes' }
      : doc.kind === 'conversation' || doc.taskId === null
        ? {
            to: 'project',
            project: doc.projectId,
            room: Room.Talk,
            ...(doc.itemId === null || doc.threadId === null ? {} : { at: doc.itemId, threadId: doc.threadId }),
          }
        : { to: 'task', slug: doc.threadId ?? '', ...(doc.itemId === null ? {} : { at: doc.itemId }) }
  const acts: Array<Act> = [{ id: 'open', title: doc.kind === 'said' ? text.openHere : text.open, icon: 'arrow', go }]
  if (doc.url !== null) acts.push({ id: 'host', title: text.openOnHost, icon: 'external', go: { to: 'external', url: doc.url } })
  acts.push({
    id: 'copy',
    title: text.copy,
    icon: 'copy',
    go: { to: 'copy', text: doc.url ?? (doc.kind === 'task' ? doc.ref : doc.title) },
  })
  if (doc.kind === 'task' && doc.state === 'running')
    acts.push({ id: 'stop', title: text.stop, icon: 'stop', danger: true, go: { to: 'command', command: 'stop', taskId: doc.taskId! } })
  if (doc.kind === 'task' && doc.state === 'stopped')
    acts.push({ id: 'resume', title: text.resume, icon: 'play', go: { to: 'command', command: 'resume', taskId: doc.taskId! } })
  return {
    id: doc.id,
    kind: doc.kind,
    title: doc.title,
    body: doc.body,
    icon:
      doc.kind === 'task'
        ? 'work'
        : doc.kind === 'pull'
          ? 'pr'
          : doc.kind === 'issue'
            ? 'issues'
            : doc.kind === 'note'
              ? 'quote'
              : 'comment',
    project: doc.projectId,
    projectName: project?.name ?? '',
    place: doc.taskId ?? `conversation:${doc.projectId}`,
    keys: doc.ref === '' ? [] : [doc.ref],
    also: doc.ref,
    facts: doc.kind === 'said' || doc.kind === 'pull' || doc.kind === 'issue' ? [doc.ref] : [],
    ago: Math.max(0, (Date.now() - Date.parse(doc.changedAt)) / 60000),
    ...(standOf(doc) === undefined ? {} : { stand: standOf(doc)! }),
    go,
    acts,
  }
}

/** Actions use the same runtime snapshot and ids as the task screen. */
export const withTaskActions = (entries: ReadonlyArray<Entry>, snapshot: ThreadSnapshot | undefined): ReadonlyArray<Entry> => {
  if (snapshot === undefined) return entries
  return entries.map((entry) => {
    if (entry.kind !== 'task' || entry.place !== snapshot.task.id) return entry
    const acts: Act[] = []
    for (const call of snapshot.attention)
      if (call.kind === 'permission')
        acts.push({
          id: `allow:${call.id}`,
          title: text.allow(call.command ?? call.title),
          icon: 'check',
          go: { to: 'allow', attentionId: call.id },
        })
    if (snapshot.task.phase === 'ready' || snapshot.task.mergeable === true)
      for (const change of snapshot.task.changes) {
        if (change.state === 'open' && change.head !== null && change.queued !== true)
          acts.push({
            id: `merge:${change.url}`,
            title: text.merge(`${change.prefix}${change.number}`),
            icon: 'after',
            go: { to: 'merge', taskId: snapshot.task.id, head: change.head, url: change.url },
          })
      }
    for (const action of ['stop', 'resume'] as const)
      if (snapshot.task.actions.includes(action))
        acts.push({
          id: action,
          title: action === 'stop' ? text.stop : text.resume,
          icon: action === 'stop' ? 'stop' : 'play',
          danger: action === 'stop',
          go: { to: 'command', command: action, taskId: snapshot.task.id },
        })
    return { ...entry, acts: [...acts, ...(entry.acts ?? []).filter((one) => one.id !== 'stop' && one.id !== 'resume')] }
  })
}

export const entriesFor = (
  documents: ReadonlyArray<SearchDocument>,
  projects: ReadonlyArray<ProjectSummary>,
  context: Context,
  files: ReadonlyArray<string>,
  fileThread: string | null,
): ReadonlyArray<Entry> => {
  const docs = documents.map((doc) => documentEntry(doc, projects))
  // Keep one task result for its linked records, searchable by every linked key.
  const linked = new Map<string, SearchDocument[]>()
  for (const doc of documents)
    if ((doc.kind === 'pull' || doc.kind === 'issue') && doc.taskId !== null)
      linked.set(doc.taskId, [...(linked.get(doc.taskId) ?? []), doc])
  const entries = docs.map((entry) =>
    entry.kind !== 'task'
      ? entry
      : {
          ...entry,
          keys: [...(entry.keys ?? []), ...(linked.get(entry.place ?? '') ?? []).map((one) => one.ref)],
          facts: (linked.get(entry.place ?? '') ?? []).map((one) => one.ref),
          also: [entry.also, ...(linked.get(entry.place ?? '') ?? []).map((one) => `${one.ref} ${one.title}`)].join(' '),
        },
  )
  const project = projects.find((one) => one.id === context.project)
  const places: Entry[] = [
    { id: 'place:home', kind: 'place', title: text.home, icon: 'work', scope: 'app', shortcut: modKey('1'), go: { to: 'home' } },
    ...projects.map((one): Entry => ({
      id: `project:${one.id}`,
      kind: 'place',
      title: one.name,
      icon: 'folder',
      project: one.id,
      projectName: one.name,
      go: { to: 'project', project: one.id },
    })),
    ...Object.entries(sectionText).map(([section, about]): Entry => ({
      id: `settings:${section}`,
      kind: 'place',
      title: about.title,
      icon: about.icon,
      also: text.settingsKeywords,
      facts: [text.settings],
      scope: 'app',
      go: { to: 'settings', section },
    })),
    {
      id: 'command:new-project',
      kind: 'action',
      title: text.newProject,
      icon: 'plus',
      shortcut: modKey('N'),
      scope: 'app',
      go: { to: 'command', command: 'new-project' },
    },
    {
      id: 'command:usage',
      kind: 'action',
      title: text.planUsage,
      icon: 'load',
      shortcut: modKey('U'),
      scope: 'app',
      go: { to: 'command', command: 'usage' },
    },
    {
      id: 'command:dictate',
      kind: 'action',
      title: text.dictate,
      icon: 'mic',
      also: text.dictateKeywords,
      shortcut: DICTATE,
      scope: 'app',
      go: { to: 'command', command: 'dictate' },
    },
  ]
  if (project !== undefined) {
    for (const [room, title, icon] of [
      [Room.Board, text.board, 'list'],
      [Room.Talk, text.conversation, 'comment'],
      [Room.Artifacts, text.artifacts, 'canvas'],
      [Room.Automations, text.automations, 'automation'],
      [Room.Settings, text.projectSettings, 'gear'],
    ] as const)
      places.push({
        id: `place:${project.id}:${room}`,
        kind: 'place',
        title,
        icon,
        project: project.id,
        projectName: project.name,
        scope: 'project',
        go: { to: 'project', project: project.id, room },
      })
    places.push({
      id: 'command:ask',
      kind: 'action',
      title: text.ask,
      icon: 'comment',
      scope: 'project',
      go: { to: 'ask', project: project.id, text: '' },
    })
  }
  const task = entries.find((one) => one.kind === 'task' && one.place === context.task)
  const taskActions = (task?.acts ?? [])
    .filter((one) => one.id !== 'open' && one.id !== 'copy')
    .map((one): Entry => ({
      ...one,
      id: `action:${task!.id}:${one.id}`,
      kind: 'action',
      scope: 'task',
      project: task!.project,
      projectName: task!.projectName,
    }))
  return [
    ...entries,
    ...places,
    ...taskActions,
    ...(fileThread === null
      ? []
      : files.map((path): Entry => ({
          id: `file:${fileThread}:${path}`,
          kind: 'file',
          title: path.split('/').at(-1) ?? path,
          also: path,
          icon: 'file',
          project: context.project ?? undefined,
          projectName: project?.name,
          facts: [path],
          go: { to: 'file', threadId: fileThread, path },
          acts: [
            { id: 'open', title: text.openInEditor, icon: 'external', go: { to: 'file', threadId: fileThread, path } },
            { id: 'copy', title: text.copyPath, icon: 'copy', go: { to: 'copy', text: path } },
          ],
        }))),
  ]
}
