import type { Pages } from '@althar/documents'
import { type FormEvent, lazy, type ReactNode, type RefObject, Suspense, useCallback, useEffect, useId, useRef, useState } from 'react'

import { cx } from '../../lib/dom/cx'
import { ActionButton } from '../../primitives/ActionButton/ActionButton'
import { Problem } from '../../primitives/Problem/Problem'
import { Segmented } from '../../primitives/Segmented/Segmented'
import { Skeleton } from '../../primitives/Skeleton/Skeleton'
import { type FileFormat, formatOf } from '../../lib/files/formats'
import { type Opened, useOpened } from '../opened'
import type { Place } from '../Pages/PagesView'
import { type Readers, readers as real, type Trouble, type ViewedSource } from '../readers'
import { type FileViewerText, fileViewerText } from '../text'
import s from './FileViewer.module.css'

/*
 * A file, shown where the person is: PDF, Word, Excel, PowerPoint, a notebook, a table, a picture, a film or a sound.
 * The same wherever one opens, and only to look at: nothing in it runs, and nothing it shows is changed.
 */

/* Each is loaded as the first file of its kind opens. */
const PagesView = lazy(() => import('../Pages/PagesView').then((one) => ({ default: one.PagesView })))
const SheetView = lazy(() => import('../Sheet/SheetView').then((one) => ({ default: one.SheetView })))
const NotebookView = lazy(() => import('../Notebook/NotebookView').then((one) => ({ default: one.NotebookView })))
const RowsView = lazy(() => import('../Rows/RowsView').then((one) => ({ default: one.RowsView })))
const PictureView = lazy(() => import('../Media/PictureView').then((one) => ({ default: one.PictureView })))
const PlayerView = lazy(() => import('../Media/PlayerView').then((one) => ({ default: one.PlayerView })))

export interface ViewedFile extends ViewedSource {
  /** Its name, which says what it is shown as. */
  readonly name: string
  /** What tells one version of it from another, where its address doesn't: a new one is read again in its place. */
  readonly version?: string
}

export interface FileViewerProps {
  /** The file; null where a change deleted it, and `before` is all there is. */
  file: ViewedFile | null
  /** As it was before a change, shown apart from as it is now: null where the change added it. */
  before?: ViewedFile | null
  /** Opens it in the app its kind has on this computer. Without it, there is no such button. */
  onOpen?: () => void
  /** Its app was asked for and didn't open: said over the file. */
  unopened?: boolean
  /** Follows a link in it out of Althar: a new window by default, which the app hands to the person's browser. */
  onLink?: (url: string) => void
  /** What reads each kind: a test gives its own. */
  readers?: Readers
  text?: Partial<FileViewerText>
  className?: string
}

const elsewhere = (url: string) => void window.open(url, '_blank', 'noopener,noreferrer')

export function FileViewer({
  file,
  before,
  onOpen,
  unopened = false,
  onLink = elsewhere,
  readers = real,
  text,
  className,
}: FileViewerProps) {
  const t = { ...fileViewerText, ...text }
  const [version, setVersion] = useState<'before' | 'after'>('after')
  const both = file !== null && before !== undefined && before !== null
  const shown = both && version === 'before' ? before : (file ?? before ?? null)
  const place = useRef<Place>({ page: 0, down: -1, zoom: null })
  if (shown === null) return null
  const format = formatOf(shown.name)
  if (format === null) return null
  const choice = both ? (
    <Segmented<'before' | 'after'>
      label={t.versions}
      value={version}
      onChange={setVersion}
      options={[
        { value: 'before', label: t.before },
        { value: 'after', label: t.after },
      ]}
    />
  ) : undefined
  return (
    <div className={cx(s.viewer, className)} data-file-viewer={format}>
      {unopened && (
        <Problem banner className={s.unopened}>
          {t.unopened}
        </Problem>
      )}
      <Shown
        // Another file, or its other version, starts afresh; a newer version of this one takes its place.
        key={`${shown.name} ${both ? version : ''}`}
        file={shown}
        format={format}
        place={place}
        before={choice}
        onOpen={onOpen}
        onLink={onLink}
        readers={readers}
        text={t}
      />
    </div>
  )
}

