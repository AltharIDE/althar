import { DiffLineKind, Icon } from '@althar/ui/foundations'
import { Delta, HoverCard, Path } from '@althar/ui/primitives'
import { Diff, type DiffLine, type DiffNote, type DiffPick } from '@althar/ui/thread'
import { type KeyboardEvent, useEffect, useRef, useState } from 'react'

import { answerFor } from '../answers.ts'
import { fileOf, hunkOf } from '../change.ts'
import { SOURCES } from '../record.ts'
import { CAPTIONS, type Excerpt } from '../story.ts'
import s from './Hunk.module.css'

/*
 * A hunk, or a stretch of one, as every direction shows it: its file and
 * what it does in a line over the kit's Diff. Its line numbers pick lines,
 * Shift widening; selecting words in it offers "Why this?" beside them.
 * Either way, what is asked is answered under the lines, in place: the
 * rationale where the task's record has it, each source named and quoted on
 * hover, or what the code says where the record is silent, saying so. An
 * answer can go on to the lead as a comment on those lines.
 */

/** The lines of a hunk from `from` to `to` of the file as it is now, under a header of their own; lines taken out between them too. */
export const excerptOf = (excerpt: Excerpt): ReadonlyArray<DiffLine> => {
  const hunk = hunkOf(excerpt.hunk)
  if (excerpt.from === undefined || excerpt.to === undefined) return hunk.lines
  const { from, to } = excerpt
  let at = hunk.from - 0.5
  const kept = hunk.lines.slice(1).filter((line) => {
    if (line.kind === DiffLineKind.Removed) return at + 0.5 >= from && at + 0.5 <= to
    if (line.kind === DiffLineKind.Hunk) return false
    at = line.new
    return at >= from && at <= to
  })
  const where = /@@[^@]*@@ ?(.*)$/.exec(hunk.lines[0]?.kind === DiffLineKind.Hunk ? hunk.lines[0].text : '')?.[1] ?? ''
  const first = kept[0]
  const oldStart = first === undefined ? 1 : first.kind === DiffLineKind.Added ? 1 : first.kind === DiffLineKind.Hunk ? 1 : first.old
  const header = { kind: DiffLineKind.Hunk, text: `@@ -${oldStart} +${from} @@ ${from > 1 ? where : ''}` } as DiffLine
  return [header, ...kept]
}

/** An added line drawn as a line of code, for a file that is new. */
const plain = (line: DiffLine): DiffLine =>
  line.kind === DiffLineKind.Added ? { kind: DiffLineKind.Context, old: line.new, new: line.new, text: line.text } : line

/** A line's number, as a question names it: the file as it is now, or as it was for a line taken out. */
const numberOf = (line: DiffLine | undefined) =>
  line === undefined || line.kind === DiffLineKind.Hunk
    ? null
    : line.kind === DiffLineKind.Removed
      ? { n: line.old, old: true }
      : { n: line.new, old: false }

interface Asked {
  readonly id: number
  readonly pick: DiffPick
  readonly question: string
  readonly sent: boolean
}

const SUGGESTED = ['Why this way?', 'What breaks without it?'] as const

export interface HunkProps {
  readonly excerpt: Excerpt
  /** Its file above it: off where the file is said already. */
  readonly showPath?: boolean
  /** Its line of what it does: off where it is said already. */
  readonly caption?: boolean
  /** Folded until asked for: what a tool made. */
  readonly folded?: boolean
  /** Read: its file's name quieter. */
  readonly read?: boolean
  readonly className?: string
}

let asks = 0

