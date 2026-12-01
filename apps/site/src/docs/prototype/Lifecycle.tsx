import { cx } from '../../lib/cx'
import { MOVES } from './content'
import s from './Lifecycle.module.css'

/*
 * Where a task stands, from its plan to Settled, drawn down the page at
 * the reading column's own size: the stages in a column, each move labelled
 * beside its arrow and numbered as MOVES numbers it, and Stopped to the
 * side of Running. Running is cobalt, the work Althar runs; Needs you is
 * violet, a person's call; the rest is ink on paper.
 */

const X = 46
const W = 170
const H = 44
const ROWS = [16, 96, 182, 262, 352, 432]
const MAIN = ['Being planned', 'Waiting to start', 'Up next', 'Running', 'Needs you', 'Settled']
const mid = (i: number) => (ROWS[i]! + H + ROWS[i + 1]!) / 2
const when = (no: number) => MOVES.find((m) => m.no === no)!.when

function Num({ no, x, y }: { no: number; x: number; y: number }) {
  return (
    <g className={s.move}>
      <circle cx={x} cy={y} r={10} />
      <text x={x} y={y + 3.8} textAnchor="middle">
        {no}
      </text>
    </g>
  )
}

function Down({ x, from, to }: { x: number; from: number; to: number }) {
  return <line x1={x} y1={from + 3} x2={x} y2={to - 5} className={s.arrow} markerEnd="url(#lc-head)" />
}

export function Lifecycle({ className }: { className?: string }) {
  const stop = { x: 470, y: ROWS[3]!, w: 136 }
  return (
    <div className={cx(s.wrap, className)}>
      <svg
        viewBox="0 0 626 492"
        role="img"
        aria-label="A task’s stages, top to bottom: Being planned, Waiting to start, Up next, Running, Needs you, Settled; Stopped beside Running."
        className={s.svg}
      >
        <defs>
          <marker id="lc-head" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
            <path d="M0,0 L8,4 L0,8 z" className={s.head} />
          </marker>
        </defs>

        {/* where each stage shows, as brackets down the left */}
        {[
          ['Coordinator’s thread', ROWS[0]!, ROWS[1]! + H],
          ['On the board', ROWS[2]!, ROWS[5]! + H],
        ].map(([name, top, bottom]) => (
          <g key={name as string} className={s.span}>
            <path d={`M${X - 8},${top as number} H${X - 14} V${bottom as number} H${X - 8}`} />
            <text
              transform={`rotate(-90 ${X - 24} ${((top as number) + (bottom as number)) / 2})`}
              x={X - 24}
              y={((top as number) + (bottom as number)) / 2 + 3.5}
              textAnchor="middle"
            >
              {name}
            </text>
          </g>
        ))}

        {/* 1 to 3, straight down */}
        {[0, 1, 2].map((i) => (
          <g key={i}>
            <Down x={X + W / 2} from={ROWS[i]! + H} to={ROWS[i + 1]!} />
            <Num no={i + 1} x={X + W / 2} y={mid(i)} />
            <text x={X + W / 2 + 24} y={mid(i) + 4.5} className={s.label}>
              {when(i + 1)}
            </text>
          </g>
        ))}

        {/* 4 down and 5 back up, between Running and Needs you */}
        <Down x={X + 55} from={ROWS[3]! + H} to={ROWS[4]!} />
        <line x1={X + 115} y1={ROWS[4]! - 3} x2={X + 115} y2={ROWS[3]! + H + 5} className={s.arrow} markerEnd="url(#lc-head)" />
        <Num no={4} x={X + 55} y={mid(3)} />
        <Num no={5} x={X + 115} y={mid(3)} />
        <g className={s.label}>
          <Num no={4} x={X + W + 22} y={mid(3) - 11} />
          <text x={X + W + 40} y={mid(3) - 6.5}>
            The work is done, or it needs you.
          </text>
          <Num no={5} x={X + W + 22} y={mid(3) + 13} />
          <text x={X + W + 40} y={mid(3) + 17.5}>
            {when(5)}
          </text>
        </g>

        {/* 6 */}
        <Down x={X + W / 2} from={ROWS[4]! + H} to={ROWS[5]!} />
        <Num no={6} x={X + W / 2} y={mid(4)} />
        <text x={X + W / 2 + 24} y={mid(4) + 4.5} className={s.label}>
          {when(6)}
        </text>

        {/* 7 and 8: Stopped, beside Running */}
        <line x1={X + W + 3} y1={stop.y + 8} x2={stop.x - 5} y2={stop.y + 8} className={s.arrow} markerEnd="url(#lc-head)" />
        <line x1={stop.x - 3} y1={stop.y + 38} x2={X + W + 5} y2={stop.y + 38} className={s.arrow} markerEnd="url(#lc-head)" />
        <Num no={7} x={X + W + 34} y={stop.y + 8} />
        <text x={X + W + 52} y={stop.y + 3} className={s.small}>
          You stop the task.
        </text>
        <Num no={8} x={X + W + 34} y={stop.y + 38} />
        <text x={X + W + 52} y={stop.y + 28} className={s.small}>
          You resume it, or write to it.
        </text>

        {MAIN.map((name, i) => (
          <g key={name} className={cx(s.stage, name === 'Running' && s.live, name === 'Needs you' && s.you)}>
            <rect x={X} y={ROWS[i]} width={W} height={H} rx={10} />
            <text x={X + 16} y={ROWS[i]! + H / 2 + 5}>
              {name}
            </text>
          </g>
        ))}
        <g className={s.stage}>
          <rect x={stop.x} y={stop.y} width={stop.w} height={H} rx={10} />
          <text x={stop.x + 16} y={stop.y + H / 2 + 5}>
            Stopped
          </text>
        </g>
        <text x={X + W + 16} y={ROWS[4]! + H / 2 + 5} className={s.note}>
          A call, or work to accept
        </text>
        <text x={X + W + 16} y={ROWS[5]! + H / 2 + 5} className={s.note}>
          Done, or abandoned
        </text>
      </svg>
    </div>
  )
}
