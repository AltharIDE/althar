import {
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
  type UIEvent,
  type WheelEvent,
  type ReactNode,
  type RefObject,
} from 'react'

import { commandDown, isMac, keys, modKey, primaryDown } from '../../foundations/keys'
import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import { ListMotion } from '../../lib/motion/ListMotion'
import { ActionButton } from '../../primitives/ActionButton/ActionButton'
import { Tooltip } from '../../primitives/HoverCard/HoverCard'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { Kbd } from '../../primitives/Kbd/Kbd'
import { cssVars } from '../../lib/dom/cssVars'
import { useDragOver } from '../../lib/dom/dragOver'
import { useRefocus } from '../../lib/dom/refocus'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Spinner } from '../../primitives/Spinner/Spinner'
import { Menu, MenuRadioGroup, MenuRadioItem } from '../../primitives/Menu/Menu'
import { Problem } from '../../primitives/Problem/Problem'
import { CommentChip, type ComposerComment } from '../Comments/Comments'
import { type CommandRow, CommandPanel, commandRows } from '../Commands/CommandPanel'
import { type ComposerCommand, commandState, doneAsPicked } from '../Commands/commands'
import { namedBy, type PickSource, pickedIn, pickState, takePick } from '../Commands/picks'
import { PickedWords } from '../PickedWords/PickedWords'
import { MarkedThumb } from '../MarkUp/MarkedThumb'
import { MarkUp } from '../MarkUp/MarkUp'
import type { Mark } from '../MarkUp/marks'
import s from './Composer.module.css'
import type { ComposerHistory, ComposerTyping } from './history'

/* Bars at rest, for a transcriber that does not report levels. */
const QUIET: readonly number[] = Array.from({ length: 12 }, () => 0)

export interface Dictation {
  /** Time so far while dictating, formatted (0:04); null when not dictating. */
  elapsed: string | null
  /** How loud you are, recent first-to-last, each from 0 to 1: drawn as bars while dictating. */
  levels?: readonly number[]
  /** Words heard and not yet settled, shown faint where they will land (`at`), while listening and until they are written. For a transcriber that streams. */
  interim?: string
  /** Where in what is written the words will land; the end when not given. */
  at?: number
  /** The shortcut that starts and stops dictating, shown in the microphone's tooltip; the consumer binds it. */
  kbd?: string
  /** Writing down what was said, or getting the speech model ready: the microphone turns. */
  busy?: boolean
  /** What was said was written down while you were away from this composer: a quiet line over the field says so. */
  arrived?: boolean
  /**
   * What was said and couldn't be written down, kept to try again: any value while there is one, a new one each time another fails. Sending while it
   * listens or writes waits for it to end, and sends nothing if it ended in a new failure.
   */
  failed?: unknown
  /** The speech model coming down, from 0 to 1: a ring fills round the microphone. */
  progress?: number
  /** The microphone's tray (`tray`) is open. */
  expanded?: boolean
  /** The microphones to choose from, after the system's default, which always comes first. Empty until the system names them. */
  inputs?: readonly DictationInput[]
  /** The chosen microphone's id; null for the system's default. */
  input?: string | null
  /** Chooses the microphone dictation hears (null: the system's default). With it, a menu beside the microphone offers them, while dictating too. */
  onChooseInput?: (id: string | null) => void
  /** Reads available microphones when the menu is opened. */
  onInputMenuOpenChange?: (open: boolean) => void
  onStart: () => void
  onStop: () => void
}

/** A microphone dictation can hear. */
export interface DictationInput {
  id: string
  label: string
}

/* The menu's value for the system's default, which has no id of its own. */
const SYSTEM_DEFAULT = ''

/** Something you sent while the agent worked, waiting for it to finish what it is doing. */
export interface QueuedMessage {
  id: string
  /** Stable across the optimistic copy, stored item, queue and thread. */
  move?: string
  text: string
  /** What you sent with it, in words, formatted: "2 images". */
  attached?: string
}

/** An image waiting to go with what you write: drawn small, with a way to take it off. */
export interface ComposerImage {
  id: string
  /** What it is called, as its file was: its accessible name. */
  name: string
  /** A copy to draw it small from; without it, a placeholder. */
  src?: string
  /** Still being read, or made smaller: it turns until it is ready. */
  reading?: boolean
  /** Its size in pixels, where it is known before it loads. */
  width?: number
  height?: number
  /** What is drawn on it, to go into it as it is sent: shown over its thumbnail, and where Mark up goes on from. */
  marks?: ReadonlyArray<Mark>
  /** Whether it can be marked up: not for one the window holds no bytes of. */
  markable?: boolean
}

/** How files came to the composer: dropped on it, pasted into it, or picked with its button. */
export type AddedBy = 'drop' | 'paste' | 'pick'

/** A file or folder waiting to go with what you write: a chip with its name and size, and a way to take it off. */
export interface ComposerFile {
  id: string
  /** What it is called, as it was on the computer: its accessible name. */
  name: string
  /** What else it says, formatted: its size, or a folder's files and size. */
  meta?: string
  /** A folder, not a file. */
  folder?: boolean
  /** Still being looked at: it turns until it is ready. */
  reading?: boolean
}

export interface ComposerText {
  send: string
  /** The key that takes a suggestion into the field, shown where the send button would be. */
  takeKey: string
  /** The key that sends or queues, shown in the button's tooltip. */
  sendKey: string
  /** Sending while the agent works: it waits until the agent is done with what it is doing. */
  queue: string
  /** Stops the agent's turn; the task keeps going, and the agent waits for you. */
  stop: string
  /** The host's shortcut for stopping, shown in the button's tooltip. */
  stopKey: string
  /** Sends while the agent works, instead of queueing: it stops at a safe point and carries on with both. */
  sendNow: string
  /** What Send now does, in its tooltip. */
  sendNowNote: string
  /** What Queue does, in its tooltip, while Enter sends now instead. */
  queueNote: string
  sendNowKey: string
  newlineNote: string
  dictate: string
  /** The microphone while what was said is written down, or the speech model is made ready. */
  dictateBusy: string
  /** The send button while it waits for what was said to be written down, to send it with the rest. */
  finishing: string
  /** Over the field, when sending waited for what was said and it couldn't be written down: nothing went. */
  notSent: string
  /** Takes the not-sent line away. */
  dismissNotSent: string
  /** The microphone while the speech model downloads. */
  dictateProgress: (percent: number) => string
  stopDictating: (elapsed: string) => string
  /** The button beside the microphone that opens the list of microphones. */
  chooseInput: string
  /** The list's name and heading. */
  inputs: string
  /** The first choice: whichever microphone the system uses. */
  systemDefault: string
  /** Under the list, while the system names no microphones. */
  inputsNote: string
  /** The field's placeholder while dictating. */
  listening: string
  /** Over the field, when what was said was written down while you were away. */
  dictatedAway: string
  queued: (n: number) => string
  /** Takes a queued message back into the field. */
  editQueued: string
  /** Sends a queued message now, interrupting the agent with it, rather than when the agent is done. */
  sendQueuedNow: string
  unqueue: (text: string) => string
  /** The button that picks files, images among them, from the computer. */
  addFiles: string
  /** Over the composer while files are held over it. */
  dropFiles: string
  /** The images, files and folders waiting to go, as a list. */
  attachments: (n: number) => string
  removeImage: (name: string) => string
  /** Opens an image large, to mark it up. */
  markUp: (name: string) => string
  readingImage: (name: string) => string
  /** The list of commands' name, while a slash starts what is written. */
  commands: string
}