export function Hunk({ excerpt, showPath = true, caption = true, folded = false, read = false, className }: HunkProps) {
  const hunk = hunkOf(excerpt.hunk)
  const file = fileOf(hunk.path)
  // A new file reads as code, its lines untinted: its head says it is new.
  const isNew = file?.status === 'added'
  const lines = isNew
    ? excerptOf(excerpt)
        .filter((line) => line.kind !== DiffLineKind.Hunk)
        .map(plain)
    : excerptOf(excerpt)
  const [picking, setPicking] = useState<{ readonly anchor: number; readonly focus: number } | null>(null)
  const [asked, setAsked] = useState<ReadonlyArray<Asked>>([])
  const [open, setOpen] = useState(!folded)
  const [chip, setChip] = useState<{ readonly x: number; readonly y: number; readonly pick: DiffPick } | null>(null)
  const root = useRef<HTMLDivElement>(null)
  const pick = picking === null ? null : { from: Math.min(picking.anchor, picking.focus), to: Math.max(picking.anchor, picking.focus) }
  const raw = excerptOf(excerpt)
  const add = raw.filter((line) => line.kind === DiffLineKind.Added).length
  const del = raw.filter((line) => line.kind === DiffLineKind.Removed).length

  const ask = (at: DiffPick, question: string) => {
    asks += 1
    setAsked((now) => [...now, { id: asks, pick: at, question, sent: false }])
    setPicking(null)
    setChip(null)
    window.getSelection()?.removeAllRanges()
  }

  // Words selected in the diff offer "Why this?" beside them, for the lines they run over.
  useEffect(() => {
    const onUp = () => {
      const selection = window.getSelection()
      const here = root.current
      if (selection === null || here === null || selection.isCollapsed || selection.rangeCount === 0) return setChip(null)
      const ends = [selection.anchorNode, selection.focusNode].map((node) => {
        let one = node instanceof Element ? node : (node?.parentElement ?? null)
        while (one !== null && one !== here && one.querySelector(':scope > [data-at]') === null) one = one.parentElement
        const at = one?.querySelector<HTMLElement>(':scope > [data-at]')?.dataset.at
        return at === undefined || !here.contains(one) ? null : Number(at)
      })
      const [a, b] = ends
      if (a == null || b == null) return setChip(null)
      const rect = selection.getRangeAt(0).getBoundingClientRect()
      const box = here.getBoundingClientRect()
      setChip({
        x: Math.min(rect.right - box.left + 6, box.width - 120),
        y: rect.bottom - box.top + 6,
        pick: { from: Math.min(a, b), to: Math.max(a, b) },
      })
    }
    document.addEventListener('mouseup', onUp)
    return () => document.removeEventListener('mouseup', onUp)
  }, [])

  const range = (at: DiffPick) => {
    const first = numberOf(lines[at.from])
    const last = numberOf(lines[at.to])
    return { from: first?.n ?? 1, to: last?.n ?? first?.n ?? 1, old: first?.old === true && last?.old === true }
  }
  const named = (at: DiffPick) => {
    const { from, to } = range(at)
    return from === to ? `Line ${from}` : `Lines ${from}–${to}`
  }

  const notes: DiffNote[] = [
    ...asked.map((one) => ({
      key: `ask-${one.id}`,
      line: 0,
      at: one.pick.to,
      node: (
        <AnswerNote
          asked={one}
          where={named(one.pick)}
          answer={(() => {
            const { from, to, old } = range(one.pick)
            return answerFor(hunk.path, from, to, old, excerpt.hunk)
          })()}
          onClose={() => setAsked((now) => now.filter((other) => other.id !== one.id))}
          onSend={() => setAsked((now) => now.map((other) => (other.id === one.id ? { ...other, sent: true } : other)))}
          onMore={(question) => ask(one.pick, question)}
        />
      ),
    })),
    ...(pick === null
      ? []
      : [
          {
            key: 'asking',
            line: 0,
            at: pick.to,
            node: <AskBox where={named(pick)} onAsk={(question) => ask(pick, question)} onCancel={() => setPicking(null)} />,
          },
        ]),
  ]

  return (
    <div ref={root} className={[s.hunk, className].filter(Boolean).join(' ')} data-hunk={excerpt.hunk}>
      {(showPath || caption) && (
        <div className={s.head}>
          {showPath && (
            <span className={s.file} data-read={read || undefined}>
              <Path path={hunk.path} className={s.path} dirClassName={s.dir} />
              {file?.status === 'added' && <span className={s.status}>New</span>}
              <Delta {...(add > 0 ? { add } : {})} {...(del > 0 ? { del } : {})} className={s.delta} />
            </span>
          )}
          {caption && CAPTIONS[excerpt.hunk] !== undefined && <p className={s.caption}>{inlineCode(CAPTIONS[excerpt.hunk] ?? '')}</p>}
        </div>
      )}
      {open ? (
        <Diff
          lines={lines}
          path={hunk.path}
          notes={notes}
          className={s.diff}
          {...(isNew ? {} : { fold: 6 })}
          picked={pick}
          onPick={(at, extend) => {
            setChip(null)
            setPicking((now) =>
              extend && now !== null ? { ...now, focus: at } : now?.anchor === at && now.focus === at ? null : { anchor: at, focus: at },
            )
          }}
        />
      ) : (
        <button type="button" className={s.unfold} onClick={() => setOpen(true)}>
          Show what the tool made
        </button>
      )}
      {chip !== null && (
        <button
          type="button"
          className={s.chip}
          style={{ left: chip.x, top: chip.y }}
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => ask(chip.pick, 'Why this?')}
        >
          <Icon name="think" size={13} />
          Why this?
        </button>
      )}
    </div>
  )
}

