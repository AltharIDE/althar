import { useEffect, useId, useState } from 'react'

import {
  Button,
  Field,
  Icon,
  IconButton,
  LiveDot,
  NextStep,
  NextSteps,
  Popover,
  useThreadShell,
} from '../../../../../packages/ui/src/index.ts'
import { CANVAS, nowOf, TITLE, type Way, WAYS } from '../data'
import { Drawing } from '../looks/Drawing'
import { Frame, Strip } from '../looks/Frames'
import { lab, type LabState, moving, useLab } from '../state'
import s from './cards.module.css'

/*
 * An artifact in the thread that started it (the coordinator's, or a
 * lead's), four ways:
 *
 * A · Card: Althar's card, kept current as a task's is: what it is, where it
 *     stands, its latest version's boards, and Open, to its room.
 * B · Picture: the artifact itself, large, as a picture in the thread; each
 *     new version arrives where it started as a picture of its own, the
 *     earlier folding to a line. Pressed, it opens beside the conversation,
 *     where a field on it talks to its chat.
 * C · Line: today's quiet line, with a live thumbnail and where it stands;
 *     pressed, a peek: its boards, what its chat last said, and a field to
 *     tell it.
 * D · Its chat: a window onto its chat: its boards, what it says as it
 *     works, and a field to tell it, in the thread.
 *
 * Its first minutes, before anything is published, take the drawing look
 * the bar picks (X–Z), the room's own, small.
 */

/** The artifact's item: `version` is the one the item was posted for; A, C and D always show the latest. */
export function ArtifactInThread({ version }: { version: number }) {
  const s = useLab()
  switch (s.d) {
    case 'a':
      return <CardWay />
    case 'b':
      return <PictureWay version={version} />
    case 'c':
      return <LineWay />
    case 'd':
      return <ChatWay />
  }
}

/** What every way does: open it in its room, open it beside the conversation at a direction, tell its chat. */
const useWays = () => {
  const shell = useThreadShell()
  return {
    open: () => lab.set({ where: 'room' }),
    beside: (page: number | null) => {
      shell.openCanvas?.({ canvasId: CANVAS, name: 'store-screenshots', title: TITLE, kind: 'boards', version: null })
      lab.set({ beside: page })
    },
    tell: (words: string) => lab.set({ sent: words }),
  }
}

/** Where it stands, as words at the card's top end: drawing, with how long; or its version and when. */
function Standing({ st, compact = false }: { st: LabState; compact?: boolean }) {
  const now = nowOf(st)
  if (now.version === 0)
    return (
      <span className={s.live}>
        <LiveDot />
        Drawing{compact ? '' : ` · ${now.when}`}
      </span>
    )
  if (now.drawing)
    return (
      <span className={s.live}>
        <LiveDot />
        Drawing v{now.version + 1}
      </span>
    )
  return (
    <span className={s.version}>
      v{now.version} · {now.when}
    </span>
  )
}

/** Its directions side by side, a few frames each, named: pressing one opens it beside, at that direction. */
function Directions({
  frames,
  width,
  onPick,
  dim = false,
}: {
  frames: number
  width: number
  onPick?: (page: number) => void
  dim?: boolean
}) {
  const st = useLab()
  const now = nowOf(st)
  return (
    <span className={s.ways} data-dim={dim || undefined}>
      {WAYS.map((way, i) => {
        const inner = (
          <>
            <Strip way={way.key} written={now.written} width={width} gap={4} count={frames} />
            <span className={s.wayName}>
              <span className={s.wayKey}>{way.key.toUpperCase()}</span>
              <span className={s.wayWords}>{way.name}</span>
              {now.pick === way.key && <Icon name="check" size={11} />}
            </span>
          </>
        )
        return onPick === undefined ? (
          <span key={way.key} className={s.way}>
            {inner}
          </span>
        ) : (
          <button
            key={way.key}
            type="button"
            className={s.way}
            aria-label={`Open ${way.name} beside the conversation`}
            onClick={() => onPick(i)}
          >
            {inner}
          </button>
        )
      })}
    </span>
  )
}

/* ---- A · Card ----------------------------------------------------------- */

