import type { Notebook, NotebookCell, NotebookOutput } from '@althar/documents'
import { memo, type MouseEvent, type ReactNode, useEffect, useMemo, useRef, useState } from 'react'

import { cx } from '../../lib/dom/cx'
import { CodeLines } from '../../thread/Code/CodeLines'
import { Markdown, type MarkdownFile } from '../../thread/Markdown/Markdown'
import { Bar } from '../FileViewer/Bar'
import type { FileViewerText } from '../text'
import { cleanOutput } from './html'
import s from './Notebook.module.css'

/** The extension a language's code is coloured by. */
const EXTENSIONS: Readonly<Record<string, string>> = {
  python: 'py',
  julia: 'jl',
  r: 'r',
  javascript: 'js',
  typescript: 'ts',
  scala: 'scala',
  rust: 'rs',
}

/** How many cells are drawn at once: the rest as the person comes near them. */
const AT_ONCE = 24

/** The pictures it carries show; one it only names stays its words, since showing it would ask a server for it. */
const CARRIED: MarkdownFile = {
  folder: '',
  image: ({ path, alt }) => (path.startsWith('data:image/') ? <img className={s.picture} src={path} alt={alt} /> : alt),
}

/** A notebook as it was saved: its words, its code, and what each cell last printed. Nothing in it runs. */
export function NotebookView({
  notebook,
  onLink,
  before,
  text: t,
}: {
  notebook: Notebook
  onLink: (url: string) => void
  before?: ReactNode
  text: FileViewerText
}) {
  const [drawn, setDrawn] = useState(AT_ONCE)
  const end = useRef<HTMLDivElement>(null)
  const more = drawn < notebook.cells.length
  useEffect(() => {
    if (end.current === null || !more) return undefined
    const near = new IntersectionObserver((entries) => entries.some((one) => one.isIntersecting) && setDrawn((was) => was + AT_ONCE), {
      rootMargin: '1200px 0px',
    })
    near.observe(end.current)
    return () => near.disconnect()
  }, [more, drawn])
  const path = `cell.${EXTENSIONS[notebook.language] ?? 'txt'}`
  return (
    <>
      {before !== undefined && <Bar start={before} />}
      <div className={s.notebook} tabIndex={0}>
        {notebook.cells.length === 0 && <p className={s.empty}>{t.empty}</p>}
        {notebook.cells.slice(0, drawn).map((cell, index) => (
          <Cell key={index} cell={cell} path={path} onLink={onLink} text={t} />
        ))}
        {more && <div ref={end} />}
      </div>
    </>
  )
}

const Cell = memo(function Cell({
  cell,
  path,
  onLink,
  text: t,
}: {
  cell: NotebookCell
  path: string
  onLink: (url: string) => void
  text: FileViewerText
}) {
  if (cell.kind === 'markdown')
    return (
      <div className={s.words}>
        <Markdown source={cell.text} size="panel" file={CARRIED} />
      </div>
    )
  if (cell.kind === 'raw') return <pre className={s.raw}>{cell.text}</pre>
  const lines = cell.text.replace(/\n$/, '')
  return (
    <div className={s.code}>
      <span className={s.count}>{t.ran(cell.count)}</span>
      <div className={s.box}>
        {lines !== '' && (
          <div className={s.source}>
            <CodeLines path={path} read={{ text: lines, from: 1, total: lines.split('\n').length, cut: false }} />
          </div>
        )}
        {cell.outputs.map((output, index) => (
          <Output key={index} output={output} onLink={onLink} text={t} />
        ))}
      </div>
    </div>
  )
})

function Output({ output, onLink, text: t }: { output: NotebookOutput; onLink: (url: string) => void; text: FileViewerText }) {
  switch (output.kind) {
    case 'text':
      return <pre className={cx(s.printed, output.stream === 'stderr' && s.aside)}>{output.text.replace(/\n$/, '')}</pre>
    case 'picture':
      return (
        <div className={s.drawn}>
          <img className={s.picture} src={output.url} alt={output.alt} />
        </div>
      )
    case 'markdown':
      return (
        <div className={s.result}>
          <Markdown source={output.text} size="panel" file={CARRIED} />
        </div>
      )
    case 'html':
      return <Html html={output.html} onLink={onLink} />
    case 'error':
      return (
        <pre className={cx(s.printed, s.failed)} aria-label={t.errorOutput}>
          {output.trace === '' ? `${output.name}: ${output.message}` : output.trace}
        </pre>
      )
  }
}

function Html({ html, onLink }: { html: string; onLink: (url: string) => void }) {
  const clean = useMemo(() => cleanOutput(html), [html])
  const follow = (event: MouseEvent<HTMLDivElement>) => {
    const link = event.target instanceof Element ? event.target.closest('a') : null
    if (link === null) return
    event.preventDefault()
    if (link.href !== '') onLink(link.href)
  }
  return <div className={s.html} onClick={follow} dangerouslySetInnerHTML={{ __html: clean }} />
}