export const composerText: ComposerText = {
  send: 'Send',
  takeKey: 'Tab',
  sendKey: '↵',
  queue: 'Queue',
  stop: 'Interrupt the lead',
  stopKey: modKey('.'),
  sendNow: 'Send now',
  sendNowNote: 'Interrupts the lead',
  queueNote: 'Waits for the lead to finish',
  sendNowKey: modKey(keys.enter),
  newlineNote: 'Shift+Enter for a new line',
  dictate: 'Dictate',
  dictateBusy: 'Writing down what you said',
  finishing: 'Finishing the transcription',
  notSent: 'Not sent. The voice note couldn’t be written down.',
  dismissNotSent: 'Dismiss',
  dictateProgress: (percent) => `Dictate, downloading ${percent}%`,
  stopDictating: (elapsed) => `Stop dictating, ${elapsed}`,
  chooseInput: 'Choose the microphone',
  inputs: 'Microphone',
  systemDefault: 'System default',
  inputsNote: 'Others show once the microphone is allowed',
  listening: 'Listening…',
  dictatedAway: 'Written down while you were away',
  queued: (n) => (n === 1 ? 'Queued' : `${n} queued`),
  editQueued: 'Edit',
  sendQueuedNow: 'Send now',
  unqueue: (text) => `Take “${text}” out of the queue`,
  addFiles: 'Add files',
  dropFiles: 'Drop to add to your message',
  attachments: (n) => (n === 1 ? '1 attachment to send' : `${n} attachments to send`),
  removeImage: (name) => `Remove ${name}`,
  markUp: (name) => `Mark up ${name}`,
  readingImage: (name) => `Reading ${name}`,
  commands: 'Commands',
}

export interface ComposerProps {
  value: string
  onChange: (value: string) => void
  onSubmit: (text: string) => void
  /** While the agent works: send now instead of queueing, with ⌘Enter or the Send now beside the note. Without it, text only queues. */
  onSendNow?: (text: string) => void
  /** While the agent works, Enter sends now (steers) and the other button and key queue, instead of the other way round. Needs onSendNow. */
  steer?: boolean
  /** Also the field's accessible name. */
  placeholder: string
  /** The start of the lower row: which model, how hard. A ModelPick. */
  picker?: ReactNode
  /** Before the send button: how full the context is. A ContextRing. */
  meter?: ReactNode
  /** The agent is working: text you send is queued, and an empty composer offers to interrupt it when it can. */
  busy?: boolean
  /** Interrupt the agent's turn. Without it, a busy composer with nothing written offers nothing. */
  onStopAgent?: () => void
  dictation?: Dictation
  /** What you sent while it worked, in order; the agent reads them once it is done with what it is doing. */
  queued?: readonly QueuedMessage[]
  /** Take a queued message back into the field. Without it, a queued message has no Edit. */
  onEditQueued?: (id: string) => void
  /** Send a queued message now, interrupting the agent with it, instead of when it is done. Without it, a queued message has no Send now. */
  onSendQueuedNow?: (id: string) => void
  /** Take a queued message out of the queue. */
  onUnqueue?: (id: string) => void
  /** The shortcut that focuses the composer, shown when there is nothing to send. */
  hint?: string
  /**
   * What it would most likely be told next, in grey where nothing is
   * written, as a suggested prompt: Tab takes it into the field, and Enter
   * then sends it, so a stray key sends nothing. Not while the agent works.
   */
  suggestion?: string
  /** What floats on the composer's top edge: what the agent listens to, what it left running. */
  above?: ReactNode
  /** A line on the same edge, just under what is in `above` and nearest the field: who takes over when you send, what is missing. It wraps with the composer and never covers `above`. Put links in it; they stay clickable. */
  notice?: ReactNode
  /** Dictation carried from another thread (a DictationPill): centred over the composer, above all that floats on its edge, so it covers none of it. */
  carried?: ReactNode
  /** What is joined to the composer's top edge, in the flow: a DictationTray. The field stays usable under it. */
  tray?: ReactNode
  /** Images to send with what is written, in order: they go when it is sent, even with nothing written. */
  images?: readonly ComposerImage[]
  /** Files and folders to send with what is written, after the images: they go when it is sent, even with nothing written. */
  files?: readonly ComposerFile[]
  /**
   * Files and folders dropped on the composer, pasted into it, or picked with
   * its Add files button, for the consumer to read and check, and add to
   * `images` or `files`, or refuse in `fileNote`. Without it, the composer
   * takes none, and offers no button.
   */
  onAddFiles?: (files: readonly File[], how: AddedBy) => void
  /** Takes an image off. Without it, images have no remove button. */
  onRemoveImage?: (id: string) => void
  /**
   * Marks an image up: its thumbnail has Mark up, and a double press opens it, large, with Pin, Box and Arrow. Done gives
   * the marks it ends with here, none if all were taken off. Without it, images can't be marked.
   */
  onMarkUp?: (id: string, marks: ReadonlyArray<Mark>) => void
  /** Takes a file or folder off. Without it, they have no remove button. */
  onRemoveFile?: (id: string) => void
  /**
   * One history of the words and the attachments taken off, in the order they happened: Undo (⌘Z, Ctrl+Z) takes back
   * the last, and Redo (⇧⌘Z, Ctrl+Y) does it again. The composer keeps the words' steps in it; the consumer pushes an
   * attachment's as it takes one off. Without it, the field undoes its words as browsers do.
   */
  history?: ComposerHistory
  /**
   * Comments made on what is beside the conversation (a spot on a page, a
   * line of the diff), to go after what is written: each a chip with its
   * card. They go when it is sent, even with nothing written.
   */
  comments?: readonly ComposerComment[]
  /** Opens a comment again where it was made. Without it, its chip is only read. */
  onOpenComment?: (id: string) => void
  /** Takes a comment off. Without it, comments have no remove button. */
  onRemoveComment?: (id: string) => void
  /** What the consumer says of what is added, in a line over the field: one it refused, and why; or that the agent doesn't take images. */
  fileNote?: string
  /**
   * What a slash at the start does here: the commands this composer offers,
   * each with where it stands now. Typed, they open on its top edge, picked
   * one opens into what it acts on, and Enter does it rather than sending
   * the words. Without them, a slash is a letter like any other.
   */
  commands?: readonly ComposerCommand[]
  /** The command picked and open, by name, as it changes; null with none. What it acts on can step aside meanwhile, so it isn't shown twice. */
  onCommand?: (name: string | null) => void
  /**
   * What a sign at the start of any word picks into the words: after `/`, the skills and commands of the conversation's
   * agent. Typed, those it could be open in the commands' panel, under Althar's own where the word is the message's first;
   * one taken is written as its sign and name, drawn as a chip, and the person goes on writing. Without them, or with
   * nothing to pick, the sign is a letter like any other.
   */
  picks?: readonly PickSource[]
  inputRef?: RefObject<HTMLTextAreaElement | null>
  className?: string
  text?: Partial<ComposerText>
}