interface ShownProps {
  file: ViewedFile
  format: FileFormat
  place: RefObject<Place>
  before: ReactNode
  onOpen: (() => void) | undefined
  onLink: (url: string) => void
  readers: Readers
  text: FileViewerText
}

function Shown(props: ShownProps) {
  switch (props.format) {
    case 'pdf':
    case 'word':
    case 'slides':
      return <Paged {...props} format={props.format} />
    case 'sheet':
      return <Sheet {...props} />
    case 'notebook':
      return <Cells {...props} />
    case 'table':
      return <Rows {...props} />
    case 'picture':
    case 'photo':
    case 'video':
    case 'audio':
      return <Media {...props} format={props.format} />
  }
}

const keyOf = (file: ViewedFile) => `${file.url} ${file.version ?? ''}`
const close = (one: { readonly close: () => void }) => one.close()

/** Its words for a trouble: an Office file that is locked is opened by its own app alone. */
const said = (trouble: Trouble, format: FileFormat, t: FileViewerText) =>
  trouble === 'password' && format !== 'pdf' ? t.locked : t.trouble[trouble]

function Paged({ format, ...props }: ShownProps & { format: 'pdf' | 'word' | 'slides' }) {
  const { file, readers, text: t } = props
  const [password, setPassword] = useState<string | null>(null)
  const opened = useOpened<Pages>(
    `${keyOf(file)} ${password ?? ''}`,
    (signal, onProgress) =>
      format === 'pdf' ? readers.pdf(file, signal, password === null ? {} : { password }) : readers[format](file, signal, onProgress),
    close,
  )
  if (format === 'pdf' && (opened.trouble === 'password' || opened.trouble === 'wrong-password'))
    return <Locked wrong={opened.trouble === 'wrong-password'} before={props.before} onPassword={setPassword} text={t} />
  return (
    <Waited opened={opened} format={format} {...props}>
      {(pages) => <PagesView pages={pages} place={props.place} onLink={props.onLink} before={props.before} text={t} />}
    </Waited>
  )
}

function Sheet(props: ShownProps) {
  const { file, readers, text: t } = props
  const opened = useOpened(keyOf(file), (signal, onProgress) => readers.sheet(file, signal, onProgress), close)
  return (
    <Waited opened={opened} {...props}>
      {(workbook) => <SheetView workbook={workbook} onLink={props.onLink} before={props.before} text={t} />}
    </Waited>
  )
}

function Cells(props: ShownProps) {
  const { file, readers, text: t } = props
  const opened = useOpened(keyOf(file), (signal, onProgress) => readers.notebook(file, signal, onProgress), nothing)
  return (
    <Waited opened={opened} {...props}>
      {(notebook) => <NotebookView notebook={notebook} onLink={props.onLink} before={props.before} text={t} />}
    </Waited>
  )
}

function Rows(props: ShownProps) {
  const { file, readers, text: t } = props
  const opened = useOpened(keyOf(file), (signal, onProgress) => readers.table(file, file.name, signal, onProgress), close)
  return (
    <Waited opened={opened} {...props}>
      {(table) => <RowsView table={table} name={file.name} before={props.before} text={t} />}
    </Waited>
  )
}

const nothing = () => {}

/** A picture, a film or a sound: the browser reads it by its address. */
function Media({ file, format, before, onOpen, text: t }: ShownProps & { format: 'picture' | 'photo' | 'video' | 'audio' }) {
  const [failed, setFailed] = useState<string | null>(null)
  const key = keyOf(file)
  const onFailed = useCallback(() => setFailed(key), [key])
  const playing = format === 'video' || format === 'audio'
  if (failed === key)
    return (
      <Failed before={before} onRetry={() => setFailed(null)} onOpen={onOpen} text={t}>
        {playing ? t.unplayable : t.trouble.damaged}
      </Failed>
    )
  return (
    <Suspense fallback={<Waiting before={before} format={format} text={t} progress={null} />}>
      {playing ? (
        <PlayerView key={key} kind={format} url={file.url} name={file.name} onFailed={onFailed} before={before} />
      ) : (
        <PictureView key={key} url={file.url} name={file.name} onFailed={onFailed} before={before} text={t} />
      )}
    </Suspense>
  )
}

