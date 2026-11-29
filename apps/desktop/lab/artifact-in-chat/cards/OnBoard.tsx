import type { ComponentProps } from 'react'

import {
  BoardCard as KitBoardCard,
  boardCardText,
  Icon,
  LiveDot,
  NextStep,
  NextSteps,
  TaskKind,
  TaskStatus,
} from '../../../../../packages/ui/src/index.ts'
import { nowOf, TITLE, WAYS } from '../data'
import { Drawing } from '../looks/Drawing'
import { Frame } from '../looks/Frames'
import { lab, type LabState, moving, useLab } from '../state'
import s from './OnBoard.module.css'

/*
 * The artifact's chat on the board: while it asks the person something, in
 * Needs you; while it works on their answer (or draws its first version), in
 * Running, never gone into Asides. Three ways, and today's beside them:
 *
 * Picture: B's picture on a card: the artifact's boards across its top, or
 *          its print while its chat draws, over what its chat asks or is at.
 * Marked:  the board's own card, said to be an artifact: its boards small
 *          where a task shows its pull request, the print while it draws.
 * Tile:    mostly the artifact itself, its title on it; what it asks, with
 *          its choices, under it.
 *
 * In each, a question with choices is answered on the card: the card goes
 * to Running at once, its chat on the answer. Pressed, a card opens the
 * artifact in its room, not its chat as a task.
 */

type KitProps = ComponentProps<typeof KitBoardCard>

export function ArtifactOnBoard({ props }: { props: KitProps }) {
  const st = useLab()
  switch (st.card) {
    case 'picture':
      return <PictureCard props={props} st={st} />
    case 'marked':
      return <MarkedCard props={props} st={st} />
    case 'tile':
      return <TileCard props={props} st={st} />
    case 'today':
      return <KitBoardCard {...props} />
  }
}

const open = () => lab.set({ where: 'room' })
/** The key the board moves the card by, from one lane to another, as the kit's card takes it. */
const moveOf = (props: KitProps) => (props as { readonly 'data-move'?: string })['data-move']
/** Answered on the card: it goes to Running at once, its chat on the answer. */
const answer = (value: string) => lab.set({ m: 2, sent: value })

/** What the board's own card says of it: its standing word, and how long. */
const standing = (st: LabState) => {
  const now = nowOf(st)
  if (now.asks !== null) return { word: 'Asks you', live: false }
  if (now.version === 0) return { word: 'Drawing', live: true }
  return { word: `Drawing v${now.version + 1}`, live: true }
}

/** Its boards small: each direction's first frame, the way B's picture shows them. */
function Boards({ width, st }: { width: number; st: LabState }) {
  const now = nowOf(st)
  return (
    <span className={s.boards}>
      {WAYS.map((way) => (
        <Frame key={way.key} way={way.key} index={0} written={now.written} width={width} />
      ))}
    </span>
  )
}

/** Its picture: its boards, or its print while its chat draws. */
function Art({ st, boards }: { st: LabState; boards: number }) {
  const now = nowOf(st)
  return now.drawing ? (
    <Drawing key={`${st.print}${st.dark}`} print={st.print} scale="card" still={!moving(st)} />
  ) : (
    <Boards width={boards} st={st} />
  )
}

/** What its chat asks, with its choices, answered here. */
function Choices({ st }: { st: LabState }) {
  const now = nowOf(st)
  if (now.asks === null) return null
  return (
    <fieldset className={s.choices} aria-label={now.asks.question}>
      {now.asks.options.map((one) => (
        <button
          key={one.value}
          type="button"
          className={s.choice}
          onClick={(event) => {
            event.stopPropagation()
            answer(one.value)
          }}
        >
          {one.label}
        </button>
      ))}
    </fieldset>
  )
}

/** What its chat is at, and what the person answered, while it works. */
function Working({ st }: { st: LabState }) {
  const now = nowOf(st)
  return (
    <>
      {now.you !== null && <p className={s.answered}>You answered {now.you}</p>}
      {now.now !== null && (
        // Still on the board: nothing there moves for an artifact.
        <p className={s.doing}>{now.now}</p>
      )}
    </>
  )
}

