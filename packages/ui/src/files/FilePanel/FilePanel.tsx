import { ActionButton } from '../../primitives/ActionButton/ActionButton'
import { SidePanel, SidePanelTitle, sidePanelText, type SidePanelText } from '../../primitives/SidePanel/SidePanel'
import { FileViewer, type FileViewerProps } from '../FileViewer/FileViewer'
import { nameOf } from '../../lib/files/formats'
import { type FileViewerText, fileViewerText } from '../text'
import s from './FilePanel.module.css'

export type FilePanelText = SidePanelText & FileViewerText

export const filePanelText: FilePanelText = { ...sidePanelText, ...fileViewerText }

export interface FilePanelProps extends Omit<FileViewerProps, 'text' | 'className'> {
  /** Where it is, as the person reads it. */
  path: string
  onClose: () => void
  text?: Partial<FilePanelText>
}

/** A file in the side panel: its name and where it is, a way into its own app, and the file. */
export function FilePanel({ path, onClose, text, ...viewed }: FilePanelProps) {
  const t = { ...filePanelText, ...text }
  const name = nameOf(path)
  return (
    <SidePanel
      label={name}
      onClose={onClose}
      text={t}
      head={
        <>
          <SidePanelTitle>{name}</SidePanelTitle>
          {name !== path && (
            <span className={s.path} title={path}>
              {path}
            </span>
          )}
        </>
      }
      actions={
        viewed.onOpen !== undefined && (
          <ActionButton icon="external" onClick={viewed.onOpen}>
            {t.openApp}
          </ActionButton>
        )
      }
    >
      <FileViewer {...viewed} text={t} className={s.viewer} />
    </SidePanel>
  )
}
