import { useMemo, useState, type ReactNode } from 'react'

import { DocPanel } from '../thread/DocPanel/DocPanel'
import { Lightbox } from '../thread/Lightbox/Lightbox'
import { TablePanel } from '../thread/TablePanel/TablePanel'
import { ThreadShellProvider, type DocRef, type ImageRef, type StepRef, type TableRef, type ThreadShell } from '../thread/Shell/Shell'
import s from './ThreadFrame.module.css'

/*
 * A thread's column for stories: the reading width, and a working shell, so
 * a document opens in the side panel, a table too, and an image in the lightbox. A step's
 * thread is noted, not opened; the task face does that.
 */
export function ThreadFrame({ children, term = 'paper' }: { children: ReactNode; term?: 'paper' | 'dark' }) {
  const [doc, setDoc] = useState<DocRef | null>(null)
  const [images, setImages] = useState<{ readonly set: readonly ImageRef[]; readonly at: number } | null>(null)
  const [step, setStep] = useState<StepRef | null>(null)
  const shell = useMemo<ThreadShell>(
    () => ({
      openDoc: setDoc,
      openImage: (image, set = [image]) => setImages({ set, at: Math.max(set.indexOf(image), 0) }),
      openStep: setStep,
    }),
    [],
  )
  return (
    <ThreadShellProvider value={shell}>
      <div className={doc ? `${s.frame} ${s.withPanel}` : s.frame} data-term={term}>
        <div className={s.column}>
          {children}
          {step && <p className={s.note}>Opened the thread of {step.label}.</p>}
        </div>
        {doc?.table !== undefined ? (
          <TablePanel
            path={doc.path ?? ''}
            table={doc.table}
            source={{ text: sourceOf(doc.table), from: 1, total: doc.table.rows.length + 1, cut: false }}
            onClose={() => setDoc(null)}
          />
        ) : (
          doc && <DocPanel doc={doc} onClose={() => setDoc(null)} />
        )}
      </div>
      {images && <Lightbox images={images.set} defaultIndex={images.at} onClose={() => setImages(null)} />}
    </ThreadShellProvider>
  )
}

/** A table's rows as a CSV would write them, for its source in a story. */
const sourceOf = (table: TableRef) =>
  [table.head, ...table.rows]
    .map((row) => row.map((cell) => (/[",\n]/.test(cell) ? `"${cell.replaceAll('"', '""')}"` : cell)).join(','))
    .join('\n')

export const threadDecorator = (Story: () => ReactNode) => (
  <ThreadFrame>
    <Story />
  </ThreadFrame>
)
