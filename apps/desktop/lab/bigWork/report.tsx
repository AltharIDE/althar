import { useNavigate } from '@tanstack/react-router'

import { Icon, TaskStatus } from '@althar/ui/foundations'
import { TaskGlyph } from '@althar/ui/primitives'

import { RUN, titleOf } from './run.ts'
import s from './report.module.css'

/*
 * What one task passes on to another, in the thread that hears it: today the
 * thread says "From the coordinator" over any of them. Here, a task's report
 * to its lead is a line of its own, named by the task and marked by what it
 * says (done, ready, stopped, asking), and its lead's word to it says it came
 * from the lead. Both open the other task.
 */

type Kind = 'ready' | 'done' | 'failed' | 'asks' | 'lead'

const kindOf = (from: string, text: string): Kind =>
  from === RUN.title
    ? 'lead'
    : /ready to land/i.test(text)
      ? 'ready'
      : /ran out of memory|stopped|conflict/i.test(text)
        ? 'failed'
        : text.trim().endsWith('?')
          ? 'asks'
          : 'done'

const SAYS: Record<Kind, string> = { ready: 'Ready to land', done: '', failed: 'Stopped', asks: 'Asks', lead: 'Its lead' }

function Line({ id, from, text }: { id: string; from: string; text: string }) {
  const navigate = useNavigate()
  const kind = kindOf(from, text)
  const slug = from === RUN.title ? RUN.slug : (SLUGS.get(from) ?? null)
  return (
    <div className={s.report} data-item={id} data-kind={kind}>
      <span className={s.mark} aria-hidden="true">
        {kind === 'asks' || kind === 'failed' ? (
          <TaskGlyph status={TaskStatus.Yours} />
        ) : kind === 'lead' ? (
          <Icon name="agents" size={12} />
        ) : (
          <Icon name={kind === 'ready' ? 'after' : 'check'} size={12} />
        )}
      </span>
      <span className={s.head}>
        <button
          type="button"
          className={s.from}
          onClick={() => slug !== null && void navigate({ to: '/threads/$threadId', params: { threadId: `th_${slug}` } })}
        >
          {from}
        </button>
        {SAYS[kind] !== '' && <span className={s.says}>{SAYS[kind]}</span>}
      </span>
      <span className={s.text}>{text}</span>
    </div>
  )
}

const SLUGS = new Map<string, string>()
for (const slug of [
  'kit-primitives',
  'kit-chrome',
  'runtime-store',
  'kit-thread',
  'kit-composer',
  'kit-board',
  'kit-outputs',
  'window-shell',
  'window-channels',
  'runtime-records',
  'workers-grpc',
  'a11y',
  'runtime-agents',
  'runtime-git',
  'kit-settings',
  'packaging',
  'bench',
])
  SLUGS.set(titleOf(slug), slug)

const PASSED = /^(.+?), from the person:\s*(.*)$/s

/** A relayed line drawn as a report where it came from a task of the run or its lead; null for any other. */
export const labReport = (block: { readonly id: string; readonly title: string | null; readonly body: string }) => {
  const from = block.title ?? PASSED.exec(block.body)?.[1] ?? null
  const text = block.title !== null ? block.body : (PASSED.exec(block.body)?.[2] ?? block.body)
  if (from === null || (from !== RUN.title && !SLUGS.has(from))) return null
  return <Line key={block.id} id={block.id} from={from} text={text} />
}
