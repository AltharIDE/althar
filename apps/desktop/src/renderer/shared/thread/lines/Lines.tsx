import { FailedLogs, logLines, Markdown, NoteDetails, SystemLine, SystemLineDetail, SystemLineRow, SystemLineRows } from '@althar/ui/thread'

import { clock } from '../../words/time'
import { linkedWords } from '../noteLinks'
import { SettingChangeOf } from '../SettingChangeOf'
import { type Line, type LineMore, type LinesBlock, summaryOf, wordsOf } from './foldLines'
import s from './Lines.module.css'

/*
 * What Althar did between two messages (foldLines.ts), as the kit's quiet line:
 * one thing alone opens to the whole of it, several to a row each. What a
 * row's few words already say in full doesn't open, and has its links.
 */

/** The whole of one thing: its sentence, logs and raw answer; the summary a compaction kept; a setting, with Undo. */
function More({ id, more }: { id: string; more: LineMore }) {
  switch (more.kind) {
    case 'summary':
      return (
        <div className={s.summary}>
          <Markdown source={more.text} />
        </div>
      )
    case 'setting':
      return <SettingChangeOf change={more.change} itemId={id} />
    case 'said':
      return (
        <div className={s.said}>
          {more.text !== '' && <p>{linkedWords(more.text, more.links)}</p>}
          {more.logs !== undefined && (
            <FailedLogs
              logs={more.logs.map((log) => ({
                name: log.name,
                url: log.url,
                lines: log.log === null ? null : logLines(log.log),
                missing: log.missing,
              }))}
            />
          )}
          {more.details !== undefined && <NoteDetails>{more.details}</NoteDetails>}
        </div>
      )
  }
}

const Row = ({ line }: { line: Line }) => (
  <SystemLineRow
    data-item={line.id}
    words={line.more === null ? linkedWords(wordsOf(line), line.links) : wordsOf(line)}
    {...(line.at === null ? {} : { when: { at: clock(line.at), iso: line.at } })}
  >
    {line.more === null ? undefined : <More id={line.id} more={line.more} />}
  </SystemLineRow>
)

export function Lines({ block }: { block: LinesBlock }) {
  const { lines } = block
  const now = block.now === null ? {} : { now: block.now }
  const items = { 'data-items': lines.map((line) => line.id).join(' ') }
  const [only] = lines
  if (only !== undefined && lines.length === 1) {
    const said = summaryOf(block) === '' ? '' : wordsOf(only)
    return only.more === null ? (
      <SystemLine {...items} words={said} said={linkedWords(said, only.links)} {...now} />
    ) : (
      <SystemLine {...items} words={said} {...now}>
        <SystemLineDetail>
          <More id={only.id} more={only.more} />
        </SystemLineDetail>
      </SystemLine>
    )
  }
  return (
    <SystemLine {...items} words={summaryOf(block)} {...now}>
      <SystemLineRows>
        {lines.map((line) => (
          <Row key={line.id} line={line} />
        ))}
      </SystemLineRows>
    </SystemLine>
  )
}