/**
 * The one composer, for the project conversation and for a task. Two rows:
 * what you are writing, then where it goes. Enter sends, Shift+Enter breaks
 * the line. The lower row holds what the consumer puts there, the model
 * picker and the context meter, quiet until you look. Files and folders
 * dropped on it, pasted into it or picked with its button go to the consumer,
 * which reads and checks them; those it adds wait above the field, an image
 * drawn small and anything else as a chip, and go with what is sent.
 */
export function Composer({
  value,
  onChange,
  onSubmit,
  onSendNow,
  steer = false,
  placeholder,
  picker,
  meter,
  busy = false,
  onStopAgent,
  dictation,
  queued = [],
  onEditQueued,
  onSendQueuedNow,
  onUnqueue,
  hint,
  suggestion,
  above,
  notice,
  carried,
  tray,
  images = [],
  files = [],
  comments = [],
  onOpenComment,
  onRemoveComment,
  onAddFiles,
  onRemoveImage,
  onMarkUp,
  onRemoveFile,
  history,
  fileNote,
  commands,
  onCommand,
  picks,
  inputRef,
  className,
  text,
}: ComposerProps) {
  const t = { ...composerText, ...text }
  const own = useRef<HTMLTextAreaElement>(null)
  const filePicker = useRef<HTMLInputElement>(null)
  /* files held over any part of it, the tray and what floats over it included */
  const drop = useDragOver(onAddFiles === undefined ? undefined : (dropped) => onAddFiles(dropped, 'drop'))
  const ref = inputRef ?? own
  const hintId = useId()
  const elapsed = dictation?.elapsed ?? null
  const interim = dictation?.interim ?? ''
  /* While words arrive or are written down, the field is the dictation's: typing would land where they are about to. */
  const dictating = elapsed !== null || dictation?.busy === true
  const overlay = useRef<HTMLDivElement>(null)
  const edge = useRef<HTMLDivElement>(null)
  const edgeShown = Boolean(above || notice || carried)
  /* What floats takes no room, so it says how tall it is, on the nearest [data-floats-host] (a thread's face), which keeps the end of the thread clear of it. */
  useLayoutEffect(() => {
    const el = edge.current
    const host = el?.closest<HTMLElement>('[data-floats-host]')
    if (!el || !host) return
    const tell = () => host.style.setProperty('--composer-floats', `${el.offsetHeight}px`)
    tell()
    if (typeof ResizeObserver === 'undefined') return
    const watch = new ResizeObserver(tell)
    watch.observe(el)
    return () => {
      watch.disconnect()
      host.style.removeProperty('--composer-floats')
    }
  }, [edgeShown])
  /* Whether the arriving words are followed to the end: until the person scrolls up to read, then again once they are back at the end. */
  const following = useRef(true)
  const arriving = useRef<HTMLSpanElement>(null)
  const form = useRef<HTMLFormElement>(null)
  /* where the overlay rests to show the newest words: their last line at the bottom, which is the end of the text when they come at the end */
  const newest = (el: HTMLElement) => {
    const words = arriving.current
    const max = el.scrollHeight - el.clientHeight
    return words ? Math.max(0, Math.min(max, words.offsetTop + words.offsetHeight - el.clientHeight)) : max
  }
  const at = Math.max(0, Math.min(value.length, dictation?.at ?? value.length))
  const before = value.slice(0, at)
  const after = value.slice(at)
  /* images or files alone are something to send */
  const attached = comments.length + images.length + files.length
  const drafted = value.trim() !== '' || attached > 0
  /* the microphone takes focus back when its tray closes with focus inside it */
  const mic = useRefocus<HTMLButtonElement>(tray != null)

  /* Where the caret goes once words taken back or done again are in the field. */
  const caret = useRef<{ start: number; end: number } | null>(null)
  /* Undo or Redo, of the words or an attachment, as one history: the field's own never runs beside it. */
  const step = (kind: 'undo' | 'redo') => {
    if (history === undefined) return
    // While dictation writes into the field, its words stay as they are, for what is said to land where it was meant to.
    const put = dictating
      ? undefined
      : (words: { text: string; start: number; end: number }) => {
          caret.current = { start: words.start, end: words.end }
          onChange(words.text)
        }
    if (kind === 'undo') history.undo(put)
    else history.redo(put)
  }
  /* Where the caret was before a change, for Undo to put it back. */
  const selected = useRef<{ start: number; end: number } | null>(null)
  /* Words put in other than by typing (dictated, a suggestion or a command taken, a message given back): a step of their own. */
  useLayoutEffect(() => {
    if (history === undefined) return
    const known = history.known()
    const end = value.length
    if (known === undefined) history.wrote({ text: value, start: end, end }, { text: value, start: end, end })
    else if (known.text !== value) history.wrote(known, { text: value, start: end, end })
    const el = ref.current
    if (el && caret.current) el.setSelectionRange(caret.current.start, caret.current.end)
    caret.current = null
  }, [value, history, ref])
  /* An attachment taken off: the composer takes the focus its button had, so Undo is a key away, without going to the field (which can start a chat). */
  const takenOff = (remove: (id: string) => void, id: string) => {
    remove(id)
    if (history !== undefined) form.current?.focus({ preventScroll: true })
  }
  /* The field's own Undo and Redo, from the menu: this history's instead. Before any other change, where the caret was. */
  const beforeInput = useEffectEvent((e: InputEvent) => {
    const el = e.target as HTMLTextAreaElement
    if (e.inputType === 'historyUndo' || e.inputType === 'historyRedo') {
      e.preventDefault()
      step(e.inputType === 'historyUndo' ? 'undo' : 'redo')
      return
    }
    selected.current = { start: el.selectionStart, end: el.selectionEnd }
  })
  useEffect(() => {
    const el = ref.current
    if (!el || history === undefined) return
    const listener = (e: InputEvent) => beforeInput(e)
    el.addEventListener('beforeinput', listener)
    return () => el.removeEventListener('beforeinput', listener)
  }, [ref, history])

  /*
   * A pick taken at the start of the words, as it was written: it stays a pick while they start with it, whatever command
   * of Althar's shares its name (the agent's `/compact`, a skill named `ship`), and lapses once they don't.
   */
  const [pickedFirst, setPickedFirst] = useState<string | null>(null)
  /* the image being marked up: open over the composer, until it is done or given up */
  const [marking, setMarking] = useState<string | null>(null)
  const sizeOf = (image: ComposerImage) =>
    image.width !== undefined && image.height !== undefined ? { size: { width: image.width, height: image.height } } : {}
  const markable = (image: ComposerImage) => onMarkUp !== undefined && image.markable !== false && !image.reading && Boolean(image.src)
  const marked = marking === null ? undefined : images.find((image) => image.id === marking && markable(image))
  const keptPick = pickedFirst !== null && value.startsWith(pickedFirst) && !/^\S/.test(value.slice(pickedFirst.length))
  if (pickedFirst !== null && !keptPick) setPickedFirst(null)
  /*
   * And words given back, or kept in a draft, that start with a pick and go on: a command of Althar's that takes nothing
   * by that name would throw the words away, so they are the pick's, to send.
   */
  const leadsWithPick = keptPick || pickWithWords(value, picks ?? [], commands ?? [])
  /* A slash at the start: the commands it could be, or the one picked. Not while words arrive or are written down. */
  const commanding = dictating || interim !== '' || leadsWithPick ? ({ kind: 'none' } as const) : commandState(value, commands ?? [])
  /* Where the caret is, with nothing selected: the word it is in may be a pick being typed. Null away from the field. */
  const [caretAt, setCaretAt] = useState<number | null>(null)
  /* A sign at the start of the word at the caret: the picks it could be. Not inside a command of Althar's, which takes the words. */
  const picking =
    dictating || interim !== '' || commanding.kind === 'picked' ? ({ kind: 'none' } as const) : pickState(value, caretAt, picks ?? [])
  /* The picks already in the words, drawn as chips. */
  const picked = interim !== '' || commanding.kind === 'picked' ? [] : pickedIn(value, picks ?? [])
  const [dismissed, setDismissed] = useState<string | null>(null)
  /* The row the keys are on, for the list it was moved on: a new list starts on its first row. */
  const [moved, setMoved] = useState<{ readonly list: string; readonly index: number }>({ list: '', index: 0 })
  const listId = useId()
  const commandWords = useRef<HTMLDivElement>(null)
  const rows = commandRows(commanding, picking)
  const panelOpen = (commanding.kind === 'finding' || commanding.kind === 'picked' || picking.kind === 'picking') && dismissed !== value
  const rowsKey = rows
    .map((row) =>
      row.kind === 'command'
        ? row.command.name
        : row.kind === 'option'
          ? row.option.name
          : row.kind === 'pick'
            ? `${row.sign}${row.pick.name}`
            : 'enter',
    )
    .join(' ')
  const onRow = moved.list === rowsKey ? Math.min(moved.index, Math.max(0, rows.length - 1)) : 0
  const setActive = (index: number) => setMoved({ list: rowsKey, index })
  const pickedName = panelOpen && commanding.kind === 'picked' ? commanding.command.name : null
  useEffect(() => onCommand?.(pickedName), [pickedName, onCommand])
  const caretToEnd = () =>
    requestAnimationFrame(() => {
      const el = ref.current
      if (el) el.setSelectionRange(el.value.length, el.value.length)
    })
  const fill = (words: string) => {
    setDismissed(null)
    onChange(words)
    caretToEnd()
  }
  /* What is done is not sent: the field empties as it is done, and the screen puts the words back where it couldn't be. */
  const run = (does: () => void) => {
    setDismissed(null)
    onChange('')
    does()
  }
  /* A pick taken in place of the word being typed, with a space after it and the caret there, to go on writing: a step Undo takes back. */
  const pick = (row: Extract<CommandRow, { kind: 'pick' }>) => {
    if (picking.kind !== 'picking') return
    const put = takePick(value, picking, row.pick)
    if (picking.start === 0) setPickedFirst(`${picking.source.sign}${row.pick.name}`)
    setDismissed(null)
    caret.current = { start: put.caret, end: put.caret }
    setCaretAt(put.caret)
    onChange(put.text)
  }
  /* A row taken, by Enter or a press: a command is picked, or done where it takes nothing; one of what it takes is done or goes in the field; a pick goes in the words. */
  const take = (row: CommandRow | undefined) => {
    if (row?.kind === 'pick') return pick(row)
    if (row === undefined || commanding.kind === 'none' || commanding.kind === 'unknown') return
    if (row.kind === 'command') {
      const { command } = row
      if (command.unavailable !== undefined) return
      if (doneAsPicked(command)) run(() => command.run(''))
      else fill(`/${command.name} `)
      return
    }
    if (commanding.kind !== 'picked') return
    const { command, words } = commanding
    if (row.kind === 'action') return run(() => command.run(words.trim()))
    const { option } = row
    if (option.run !== undefined) run(option.run)
    else fill(`/${command.name} ${option.fill ?? `${option.name} `}`)
  }
  /* Tab: a command, or one of what it takes, into the field, to go on from; a pick into the words, as Enter puts it. */
  const complete = (row: CommandRow | undefined) => {
    if (row?.kind === 'pick') return pick(row)
    if (row === undefined || commanding.kind === 'none' || commanding.kind === 'unknown') return
    if (row.kind === 'command') return fill(`/${row.command.name} `)
    if (row.kind === 'option' && commanding.kind === 'picked') fill(`/${commanding.command.name} ${row.option.fill ?? row.option.name}`)
  }
  /** Enter, or the send button, on a command: it is done, never sent as words. False where what is written isn't one. */
  const commandEnter = () => {
    // A pick being typed, its panel open: the one the keys are on goes in the words, and nothing is sent; but only one whose
    // name starts with what was typed, or that the keys or the pointer moved onto, so a word like /api goes as it is.
    const row = rows[onRow]
    if (panelOpen && row?.kind === 'pick') {
      const meant = picking.kind === 'picking' && (namedBy(row.pick, picking.query) || moved.list === rowsKey)
      if (!meant && commanding.kind !== 'finding') return false
      take(row)
      return true
    }
    if (commanding.kind === 'finding') {
      if (!panelOpen) return false
      take(rows[onRow])
      return true
    }
    if (commanding.kind !== 'picked') return false
    if (panelOpen && rows[onRow] !== undefined) take(rows[onRow])
    else if (commanding.action !== null) {
      const { command, words } = commanding
      run(() => command.run(words.trim()))
    }
    return true
  }

  /* Back to a draft kept from before, the cursor goes after what is there, to carry on from it. */
  useLayoutEffect(() => {
    const el = ref.current
    if (el) el.setSelectionRange(el.value.length, el.value.length)
  }, [ref])

  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    el.style.height = 'auto'
    el.style.height = `${Math.min(el.scrollHeight, 200)}px`
    /* the words arriving draw over the field in its grid cell: measure again when they come and go, not only when the text changes */
  }, [value, interim, ref])

  useLayoutEffect(() => {
    const el = overlay.current
    if (!interim) {
      following.current = true
      return
    }
    if (el && following.current) el.scrollTop = newest(el)
  }, [value, interim])

  /* The overlay is what shows while words arrive, and the field under it holds less than it does, so it is the overlay that scrolls: by wheel over either, and by hand to the end. */
  const readEarlier = (e: WheelEvent<HTMLDivElement>) => {
    const el = overlay.current
    if (el) el.scrollTop += e.deltaMode === 1 ? e.deltaY * 20 : e.deltaY
  }
  const followIfAtEnd = (e: UIEvent<HTMLDivElement>) => {
    const el = e.currentTarget
    following.current = Math.abs(newest(el) - el.scrollTop) <= 4
  }
  /* what was read of it carries over to the field when the words are written down into it */
  const lastScroll = useRef(0)
  useLayoutEffect(() => {
    if (interim) return
    const el = ref.current
    if (el && lastScroll.current > 0) el.scrollTop = lastScroll.current
    lastScroll.current = 0
  }, [interim, ref])

  /*
   * What is drawn over the field's words (a command picked, the picks' chips) scrolls as they do, from the moment it shows:
   * a long draft opened at its end, or a pick completed there, shows where the caret is, never its top.
   */
  const drawnOver = commanding.kind === 'picked' || picked.length > 0
  useLayoutEffect(() => {
    if (commandWords.current && ref.current) commandWords.current.scrollTop = ref.current.scrollTop
  }, [ref, value, drawnOver])

  /* Sent while dictating: it ends the recording and waits for what was said to be written into the field, to go with the rest. */
  const [finishing, setFinishing] = useState<{ now: boolean; failed: unknown } | null>(null)
  const [notSent, setNotSent] = useState(false)
  const deliver = (now: boolean) => {
    const out = value.trim()
    if (!out && attached === 0) return
    if (now) onSendNow?.(out)
    else onSubmit(out)
  }
  /* Whether Enter, and the arrow, send now: set to steer, while the agent works and there is a way to. */
  const steering = steer && busy && onSendNow !== undefined
  const submit = (e?: FormEvent, now = steering) => {
    e?.preventDefault()
    if (finishing !== null) return
    if (commandEnter()) return
    setNotSent(false)
    if (!dictating) return deliver(now)
    setFinishing({ now, failed: dictation?.failed })
    if (elapsed !== null) dictation?.onStop()
  }
  /* Once it is written down, what was said is in the field: it goes with what was attached. A new failure keeps it all, and says why. */
  const settle = useEffectEvent(() => {
    if (finishing === null) return
    setFinishing(null)
    if (dictation?.failed !== finishing.failed) setNotSent(true)
    else deliver(finishing.now)
  })
  const finished = finishing !== null && !dictating
  useEffect(() => {
    if (finished) settle()
  }, [finished])
  /* The line goes once what couldn't be written is tried again or thrown away. */
  const failedNow = dictation?.failed != null
  useEffect(() => {
    if (!failedNow) setNotSent(false)
  }, [failedNow])
  /* A command isn't sent to the agent: no Send now beside one. */
  const canSendNow =
    busy && drafted && onSendNow !== undefined && commanding.kind !== 'picked' && !(panelOpen && commanding.kind === 'finding')
  /* The key also sends now while dictating with nothing written yet: what was said is the message, and it goes the way it was asked for. */
  const sendNowByKey = busy && (drafted || dictating) && onSendNow !== undefined

  /* A suggestion to take, while nothing is written or arriving and the agent is free. */
  const suggested = suggestion !== undefined && suggestion !== '' && !busy && !drafted && !dictating ? suggestion : null

  const shownPlaceholder = (() => {
    if (interim) return ''
    if (elapsed !== null) return t.listening
    return suggested ?? placeholder
  })()

  const note = (() => {
    if (value.includes('\n')) return t.newlineNote
    return null
  })()

  /* What the last button is. While the agent works, an empty composer offers
     to stop it; text you send waits until it is done with what it is doing, rather than cutting in. */
  const action = (() => {
    if (finishing !== null) return <IconButton icon="up" label={t.finishing} tone="fill" type="submit" busy />
    /* For a command, what it does: it isn't sent, or queued for the agent. */
    if (drafted && commanding.kind === 'picked')
      return <IconButton icon="up" label={commanding.action ?? t.send} tone="fill" type="submit" kbd={t.sendKey} />
    if (drafted)
      return <IconButton icon="up" label={busy ? (steering ? t.sendNow : t.queue) : t.send} tone="fill" type="submit" kbd={t.sendKey} />
    if (busy && onStopAgent) return <IconButton icon="square" label={t.stop} tone="fill" onClick={onStopAgent} kbd={t.stopKey} />
    if (suggested !== null) return <Kbd className={s.kbd}>{t.takeKey}</Kbd>
    if (hint) return <Kbd className={s.kbd}>{hint}</Kbd>
    return null
  })()

  /* One shape whether or not a tray shows, so the field is never rebuilt under the cursor as one comes and goes. What floats sits above the tray, not over it. */
  return (
    <div className={s.stack} data-tray-host="" {...drop.handlers}>
      {edgeShown && (
        // What moves between what floats here, as the merging pill opening into its card, reads where each stands within this (lib/edgeMorph).
        <div ref={edge} className={s.floats} data-composer-floats="">
          {carried && <div className={s.carried}>{carried}</div>}
          {above && <div className={s.above}>{above}</div>}
          {notice && <div className={s.notice}>{notice}</div>}
        </div>
      )}
      {panelOpen && (
        <div className={s.tray}>
          <CommandPanel
            state={commanding}
            rows={rows}
            note={picking.kind === 'picking' ? picking.source.note : undefined}
            active={onRow}
            id={listId}
            label={t.commands}
            onPick={take}
            onActive={setActive}
          />
        </div>
      )}
      {tray != null && <div className={s.tray}>{tray}</div>}
      <form
        ref={form}
        className={cx(s.composer, elapsed !== null && s.recording, drop.over && s.over, className)}
        onSubmit={submit}
        {...(history === undefined
          ? {}
          : {
              // Taking the focus as an attachment is taken off, so Undo reaches it.
              tabIndex: -1,
              onKeyDown: (e: KeyboardEvent<HTMLFormElement>) => {
                /* Undo and Redo, here and in the field (not in a menu opened from it): this history's, the words' and the attachments' in turn. */
                const kind = e.nativeEvent.isComposing || (e.target !== e.currentTarget && e.target !== ref.current) ? null : historyKey(e)
                if (kind === null) return
                e.preventDefault()
                step(kind)
              },
            })}
      >
        {drop.over && (
          <div className={s.dropping} aria-hidden="true">
            <Icon name="clip" size={14} />
            {t.dropFiles}
          </div>
        )}
        {queued.length > 0 && (
          <section className={s.queue} aria-label={t.queued(queued.length)}>
            <span className={s.queueHead}>
              <Icon name="clock" size={11} />
              {t.queued(queued.length)}
            </span>
            <ol className={s.queueList}>
              {queued.map((q) => (
                <li key={q.id} data-item={q.id} data-move={q.move} className={s.queued}>
                  <span className={s.queuedText}>
                    {q.text}
                    {q.attached && (
                      <span className={s.queuedAttached}>
                        {q.text ? ' · ' : ''}
                        {q.attached}
                      </span>
                    )}
                  </span>
                  {onEditQueued && (
                    <LinkButton className={s.queuedEdit} onClick={() => onEditQueued(q.id)}>
                      {t.editQueued}
                    </LinkButton>
                  )}
                  {onSendQueuedNow && (
                    <LinkButton className={s.queuedEdit} onClick={() => onSendQueuedNow(q.id)}>
                      {t.sendQueuedNow}
                    </LinkButton>
                  )}
                  {onUnqueue && <IconButton icon="close" size="small" label={t.unqueue(q.text)} onClick={() => onUnqueue(q.id)} />}
                </li>
              ))}
            </ol>
          </section>
        )}
        {/* what the consumer says of what is added: one it refused, and why; announced as it appears */}
        {onAddFiles && fileNote && (
          <Problem size="small" className={s.problem}>
            {fileNote}
          </Problem>
        )}
        {dictation?.arrived && <p className={s.imageNote}>{t.dictatedAway}</p>}
        {notSent && (
          <Problem
            size="small"
            className={s.problem}
            action={<IconButton icon="close" size="small" label={t.dismissNotSent} onClick={() => setNotSent(false)} />}
          >
            {t.notSent}
          </Problem>
        )}
        {/* what is attached grows in, and fades once taken off; only what is queued, attached or said above them moves them, not a word typed */}
        <ListMotion
          within={form}
          enter="grow"
          version={[
            ...queued.map((q) => q.move),
            onAddFiles !== undefined && fileNote !== undefined && fileNote !== '',
            dictation?.arrived === true,
            notSent,
            ...comments.map((comment) => comment.id),
            ...images.map((image) => image.id),
            ...files.map((file) => file.id),
          ]}
        >
          {attached > 0 && (
            <ul className={s.images} aria-label={t.attachments(attached)}>
              {comments.map((comment) => (
                <li key={comment.id} data-move={comment.id}>
                  <CommentChip
                    comment={comment}
                    {...(onOpenComment === undefined ? {} : { onOpen: () => onOpenComment(comment.id) })}
                    {...(onRemoveComment === undefined ? {} : { onRemove: () => takenOff(onRemoveComment, comment.id) })}
                  />
                </li>
              ))}
              {images.map((image) => (
                <li
                  key={image.id}
                  data-move={image.id}
                  className={s.image}
                  onDoubleClick={markable(image) ? () => setMarking(image.id) : undefined}
                >
                  {image.reading ? (
                    <Spinner size="small" label={t.readingImage(image.name)} />
                  ) : image.src ? (
                    <MarkedThumb
                      src={image.src}
                      alt={image.name}
                      marks={image.marks ?? []}
                      box={56}
                      {...sizeOf(image)}
                      className={s.imageThumb}
                    />
                  ) : (
                    <span role="img" aria-label={image.name} className={s.imagePlaceholder}>
                      <Icon name="image" size={14} />
                    </span>
                  )}
                  {markable(image) && (
                    <IconButton
                      className={s.imageMark}
                      icon="pencil"
                      size="small"
                      label={t.markUp(image.name)}
                      onClick={() => setMarking(image.id)}
                    />
                  )}
                  {onRemoveImage && (
                    <IconButton
                      className={s.imageRemove}
                      icon="close"
                      size="small"
                      label={t.removeImage(image.name)}
                      onClick={() => takenOff(onRemoveImage, image.id)}
                    />
                  )}
                </li>
              ))}
              {files.map((file) => (
                <li key={file.id} data-move={file.id} className={s.file}>
                  <span className={s.fileIcon}>
                    {file.reading ? (
                      <Spinner size="small" label={t.readingImage(file.name)} />
                    ) : (
                      <Icon name={file.folder ? 'folder' : 'file'} size={13} />
                    )}
                  </span>
                  <span className={s.fileMain}>
                    <span className={s.fileName}>{file.name}</span>
                    {file.meta && <span className={s.fileMeta}>{file.meta}</span>}
                  </span>
                  {onRemoveFile && (
                    <IconButton
                      className={s.fileRemove}
                      icon="close"
                      size="small"
                      label={t.removeImage(file.name)}
                      onClick={() => takenOff(onRemoveFile, file.id)}
                    />
                  )}
                </li>
              ))}
            </ul>
          )}
        </ListMotion>
        {marked !== undefined && (
          <MarkUp
            src={marked.src ?? ''}
            name={marked.name}
            {...sizeOf(marked)}
            marks={marked.marks ?? []}
            onDone={(marks) => {
              setMarking(null)
              onMarkUp?.(marked.id, marks)
            }}
            onCancel={() => setMarking(null)}
          />
        )}
        <div className={s.field} onWheel={interim ? readEarlier : undefined}>
          {/* the words still arriving, faint where they will land; while they show, this draws what is written too, and the field's own text goes clear */}
          {interim && (
            <div
              ref={overlay}
              className={s.interim}
              aria-hidden="true"
              onScroll={(e) => {
                lastScroll.current = e.currentTarget.scrollTop
                followIfAtEnd(e)
              }}
            >
              <span className={s.written}>{before}</span>
              {before && !/\s$/.test(before) ? ' ' : ''}
              <span ref={arriving}>{interim}</span>
              {after && !/^\s/.test(after) ? ' ' : ''}
              <span className={s.written}>{after}</span>
            </div>
          )}
          {/* a command picked reads as one, in cobalt, and what it takes is written ahead of the caret in grey */}
          {commanding.kind === 'picked' && <CommandWords ref={commandWords} value={value} state={commanding} />}
          {/* the picks in the words, each a chip, drawn over the field's own letters, which go clear under them */}
          {picked.length > 0 && <PickedWords ref={commandWords} value={value} ranges={picked} className={s.pickedWords} />}
          <textarea
            ref={ref}
            rows={1}
            value={value}
            className={cx((interim || commanding.kind === 'picked') && s.under, picked.length > 0 && s.marked)}
            readOnly={dictating}
            placeholder={shownPlaceholder}
            aria-label={placeholder}
            aria-describedby={note ? hintId : undefined}
            {...(panelOpen && rows.length > 0
              ? {
                  'aria-autocomplete': 'list' as const,
                  'aria-expanded': true,
                  'aria-controls': listId,
                  'aria-activedescendant': `${listId}-${onRow}`,
                }
              : {})}
            onScroll={(e) => {
              if (commandWords.current) commandWords.current.scrollTop = e.currentTarget.scrollTop
            }}
            onSelect={(e) => {
              const field = e.currentTarget
              setCaretAt(field.selectionStart === field.selectionEnd ? field.selectionStart : null)
            }}
            onFocus={(e) => {
              // Back in the field, as a draft kept from before is: the word at its caret may be a pick being typed.
              const field = e.currentTarget
              setCaretAt(field.selectionStart === field.selectionEnd ? field.selectionStart : null)
            }}
            onChange={(e) => {
              setDismissed(null)
              setCaretAt(e.target.selectionStart === e.target.selectionEnd ? e.target.selectionStart : null)
              if (history !== undefined) {
                const kind = (e.nativeEvent as Partial<InputEvent>).inputType ?? ''
                const at = selected.current ?? { start: value.length, end: value.length }
                selected.current = null
                // Letters typed, or deleted one by one, go on in a run, and a composition's updates in one; a paste, a cut or a drop is a step of its own.
                const typing = TYPING[kind] ?? null
                const field = e.target
                history.wrote({ text: value, ...at }, { text: field.value, start: field.selectionStart, end: field.selectionEnd }, typing)
              }
              onChange(e.target.value)
            }}
            onCompositionStart={() => history?.composing()}
            onBlur={(e) => {
              // Away from the field, no word is being typed: what it could pick closes.
              setCaretAt(null)
              // Where the caret was as the field is left: words put in from outside it, as a quote, go there (quoteInto).
              const field = e.currentTarget
              const here = { text: field.value, start: field.selectionStart, end: field.selectionEnd }
              history?.wrote(here, here)
            }}
            onPaste={(e) => {
              // A picture or a file on the clipboard is added, not pasted as its name; one a file manager copied may say it holds files and list none, for the host to read.
              const pasted = [...e.clipboardData.files]
              if (!onAddFiles || (pasted.length === 0 && !e.clipboardData.types.includes('Files'))) return
              e.preventDefault()
              onAddFiles(pasted, 'paste')
            }}
            onKeyDown={(e) => {
              if (
                e.key === '.' &&
                commandDown(e) &&
                !e.altKey &&
                !e.shiftKey &&
                !e.nativeEvent.isComposing &&
                !drafted &&
                busy &&
                onStopAgent
              ) {
                e.preventDefault()
                onStopAgent()
                return
              }
              /* While the commands are open, the arrows move along them, Tab takes one into the field, and Escape shuts them. */
              if (panelOpen && !e.nativeEvent.isComposing) {
                if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && rows.length > 0) {
                  e.preventDefault()
                  setActive((onRow + (e.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length)
                  return
                }
                if (e.key === 'Tab' && !e.shiftKey && rows.length > 0) {
                  e.preventDefault()
                  complete(rows[onRow])
                  return
                }
                if (e.key === 'Escape') {
                  e.preventDefault()
                  e.stopPropagation()
                  setDismissed(value)
                  return
                }
              }
              /* Tab takes the suggestion into the field, to send with Enter or change first. */
              if (e.key === 'Tab' && !e.shiftKey && suggested !== null) {
                e.preventDefault()
                onChange(suggested)
                return
              }
              if (e.key !== 'Enter' || e.shiftKey || e.nativeEvent.isComposing) return
              /* Enter while dictating ends it and waits for what was said, then sends it with the rest (submit). */
              submit(e, sendNowByKey ? commandDown(e) !== steering : false)
            }}
          />
        </div>
        <div className={s.bar}>
          <div className={s.left}>{picker}</div>
          <div className={s.right}>
            {note && (
              <span id={hintId} className={s.note}>
                {note}
              </span>
            )}
            {canSendNow && (
              <Tooltip label={steering ? t.queueNote : t.sendNowNote}>
                <ActionButton
                  className={s.sendNow}
                  onClick={() => submit(undefined, !steering)}
                  kbd={t.sendNowKey}
                  aria-label={steering ? t.queue : t.sendNow}
                >
                  <span className={s.sendNowLabel}>{steering ? t.queue : t.sendNow}</span>
                </ActionButton>
              </Tooltip>
            )}
            {meter}
            {onAddFiles && (
              <>
                <IconButton icon="clip" label={t.addFiles} onClick={() => filePicker.current?.click()} />
                <input
                  ref={filePicker}
                  type="file"
                  multiple
                  hidden
                  tabIndex={-1}
                  onChange={(e) => {
                    const picked = [...(e.target.files ?? [])]
                    // Picking the same file again is a change too.
                    e.target.value = ''
                    if (picked.length > 0) onAddFiles(picked, 'pick')
                  }}
                />
              </>
            )}
            {dictation &&
              (elapsed !== null ? (
                <button type="button" className={s.recButton} onClick={dictation.onStop} aria-label={t.stopDictating(elapsed)}>
                  <span className={s.wave} aria-hidden="true">
                    {(dictation.levels ?? QUIET).map((l, i) => (
                      <i key={i} style={cssVars({ '--l': Math.max(0, Math.min(1, l)) })} />
                    ))}
                  </span>
                  {elapsed}
                  <Icon name="square" size={11} />
                </button>
              ) : (
                <IconButton
                  ref={mic}
                  icon="mic"
                  label={micLabel(dictation, t)}
                  {...(dictation.kbd === undefined ? {} : { kbd: dictation.kbd })}
                  busy={dictation.busy}
                  progress={dictation.busy ? undefined : dictation.progress}
                  aria-expanded={dictation.expanded}
                  onClick={dictation.onStart}
                />
              ))}
            {dictation?.onChooseInput && <InputMenu dictation={dictation} onChoose={dictation.onChooseInput} t={t} />}
            {action}
          </div>
        </div>
      </form>
    </div>
  )
}