function CardWay() {
  const st = useLab()
  const now = nowOf(st)
  const ways = useWays()
  const titleId = useId()
  const first = now.version === 0
  return (
    <article className={s.card} aria-labelledby={titleId} data-item-artifact>
      <div className={s.top}>
        <span className={s.kicker}>
          <Icon name="boards" size={12} />
          Artifact
        </span>
        <Standing st={st} />
      </div>
      <p className={s.title} id={titleId} title={TITLE}>
        {TITLE}
      </p>
      <div className={s.well} data-drawing={first || undefined}>
        {first ? (
          <Drawing key={`${st.look}${st.dark}${st.narrow}`} look={st.look} scale="card" still={!moving(st)} />
        ) : (
          <Directions frames={2} width={46} onPick={(page) => ways.beside(page)} dim={now.drawing} />
        )}
      </div>
      <p className={s.note}>
        {first ? (
          <span className={s.doing} data-moving={moving(st) || undefined}>
            {now.now}
          </span>
        ) : now.drawing ? (
          <span className={s.doing} data-moving={moving(st) || undefined}>
            {now.now}
          </span>
        ) : (
          now.note
        )}
      </p>
      <NextSteps className={s.next}>
        {!first && <NextStep onPress={() => ways.beside(null)}>Beside</NextStep>}
        <NextStep arrow onPress={ways.open}>
          Open
        </NextStep>
      </NextSteps>
    </article>
  )
}

/* ---- B · Picture -------------------------------------------------------- */

