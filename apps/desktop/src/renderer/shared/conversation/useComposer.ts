import type { LineComment, SessionSummary } from '@althar/contracts'
import { type PickSource, quoteInto, withNotes } from '@althar/ui/composer'

import {
  canvasCommentsOf,
  cropsOf,
  giveBackLines,
  isDiffDraft,
  readingCommentCrops,
  takeComments,
  toLineComment,
  withComments,
} from '../composer/comments'
import { draftHistory, draftOf, focusDraft, setDraftDictated, useSetDraft } from '../composer/drafts'
import { withQueued } from '../items/items'
import type { Choice } from '../models/models'
import { type Attachments, type Outgoing, outgoingOf, type Receiver, type Said } from '../composer/useAttachments'
import type { Lead } from './useLead'
import { usePicks } from './usePicks'

/*
 * What the person says in a conversation's composer, the same in every one:
 * the words in its draft and the comments gathered there, with the images
 * and files waiting beside them, as one message, to the agent picked to take
 * over where one is (useLead), else as its screen sends it; and a message
 * waiting its turn, taken back to change, or sent now. What Althar doesn't
 * take goes back in the composer as it was: words, images, comments, and the
 * agent picked. Words an agent said, quoted from its thread, go in at the
 * caret, unsent.
 */

/** What a composer holds, taken from it as one message. */
export interface Message {
  /** The person's words, then the comments, as the agent reads them. */
  readonly words: string
  readonly outgoing: Outgoing
  /** Its comments on lines of the diff, where it carries any. */
  readonly lines: ReadonlyArray<LineComment>
  /** Althar has it: the comments it carried leave the draft. */
  readonly kept: () => void
  /**
   * Althar didn't take it: its comments, images and files are back in the draft, and its being dictated. Its words are the
   * caller's to put back, first: a draft with no words has nothing dictated.
   */
  readonly back: () => void
}

/**
 * What the composer of the draft at `draft` holds, taken from it as one message, to `receiver`: the comments' crops go as
 * pictures where the agent takes them, after its own. Null where its images or files can't go yet, or a crop is still
 * being read, when the composer says why and keeps it all.
 */
export const takeMessage = (draft: string, images: Attachments, receiver: Receiver, body: string): Message | null => {
  const pictures = receiver.takes !== false
  const own = images.take(receiver, pictures && readingCommentCrops(draft))
  if (own === null) return null
  const batch = takeComments(draft)
  images.clear()
  const gathered = batch.taken
  const crops = pictures ? cropsOf(gathered) : { sent: [], pictures: [] }
  const lines = gathered.filter(isDiffDraft).map(toLineComment)
  return {
    // The person's words, the notes of their pins under them, then the comments.
    words: withComments(withNotes(body, own.notes ?? ''), gathered, own.sent.length, pictures),
    outgoing: {
      ...own,
      sent: [...own.sent, ...crops.sent],
      pictures: [...own.pictures, ...crops.pictures],
      canvasComments: canvasCommentsOf(gathered),
      onAccepted: () => batch.finish(true),
      ...(lines.length === 0 ? {} : { comments: lines }),
    },
    lines,
    kept: () => batch.finish(true),
    back: () => {
      batch.finish(false)
      images.giveBack(own)
    },
  }
}

/** A message waiting its turn, as its composer's queue shows it (`queuedOf`). */
export interface Queued extends Said {
  readonly id: string
  readonly text: string
}

/** How a screen sends what its composer holds, where no other agent takes over with it. */
export interface Sending {
  /** Who it goes to: whether that agent takes images, and its name, for the note where one can't go. */
  readonly receiver: Receiver
  /** Sends it, to the lead or starting one, now or after what the lead is doing: whether Althar has it. */
  readonly deliver: (words: string, now: boolean, outgoing: Outgoing) => Promise<boolean>
  /** Once it is taken from the composer, on its way. */
  readonly taken?: () => void
  /** Once Althar has the comments on lines of the diff it carried. */
  readonly linesKept?: () => void
}