/* Beside the microphone, idle or dictating: which microphone it hears. Choosing while dictating goes on from the new one. */
function InputMenu({ dictation, onChoose, t }: { dictation: Dictation; onChoose: (id: string | null) => void; t: ComposerText }) {
  const inputs = dictation.inputs ?? []
  const chosen = dictation.input ?? SYSTEM_DEFAULT
  return (
    <Menu
      label={t.inputs}
      {...(dictation.onInputMenuOpenChange === undefined ? {} : { onOpenChange: dictation.onInputMenuOpenChange })}
      placement="above"
      align="end"
      width={260}
      {...(inputs.length === 0 ? { note: t.inputsNote } : {})}
      trigger={
        <button type="button" className={s.inputs} aria-label={t.chooseInput}>
          <Icon name="chevronD" size={10} />
        </button>
      }
    >
      <MenuRadioGroup label={t.inputs} value={chosen} onChange={(id) => onChoose(id === SYSTEM_DEFAULT ? null : id)}>
        <MenuRadioItem value={SYSTEM_DEFAULT}>{t.systemDefault}</MenuRadioItem>
        {inputs.map((input) => (
          <MenuRadioItem key={input.id} value={input.id}>
            {input.label}
          </MenuRadioItem>
        ))}
      </MenuRadioGroup>
    </Menu>
  )
}

