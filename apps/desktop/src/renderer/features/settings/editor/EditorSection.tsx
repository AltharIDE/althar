import { Problem } from '@althar/ui/primitives'
import { OpenFilesIn } from '@althar/ui/setup'

import { useEditorPictures, useEditorsRead } from '../../../shared/code/OpenIn'
import { usePreferences } from '../../../shared/window/usePreferences'
import { device } from '../../../shared/words/device'
import { useHomeName } from '../../../shared/words/homeName'
import s from '../setting/Settings.module.css'
import { text } from '../setting/text'

/*
 * The editor files open in, a section of its own: each editor by its own icon on the section's panel, and what the
 * choice is for under its name's ⓘ. On another computer's home they are this computer's that open a folder over SSH,
 * and its files open there through the SSH the window reaches it by; an older home that can't say where they are
 * offers its update.
 */

export const editorText = {
  /** On another computer's home, whose files open here over SSH. */
  onHome: (home: string) => ({
    none: `No editor here opens ${home}’s files`,
    noneLine: `${home}’s files open in VS Code, Cursor, Windsurf or Zed on ${device.this}, through the SSH this window reaches it by. Install one, and it shows here.`,
    note: `A task’s files and its folder on ${home} open in this editor, over SSH.`,
  }),
}

export function EditorSection() {
  const home = useHomeName()
  const { preferences, set, failed } = usePreferences()
  const { editors, loading, looking, again } = useEditorsRead()
  const pictures = useEditorPictures()
  // Until they are read, none isn't known: nothing yet, not an empty state that gives way.
  if (loading) return null
  return (
    <>
      <OpenFilesIn
        {...(home.remote ? { text: editorText.onHome(home.name) } : {})}
        onLookAgain={again}
        looking={looking}
        editors={editors.map((editor) => ({
          value: editor.id,
          label: editor.name,
          ...(pictures[editor.id] === undefined ? {} : { picture: <img src={pictures[editor.id]} alt="" /> }),
        }))}
        value={editors.find((editor) => editor.id === preferences.editor)?.id ?? editors[0]?.id ?? null}
        onChange={(editor) => set('editor', editor)}
      />
      {failed && <Problem className={s.failed}>{text.failed}</Problem>}
    </>
  )
}