/** The file once it is open, and until then where it will be, or why it isn't. */
function Waited<T>({
  opened,
  format,
  before,
  onOpen,
  text: t,
  children,
}: Pick<ShownProps, 'format' | 'before' | 'onOpen' | 'text'> & { opened: Opened<T>; children: (value: T) => ReactNode }) {
  if (opened.trouble !== null)
    return (
      <Failed
        before={before}
        onRetry={opened.trouble === 'too-large' || opened.trouble === 'password' ? undefined : opened.retry}
        onOpen={onOpen}
        text={t}
      >
        {said(opened.trouble, format, t)}
      </Failed>
    )
  const waiting = <Waiting before={before} format={format} text={t} progress={opened.progress} />
  return opened.value === null ? waiting : <Suspense fallback={waiting}>{children(opened.value)}</Suspense>
}

const megabytes = (bytes: number) => `${(bytes / 1e6).toFixed(1)} MB`

/** Its place while it opens: shown once that takes longer than a glance, in the shape of what is coming. */
function Waiting({
  before,
  format,
  progress,
  text: t,
}: {
  before: ReactNode
  format: FileFormat
  progress: Opened<unknown>['progress']
  text: FileViewerText
}) {
  return (
    <>
      <div className={s.bar}>{before}</div>
      <div className={s.waiting} data-format={format} role="status" aria-label={t.opening}>
        <span className={s.shape}>
          <Skeleton width="46%" height={14} />
          <Skeleton width="92%" />
          <Skeleton width="88%" />
          <Skeleton width="64%" />
        </span>
        {progress === null ? (
          <span className={s.slow}>{t.opening}</span>
        ) : (
          <span className={s.progress}>{t.read(megabytes(progress.read), megabytes(progress.total))}</span>
        )}
      </div>
    </>
  )
}

function Failed({
  before,
  onRetry,
  onOpen,
  text: t,
  children,
}: {
  before: ReactNode
  onRetry: (() => void) | undefined
  onOpen: (() => void) | undefined
  text: FileViewerText
  children: ReactNode
}) {
  return (
    <>
      {before !== undefined && <div className={s.bar}>{before}</div>}
      <div className={s.failed}>
        <Problem>{children}</Problem>
        <span className={s.actions}>
          {onRetry !== undefined && (
            <ActionButton icon="reload" onClick={onRetry}>
              {t.retry}
            </ActionButton>
          )}
          {onOpen !== undefined && (
            <ActionButton icon="external" onClick={onOpen}>
              {t.openApp}
            </ActionButton>
          )}
        </span>
      </div>
    </>
  )
}

/** A locked PDF asks for its password, which is kept no longer than it is open. */
function Locked({
  wrong,
  before,
  onPassword,
  text: t,
}: {
  wrong: boolean
  before: ReactNode
  onPassword: (password: string) => void
  text: FileViewerText
}) {
  const [typed, setTyped] = useState('')
  const field = useRef<HTMLInputElement>(null)
  const id = useId()
  useEffect(() => {
    if (wrong) field.current?.select()
  }, [wrong])
  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (typed !== '') onPassword(typed)
  }
  return (
    <>
      {before !== undefined && <div className={s.bar}>{before}</div>}
      <form className={s.failed} onSubmit={submit}>
        {wrong ? <Problem id={id}>{t.trouble['wrong-password']}</Problem> : <p id={id}>{t.trouble.password}</p>}
        <span className={s.actions}>
          <input
            ref={field}
            type="password"
            className={s.password}
            value={typed}
            placeholder={t.password}
            aria-label={t.password}
            aria-describedby={id}
            aria-invalid={wrong || undefined}
            autoComplete="off"
            onChange={(event) => setTyped(event.target.value)}
          />
          <ActionButton type="submit" disabled={typed === ''}>
            {t.unlock}
          </ActionButton>
        </span>
      </form>
    </>
  )
}