function PictureWay({ version }: { version: number }) {
  const st = useLab()
  const now = nowOf(st)
  const ways = useWays()
  // Talking to it: it opens beside the conversation, where a field on it goes to its chat.
  const talk = st.m === 3
  const shell = useThreadShell()
  useEffect(() => {
    if (talk && version === now.version && shell.openedCanvas !== CANVAS) ways.beside(1)
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [talk])
  // A version a later one has replaced: a line, pointing on.
  if (version !== 0 && version < now.version)
    return (
      <div className={s.superseded}>
        <span className={s.supersededThumb}>
          <Frame way="a" index={0} written={false} width={14} />
          <Frame way="b" index={0} written={false} width={14} />
        </span>
        <span>
          <span className={s.lineTitle}>{TITLE}</span> v{version}
        </span>
        <span className={s.supersededOn}>v{now.version} below</span>
      </div>
    )
  const first = now.version === 0
  return (
    <figure className={s.picture} data-item-artifact>
      {version > 1 && (
        <span className={s.arrived}>
          <Icon name="boards" size={12} />
          Its chat drew v{version}
        </span>
      )}
      {first ? (
        <div className={s.pictureDrawing}>
          <Drawing key={`${st.look}${st.dark}${st.narrow}`} look={st.look} scale="card" still={!moving(st)} />
        </div>
      ) : (
        <div className={s.film}>
          {WAYS.map((way, i) => (
            <button
              key={way.key}
              type="button"
              className={s.filmPage}
              aria-label={`Open ${way.name} beside the conversation`}
              onClick={() => ways.beside(i)}
            >
              <Strip way={way.key} written={now.written} width={64} gap={6} />
              <span className={s.wayName}>
                <span className={s.wayKey}>{way.key.toUpperCase()}</span>
                <span className={s.wayWords}>{way.name}</span>
                {now.pick === way.key && <span className={s.pickWords}>its pick</span>}
              </span>
            </button>
          ))}
        </div>
      )}
      <figcaption className={s.caption}>
        <Icon name="boards" size={13} />
        <span className={s.captionTitle} title={TITLE}>
          {TITLE}
        </span>
        <Standing st={st} compact />
        <span className={s.captionActions}>
          {!first && (
            <Button size="small" variant="quiet" icon="beside" onClick={() => ways.beside(null)}>
              Beside
            </Button>
          )}
          <Button size="small" variant="quiet" onClick={ways.open}>
            Open
          </Button>
        </span>
      </figcaption>
      {!first && now.note !== null && <p className={s.pictureNote}>{now.note}</p>}
      {first && (
        <p className={s.pictureNote}>
          <span className={s.doing} data-moving={moving(st) || undefined}>
            {now.now}
          </span>
        </p>
      )}
    </figure>
  )
}

/* ---- C · Line ------------------------------------------------------------- */

function LineWay() {
  const st = useLab()
  const now = nowOf(st)
  const ways = useWays()
  const [open, setOpen] = useState(st.peek || st.m === 3)
  useEffect(() => setOpen(st.peek || st.m === 3), [st.peek, st.m])
  const first = now.version === 0
  const thumb = (
    <span className={s.thumb} data-drawing={first || undefined}>
      {first ? (
        <Drawing key={`${st.look}${st.dark}`} look={st.look} scale="thumb" still={!moving(st)} />
      ) : (
        <span className={s.thumbFrames}>
          {WAYS.map((way) => (
            <Frame key={way.key} way={way.key} index={0} written={now.written} width={15} />
          ))}
        </span>
      )}
    </span>
  )
  const trigger = (
    <button type="button" className={s.lineButton} aria-label={`Peek at ${TITLE}`}>
      {thumb}
      <span className={s.lineMain}>
        <span className={s.lineHead}>
          <span className={s.lineTitle}>{TITLE}</span>
        </span>
        <span className={s.lineFacts}>
          {first ? (
            <>
              <span className={s.live}>
                <LiveDot />
                Drawing
              </span>
              <span className={s.doing} data-moving={moving(st) || undefined}>
                {now.now}
              </span>
            </>
          ) : (
            <>
              {now.drawing ? (
                <span className={s.live}>
                  <LiveDot />
                  Drawing v{now.version + 1}
                </span>
              ) : (
                <span>v{now.version}</span>
              )}
              <span>4 directions</span>
              <span>{now.when}</span>
            </>
          )}
        </span>
      </span>
    </button>
  )
  return (
    <div className={s.line} data-item-artifact>
      <Popover
        trigger={trigger}
        label={TITLE}
        open={open}
        onOpenChange={setOpen}
        width={480}
        padded={false}
        placement="below"
        align="start"
        initialFocus="panel"
      >
        <Peek />
      </Popover>
    </div>
  )
}

/** C's peek: its boards, what its chat last said, a field to tell it, and the ways out. */
function Peek() {
  const st = useLab()
  const now = nowOf(st)
  const ways = useWays()
  const first = now.version === 0
  return (
    <div className={s.peek}>
      <div className={s.peekWell} data-drawing={first || undefined}>
        {first ? (
          <Drawing key={`${st.look}${st.dark}`} look={st.look} scale="card" still={!moving(st)} />
        ) : (
          <Directions frames={2} width={34} onPick={(page) => ways.beside(page)} dim={now.drawing} />
        )}
      </div>
      <ChatWords st={st} />
      <Tell onTell={ways.tell} />
      <div className={s.peekFoot}>
        {!first && (
          <Button size="small" variant="quiet" icon="beside" onClick={() => ways.beside(null)}>
            Beside
          </Button>
        )}
        <Button size="small" variant="quiet" onClick={ways.open}>
          Open
        </Button>
      </div>
    </div>
  )
}

/* ---- D · Its chat ----------------------------------------------------------- */

function ChatWay() {
  const st = useLab()
  const now = nowOf(st)
  const ways = useWays()
  const titleId = useId()
  const first = now.version === 0
  return (
    <article className={s.window} aria-labelledby={titleId} data-item-artifact>
      <div className={s.windowWell} data-drawing={first || undefined}>
        {first ? (
          <Drawing key={`${st.look}${st.dark}${st.narrow}`} look={st.look} scale="card" still={!moving(st)} />
        ) : (
          <Directions frames={2} width={46} onPick={(page) => ways.beside(page)} dim={now.drawing} />
        )}
      </div>
      <div className={s.windowHead}>
        <Icon name="boards" size={13} />
        <span className={s.windowTitle} id={titleId} title={TITLE}>
          {TITLE}
        </span>
        <Standing st={st} compact />
        <Button size="small" variant="quiet" onClick={ways.open}>
          Open
        </Button>
      </div>
      <ChatWords st={st} />
      <Tell onTell={ways.tell} />
    </article>
  )
}

/** What its chat last said, under the person's words to it from here, and what it is at while it works. */
function ChatWords({ st }: { st: LabState }) {
  const now = nowOf(st)
  return (
    <div className={s.chat}>
      {now.you !== null && <p className={s.chatYou}>{now.you}</p>}
      {now.said !== null && (
        <p className={s.chatSaid}>
          <span className={s.chatWho}>Its chat</span>
          {now.said}
        </p>
      )}
      {now.drawing && now.now !== null && (
        <p className={s.chatNow}>
          <LiveDot />
          <span className={s.doing} data-moving={moving(st) || undefined}>
            {now.now}
          </span>
        </p>
      )}
    </div>
  )
}

/** A field to tell its chat what to change, from the thread: what is sent goes to its own chat, as if said in its room. */
function Tell({ onTell }: { onTell: (words: string) => void }) {
  const [words, setWords] = useState('')
  const send = () => {
    if (words.trim() === '') return
    onTell(words.trim())
    setWords('')
  }
  return (
    <form
      className={s.tell}
      onSubmit={(event) => {
        event.preventDefault()
        send()
      }}
    >
      <Field
        className={s.tellField}
        value={words}
        onChange={(event) => setWords(event.target.value)}
        placeholder="Tell it what to change"
        aria-label="Tell it what to change"
      />
      <IconButton icon="up" label="Send to its chat" size="small" onClick={send} />
    </form>
  )
}

export type { Way }