/* How each kind of input goes on in the history (`ComposerTyping`). A composition writes by its updates, and Safari ends one by taking them off and writing what was chosen. */
const TYPING: Readonly<Record<string, ComposerTyping>> = {
  insertText: 'insert',
  deleteContentBackward: 'delete',
  deleteContentForward: 'delete',
  insertCompositionText: 'compose',
  deleteCompositionText: 'compose',
  insertFromComposition: 'compose',
}

/** Which of Undo and Redo a key asks, as the system has them: ⌘Z and ⇧⌘Z on a Mac; Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y elsewhere. */
export function historyKey(e: {
  readonly key: string
  readonly code: string
  readonly metaKey: boolean
  readonly ctrlKey: boolean
  readonly altKey: boolean
  readonly shiftKey: boolean
}): 'undo' | 'redo' | null {
  if (!primaryDown(e) || e.altKey) return null
  /* By the letter the layout gives it, or by where Z and Y sit where the layout's letters aren't Latin. */
  const latin = /^[a-z]$/i.test(e.key)
  const is = (letter: 'z' | 'y') => (latin ? e.key.toLowerCase() === letter : e.code === `Key${letter.toUpperCase()}`)
  if (is('z')) return e.shiftKey ? 'redo' : 'undo'
  if (is('y') && !isMac && !e.shiftKey) return 'redo'
  return null
}