/** Words with `code` in backticks drawn as code. */
export const inlineCode = (text: string) =>
  text.split(/(`[^`]+`)/).map((part, at) =>
    part.startsWith('`') && part.endsWith('`') ? (
      <code key={at} className={s.code}>
        {part.slice(1, -1)}
      </code>
    ) : (
      part
    ),
  )

function AskBox({ where, onAsk, onCancel }: { where: string; onAsk: (question: string) => void; onCancel: () => void }) {
  const [text, setText] = useState('')
  const field = useRef<HTMLInputElement>(null)
  useEffect(() => field.current?.focus(), [])
  const keys = (event: KeyboardEvent) => {
    if (event.key === 'Enter' && text.trim() !== '') {
      event.preventDefault()
      onAsk(text.trim())
    } else if (event.key === 'Escape') {
      event.preventDefault()
      event.stopPropagation()
      onCancel()
    }
  }
  return (
    <div className={s.ask} data-own-escape>
      <div className={s.askRow}>
        <Icon name="think" size={14} className={s.askIcon} />
        <input
          ref={field}
          className={s.field}
          value={text}
          placeholder={`Ask about ${where.toLowerCase()}…`}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={keys}
        />
      </div>
      <div className={s.suggested}>
        {SUGGESTED.map((one) => (
          <button key={one} type="button" className={s.suggestion} onClick={() => onAsk(one)}>
            {one}
          </button>
        ))}
      </div>
    </div>
  )
}

/** How long the answer takes to start, and each word after: a quick agent reading the record. */
const THINK = 650
const WORD = 22

function AnswerNote({
  asked,
  where,
  answer,
  onClose,
  onSend,
  onMore,
}: {
  asked: Asked
  where: string
  answer: ReturnType<typeof answerFor>
  onClose: () => void
  onSend: () => void
  onMore: (question: string) => void
}) {
  const words = answer.text.split(' ')
  const [shown, setShown] = useState(0)
  const [more, setMore] = useState('')
  useEffect(() => {
    let count = 0
    let timer: ReturnType<typeof setTimeout>
    const next = () => {
      count += 1
      setShown(count)
      if (count < words.length) timer = setTimeout(next, WORD)
    }
    timer = setTimeout(next, THINK)
    return () => clearTimeout(timer)
  }, [words.length])
  const done = shown >= words.length
  return (
    <div className={s.answer} data-own-escape>
      <div className={s.answerHead}>
        <Icon name="think" size={14} className={s.askIcon} />
        <span className={s.question}>{asked.question}</span>
        <span className={s.where}>{where}</span>
        <button type="button" className={s.close} aria-label="Close" onClick={onClose}>
          <Icon name="close" size={12} />
        </button>
      </div>
      {shown === 0 ? (
        <div className={s.thinking} aria-label="Reading the task’s record" />
      ) : (
        <p className={s.text}>
          {words.map((word, at) => (
            <span key={at} className={s.word} data-in={at < shown || undefined}>
              {inlineCode(word)}{' '}
            </span>
          ))}
        </p>
      )}
      <div className={s.foot} data-in={done || undefined}>
        {answer.sources.length > 0 ? (
          <span className={s.sources}>
            <span className={s.sourcesName}>From</span>
            {answer.sources.map((id) => {
              const source = SOURCES[id]
              if (source === undefined) return null
              return (
                <HoverCard key={id} width={320} card={<span className={s.quote}>{inlineCode(source.quote)}</span>}>
                  <button type="button" className={s.source} data-kind={source.kind}>
                    <Icon
                      name={
                        source.kind === 'review'
                          ? 'check'
                          : source.kind === 'commit'
                            ? 'commit'
                            : source.kind === 'plan'
                              ? 'list'
                              : source.kind === 'rules'
                                ? 'file'
                                : 'chat'
                      }
                      size={11}
                    />
                    {source.label}
                  </button>
                </HoverCard>
              )
            })}
          </span>
        ) : (
          <span className={s.fromCode}>
            <Icon name="info" size={12} />
            Not in the task’s record: read from the code
          </span>
        )}
        <span className={s.footActions}>
          <input
            className={s.more}
            value={more}
            placeholder="Ask more…"
            onChange={(event) => setMore(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter' && more.trim() !== '') {
                onMore(more.trim())
                setMore('')
              }
            }}
          />
          {asked.sent ? (
            <span className={s.sent}>
              <Icon name="check" size={12} /> In your comments
            </span>
          ) : (
            <button type="button" className={s.send} onClick={onSend}>
              <Icon name="comment" size={12} /> Comment to the lead
            </button>
          )}
        </span>
      </div>
    </div>
  )
}