export interface Composer {
  /**
   * Sends what the composer holds, to the agent picked to take over where one is, else as `sending` says. One Althar
   * doesn't take goes back in the composer: words, images and comments, and the agent picked to take over.
   */
  readonly submit: (body: string, now: boolean, sending: Sending) => void
  /**
   * Takes a message from the queue back into the composer to change, at once. One the agent had already read comes back
   * where it was, the line saying why, and the composer goes back to what it held, unless written in since. One whose
   * images or files wouldn't fit beside those waiting stays in the queue, and the composer says why.
   */
  readonly edit: (id: string, queued: ReadonlyArray<Queued>) => void
  /**
   * Sends a message waiting its turn now, interrupting the agent, rather than when it is done: out of the queue, and said
   * again, at once. One the agent has already read stays as it was; one Althar didn't take goes back in the composer, as one
   * taken back to change does.
   */
  readonly sendQueuedNow: (id: string, queued: ReadonlyArray<Queued>) => void
  /**
   * Puts words an agent said in the composer at once, quoted, ahead of where its caret was, and gives it the focus with the
   * caret under them: a step Undo takes back whole. Nothing is sent.
   */
  readonly quote: (words: string) => void
  /**
   * What a `/` at the start of a word picks, for the composer (`picks`): the skills and commands of the agent it sends to.
   * Each pick sent goes as that agent names it (`/name`, Codex's `$name`); given back, it is as it was written.
   */
  readonly picks: ReadonlyArray<PickSource>
  /** The words with each pick in them as the agent names it, for what the screen sends itself (a new aside's first words). */
  readonly saidAs: (words: string) => string
}

/**
 * The composer of a conversation: its draft's key (drafts.ts), its images and files, who leads it, and its conversation,
 * with its thread and the session holding it, once there are.
 */
export const useComposer = (
  draft: string,
  images: Attachments,
  lead: Lead,
  conversation: {
    readonly takeBack: (itemId: string, refused?: () => void) => boolean
    readonly sendQueuedNow: (itemId: string, body: string, images?: Outgoing, unsent?: () => void) => void
    readonly handOver: (choice: Choice, body: string, images?: Outgoing) => Promise<boolean>
  },
  about: {
    readonly threadId: string | null
    readonly session: SessionSummary | null
    /** The agent what is said next goes to, as the screen's picker says it: whether its session is on the thread or not. */
    readonly agentId: string | null
  },
): Composer => {
  const setDraft = useSetDraft(draft)
  const picks = usePicks(about.threadId, about.agentId, about.session)

  const submit = (body: string, now: boolean, { receiver, deliver, taken, linesKept }: Sending) => {
    // Its picks as the agent names them; what goes back to the composer is as the person wrote it.
    const message = takeMessage(draft, images, receiver, picks.said(body))
    if (message === null) return
    setDraft('')
    taken?.()
    const saying = lead.say()
    const restore = () => {
      setDraft((current) => withQueued(current, body))
      message.back()
      saying.back()
    }
    const said =
      saying.to === null ? deliver(message.words, now, message.outgoing) : conversation.handOver(saying.to, message.words, message.outgoing)
    void said.then((accepted) => {
      if (!accepted) return restore()
      saying.kept()
      message.kept()
      if (message.lines.length > 0) linesKept?.()
    }, restore)
  }

  const edit = (id: string, queued: ReadonlyArray<Queued>) => {
    const said = queued.find((message) => message.id === id)
    if (said === undefined || !images.fits(said)) return
    let was: string | null = null
    let put: string | null = null
    // Taken back where the agent had it already: the words, images, files and comments, and whether it was dictated, as the
    // composer held them.
    let unrestore: () => void = () => undefined
    const dictatedBefore = draftOf(draft).dictated
    const refused = () => {
      setDraft((current) => (current === put && was !== null ? was : current))
      unrestore()
      setDraftDictated(draft, dictatedBefore)
    }
    if (!conversation.takeBack(id, refused)) return
    setDraft((current) => {
      was = current
      put = withQueued(current, said.text)
      return put
    })
    if (said.dictated === true) setDraftDictated(draft, true)
    const unimage = images.restore(said)
    // Its comments on the diff wait there again, to be sent with the next; taken off with the rest where it was refused.
    const uncomment = said.comments === undefined ? () => undefined : giveBackLines(draft, said.comments)
    unrestore = () => {
      unimage()
      uncomment()
    }
  }

  const sendQueuedNow = (id: string, queued: ReadonlyArray<Queued>) => {
    const said = queued.find((message) => message.id === id)
    if (said === undefined) return
    conversation.sendQueuedNow(id, said.text, outgoingOf(said), () => {
      setDraft((current) => withQueued(current, said.text))
      if (said.dictated === true) setDraftDictated(draft, true)
      images.restore(said)
      // Its comments on the diff wait there again, to be sent with the next.
      if (said.comments !== undefined) giveBackLines(draft, said.comments)
    })
  }

  const quote = (words: string) => {
    const put = quoteInto(draftHistory(draft), draftOf(draft).text, words)
    setDraft(put.text)
    focusDraft(draft, put.start)
  }

  return { submit, edit, sendQueuedNow, quote, picks: picks.sources, saidAs: picks.said }
}