function micLabel(d: Dictation, t: ComposerText): string {
  if (d.busy) return t.dictateBusy
  if (d.progress !== undefined) return t.dictateProgress(Math.round(Math.max(0, Math.min(1, d.progress)) * 100))
  return t.dictate
}

/* Whether the words start with a pick and go on, where a command of Althar's that takes nothing has its name. */
function pickWithWords(value: string, picks: readonly PickSource[], commands: readonly ComposerCommand[]): boolean {
  const first = pickedIn(value, picks)[0]
  if (first === undefined || first.start !== 0 || !/\S/.test(value.slice(first.end))) return false
  const name = value.slice(1, first.end).toLowerCase()
  return value.startsWith('/') && commands.some((one) => one.name === name && doneAsPicked(one))
}

/* The words written, drawn over the field letter for letter while a command is picked: its name (and what it takes, where the
   words are one of those) in cobalt, the rest as written, and what it takes ahead of the caret while nothing is. */
function CommandWords({
  ref,
  value,
  state,
}: {
  ref: RefObject<HTMLDivElement | null>
  value: string
  state: Extract<ReturnType<typeof commandState>, { kind: 'picked' }>
}) {
  const head = value.length - state.words.length
  const said = state.exact === null ? 0 : state.words.length - state.words.trimStart().length + state.exact.name.length
  const command = value.slice(0, head + said)
  const rest = value.slice(head + said)
  const ahead = state.words.trim() === '' ? state.command.takes : undefined
  return (
    <div ref={ref} className={s.commandWords} aria-hidden="true">
      <span className={s.commandName}>{command}</span>
      {rest}
      {ahead !== undefined && <span className={s.ahead}>{ahead}</span>}
    </div>
  )
}
