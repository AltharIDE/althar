import { useQuery } from '@tanstack/react-query'

import { deviceWords } from '@althar/ui/device'
import { Button, Menu, MenuItem, SplitButton } from '@althar/ui/primitives'
import { words } from '@althar/words'

import type { EditorPlace } from '@althar/contracts'

import { canCall } from '../../data/client'
import { type Services, useServices } from '../../data/Services'
import { usePreferences } from '../window/usePreferences'

/*
 * Opens a task's folder in one of the editors on this Mac, at a file and
 * line: the one Settings says files open in (the first found until one is
 * chosen), or another from its menu, which becomes the one they open in.
 * The system's file manager (Finder, File Explorer, Files) shows the file.
 * In a window on another computer's workspace, the editors here that open a
 * folder over SSH open the workspace's own, where the workspace says it is
 * (`PlaceInTask`, `PlaceOfCode`), through the SSH the window reaches it by.
 */

/** The system's file managers, by the names they are listed by: they show a file rather than open it. */
const FILE_MANAGERS: ReadonlyArray<string> = ['darwin', 'win32', 'linux'].map((platform) => deviceWords(platform).files)

export const text = {
  in: (name: string) =>
    FILE_MANAGERS.includes(name) ? words.app.conversation.openIn.showIn(name) : words.app.conversation.openIn.openIn(name),
  more: words.app.conversation.openIn.more,
}

export interface Editors {
  /** Every editor found here, in the order they are offered; Finder last. */
  readonly editors: ReadonlyArray<{ readonly id: string; readonly name: string }>
  /** The one files open in, or none until the editors are read, or where there are none. */
  readonly main: { readonly id: string; readonly name: string } | undefined
  /** Opens the task's folder in an editor, at a file and line where given, and keeps it as the one files open in. */
  readonly open: (editor: string, at?: { readonly path?: string; readonly line?: number }) => void
}

type Found = ReadonlyArray<{ readonly id: string; readonly name: string }>

/**
 * The editors here: this computer's own, or, in a window on another's workspace, those here that open its files over SSH; none
 * on a workspace too old to say where they are.
 */
const editorsOf = ({ client, host }: Pick<Services, 'client' | 'host'>): Promise<Found> =>
  client.connection === undefined
    ? client.listEditors()
    : canCall(client, 'PlaceInTask')
      ? (host.workspaces?.editors?.() ?? Promise.resolve([]))
      : Promise.resolve([])

/** Opens a place on another computer's workspace in an editor here, at a line: whether it opened. */
export const openOnWorkspace = async (
  { host }: Pick<Services, 'host'>,
  editor: string,
  place: EditorPlace | null,
  line?: number,
): Promise<boolean> =>
  place === null
    ? false
    : ((await host.workspaces?.openInEditor?.(editor, place.folder, place.file, place.file === null ? null : (line ?? null))) ?? false)

/** The editors found here, read once for the window; none until they are. */
export const useEditorList = (): Editors['editors'] => {
  const services = useServices()
  return useQuery({ queryKey: ['editors'], queryFn: () => editorsOf(services), staleTime: Number.POSITIVE_INFINITY }).data ?? []
}

/** The editors found on this Mac, with whether they are still being looked for, and looking again. */
export const useEditorsRead = () => {
  const services = useServices()
  const { cache } = services
  const query = useQuery({ queryKey: ['editors'], queryFn: () => editorsOf(services), staleTime: Number.POSITIVE_INFINITY })
  return {
    editors: query.data ?? [],
    /** Not read yet: no editors isn't known to be none. */
    loading: query.isPending,
    looking: query.isFetching,
    again: () => void cache.invalidateQueries({ queryKey: ['editors'] }),
  }
}

/** Each editor's icon by its id, read from the main process once for the window; an editor without one has none. */
export const useEditorPictures = (): Readonly<Record<string, string>> => {
  const { host } = useServices()
  const editors = useEditorList()
  const ids = editors.map((editor) => editor.id)
  return (
    useQuery({
      queryKey: ['editor-pictures', ...ids],
      queryFn: async () => {
        const pictures = await Promise.all(ids.map(async (id) => [id, await host.editorPicture(id).catch(() => null)] as const))
        return Object.fromEntries(pictures.filter((entry): entry is readonly [string, string] => entry[1] !== null))
      },
      enabled: ids.length > 0,
      staleTime: Number.POSITIVE_INFINITY,
    }).data ?? {}
  )
}

/** The editors on this Mac, the one files open in, and opening a task's folder in one. */
export const useEditors = (taskId: string): Editors => {
  const services = useServices()
  const { client } = services
  const { preferences, set } = usePreferences()
  const editors = useEditorList()
  const main = editors.find((editor) => editor.id === preferences.editor) ?? editors[0]
  const open = (editor: string, at: { readonly path?: string; readonly line?: number } = {}) => {
    if (editor !== preferences.editor) set('editor', editor)
    if (client.connection !== undefined) {
      void client
        .placeInTask({ taskId, ...(at.path === undefined ? {} : { path: at.path }) })
        .then((place) => openOnWorkspace(services, editor, place, at.line))
        .catch(() => false)
      return
    }
    void client.openInEditor({
      taskId,
      editor,
      ...(at.path === undefined ? {} : { path: at.path }),
      ...(at.line === undefined ? {} : { line: at.line }),
    })
  }
  return { editors, main, open }
}

export function OpenIn({ taskId, path, line }: { taskId: string; path?: string; line?: number }) {
  const { editors, main, open: openIn } = useEditors(taskId)
  if (main === undefined) return null
  const open = (editor: string) => openIn(editor, { ...(path === undefined ? {} : { path }), ...(line === undefined ? {} : { line }) })
  const others = editors.filter((editor) => editor.id !== main.id)
  if (others.length === 0)
    return (
      <Button size="small" onClick={() => open(main.id)}>
        {text.in(main.name)}
      </Button>
    )
  return (
    <SplitButton
      size="small"
      onClick={() => open(main.id)}
      moreLabel={text.more}
      menu={(trigger) => (
        <Menu trigger={trigger} label={text.more} align="end">
          {others.map((editor) => (
            <MenuItem key={editor.id} onSelect={() => open(editor.id)}>
              {text.in(editor.name)}
            </MenuItem>
          ))}
        </Menu>
      )}
    >
      {text.in(main.name)}
    </SplitButton>
  )
}