/* ---- Picture ------------------------------------------------------------- */

function PictureCard({ props, st }: { props: KitProps; st: LabState }) {
  const now = nowOf(st)
  const { word, live } = standing(st)
  const asking = now.asks !== null
  return (
    <article className={s.picture} data-asks={asking || undefined} data-move={moveOf(props)}>
      <button type="button" className={s.pictureArt} aria-label={`Open ${TITLE}`} onClick={open}>
        <Art st={st} boards={30} />
      </button>
      <div className={s.top}>
        <span className={s.word} data-live={live || undefined}>
          {live ? <LiveDot /> : null}
          {word}
        </span>
        <span className={s.kind}>
          <Icon name="boards" size={11} />
          Artifact
        </span>
        <span className={s.at}>{now.when}</span>
      </div>
      <button type="button" className={s.title} onClick={open}>
        {TITLE}
      </button>
      {asking ? (
        <>
          <p className={s.why}>{now.asks?.question}</p>
          <Choices st={st} />
        </>
      ) : (
        <Working st={st} />
      )}
    </article>
  )
}

/* ---- Marked: the board's own card ---------------------------------------- */

function MarkedCard({ props, st }: { props: KitProps; st: LabState }) {
  const now = nowOf(st)
  const { word } = standing(st)
  const asking = now.asks !== null
  return (
    <KitBoardCard
      {...props}
      status={asking ? TaskStatus.Yours : TaskStatus.Running}
      word={word}
      kind={TaskKind.Change}
      text={{ kind: { ...boardCardText.kind, [TaskKind.Change]: 'Artifact' } }}
      at={now.when}
      title={TITLE}
      why={asking ? (now.asks?.question ?? '') : (now.now ?? '')}
      object={
        <div className={s.markedObject} data-drawing={now.drawing || undefined}>
          <Art st={st} boards={22} />
          {asking && <Choices st={st} />}
        </div>
      }
      {...(now.you === null ? {} : { foot: <span className={s.answeredFoot}>You answered {now.you}</span> })}
      next={
        <NextSteps>
          <NextStep arrow onPress={open}>
            Open
          </NextStep>
        </NextSteps>
      }
      onOpen={open}
    />
  )
}

/* ---- Tile ------------------------------------------------------------------ */

function TileCard({ props, st }: { props: KitProps; st: LabState }) {
  const now = nowOf(st)
  const { word, live } = standing(st)
  const asking = now.asks !== null
  // Nothing drawn yet: the board's own card, said to be an artifact, still; nothing moves on the board for it.
  if (now.version === 0)
    return (
      <KitBoardCard
        {...props}
        status={TaskStatus.Running}
        word={word}
        kind={TaskKind.Change}
        text={{ kind: { ...boardCardText.kind, [TaskKind.Change]: 'Artifact' } }}
        at={now.when}
        title={TITLE}
        className={s.drawingCard}
        onOpen={open}
      />
    )
  return (
    <article className={s.tile} data-asks={asking || undefined} data-move={moveOf(props)}>
      <button type="button" className={s.tileArt} aria-label={`Open ${TITLE}`} onClick={open}>
        {/* Its latest version, still, while its chat works on the next too: no print on the board. */}
        <Boards width={40} st={st} />
        <span className={s.tileChip} data-asks={asking || undefined} data-live={live || undefined}>
          {live ? <LiveDot /> : <Icon name="boards" size={11} />}
          {word}
        </span>
        <span className={s.tileTitle} title={TITLE}>
          {TITLE}
        </span>
      </button>
      {asking ? (
        <div className={s.tileAsk}>
          <p className={s.why}>{now.asks?.question}</p>
          <Choices st={st} />
        </div>
      ) : (
        <div className={s.tileAsk}>
          <Working st={st} />
        </div>
      )}
    </article>
  )
}
