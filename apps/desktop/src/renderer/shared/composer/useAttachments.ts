import {
  type AgentModels,
  type AttachedFile,
  type LineComment,
  MESSAGE_FILES,
  MESSAGE_IMAGES,
  type Picture,
  type SentFile,
  type SentCanvasComment,
  type SentImage,
} from '@althar/contracts'
import { type AddedBy, type ComposerFile, type ComposerImage, type Mark, notesText, putBack } from '@althar/ui/composer'
import { useEffect, useState } from 'react'

import { pictureUrl } from '../../../main/places/pictureAddress'
import type { Host } from '../../data/Services'
import { draftHistory, draftOf, nextImageId as next, setDraftDictated, setDraftFiles, setDraftImages, useDraftAttached } from './drafts'
import { draftImages, type KeptImage } from './draftImages'
import { type Attached, metaOf, refusedText, text as filesText } from '../items/files'
import {
  afterPaint,
  type Flatten,
  flattenInWindow,
  pictureOf,
  previewOf,
  type Reading,
  readImage,
  readMarked,
  remember,
  type Shrink,
  sentOf,
  shrinkInWindow,
  text,
} from '../items/images'

/*
 * What waits to go with what the person writes in one composer: images and
 * files, read as they are added, shown, taken off, and sent with the
 * message. An image (PNG, JPEG, GIF, WebP) is read here and drawn small, and
 * goes as an image to an agent that takes them (its models' `images`); any
 * other file, a folder, or an image for an agent that says it doesn't take
 * them, goes as a file: main measures it and grants it (`main/attachments`),
 * and the runtime copies it where the agent reads as the message goes
 * (ADR-064). An image with no file behind it, as a pasted screenshot, can't
 * go as a file: for an agent that doesn't take images, it is refused, and
 * any added before that agent was picked hold the message back with a word
 * of why, rather than going nowhere. Where the agent hasn't said, images go,
 * and the runtime says in the thread if they weren't passed on.
 */

/** The agent a message would go to: its name, and whether it takes images (null where it hasn't said). */
export interface Receiver {
  readonly name: string
  readonly takes: boolean | null
}

/** Whether an agent takes images, as its models say; null where it hasn't said, or there is no agent to say. */
export const takesImages = (models: ReadonlyArray<AgentModels> | null, agentId: string | null): boolean | null =>
  models?.find((agent) => agent.agentId === agentId)?.images ?? null

/** What goes with a message: the images as sent, and as its window copy names them; and the files so. */
export interface Outgoing {
  readonly sent: ReadonlyArray<SentImage>
  readonly pictures: ReadonlyArray<Picture>
  readonly files: ReadonlyArray<SentFile>
  /** The files as the window's copy of the message shows them, until the store's arrives. */
  readonly attached: ReadonlyArray<AttachedFile>
  /** Some of its words were dictated, even if edited after: the agent is told so. Set with the images, so each send carries it. */
  readonly dictated?: boolean
  /** Comments on lines of the task's diff (decisions: desktop-app § Comments on the diff), sent with it from the Changes view. */
  readonly comments?: ReadonlyArray<LineComment>
  /** The person's comments on canvases, kept with the message as it is sent (ADR-104). */
  readonly canvasComments?: ReadonlyArray<SentCanvasComment>
  /** The pins' notes of its marked images, as the message says them under the person's words: `1: …`. */
  readonly notes?: string
  /** The images as they waited, with the marks still on them, to put back where Althar didn't take the message. */
  readonly held?: ReadonlyArray<Waiting>
  /** Runs in the window as soon as the runtime accepts the message. */
  readonly onAccepted?: () => void
}

/** What a send or a switch carries of a message's images, files and comments on the diff and of its being dictated: nothing where it has none. */
export const sentWith = (
  outgoing: Outgoing | undefined,
): {
  readonly images?: ReadonlyArray<SentImage>
  readonly files?: ReadonlyArray<SentFile>
  readonly dictated?: boolean
  readonly comments?: ReadonlyArray<LineComment>
  readonly canvasComments?: ReadonlyArray<SentCanvasComment>
} => ({
  ...(outgoing === undefined || outgoing.sent.length === 0 ? {} : { images: outgoing.sent }),
  ...(outgoing === undefined || outgoing.files.length === 0 ? {} : { files: outgoing.files }),
  ...(outgoing?.dictated === true ? { dictated: true } : {}),
  ...(outgoing?.comments === undefined || outgoing.comments.length === 0 ? {} : { comments: outgoing.comments }),
  ...(outgoing?.canvasComments === undefined || outgoing.canvasComments.length === 0 ? {} : { canvasComments: outgoing.canvasComments }),
})

/** What a queued message went with, as its item says. */
export interface Said {
  readonly pictures: ReadonlyArray<Picture>
  readonly files: ReadonlyArray<AttachedFile>
  readonly dictated?: boolean
  readonly comments?: ReadonlyArray<LineComment>
}

/** What goes again with a queued message: its images by their digests and its files by their copies, which Althar keeps, and its being dictated. */
export const outgoingOf = (said: Said): Outgoing => {
  const kept = said.pictures.flatMap((picture, index) =>
    picture.digest === null ? [] : [{ picture: { ...picture, digest: picture.digest }, name: picture.name ?? text.image(index + 1) }],
  )
  return {
    sent: kept.map(({ picture, name }) => sentOf({ data: null, digest: picture.digest, name })),
    pictures: kept.map(({ picture }) => picture),
    files: said.files.map((file) => ({ kept: file.id })),
    attached: said.files,
    ...(said.dictated === true ? { dictated: true } : {}),
    ...(said.comments === undefined ? {} : { comments: said.comments }),
  }
}

/** An image waiting in a thread's draft. */
export interface Waiting {
  readonly id: string
  readonly name: string
  /** Null while it is read. */
  readonly ready: Ready | null
}

/**
 * An image as it was added (its bytes, picture and copy to draw), and what the person has drawn on it since. The marks
 * are data beside the original, which they never change, so marking up again stays editable; they are drawn into the
 * pixels as it is sent, ahead of time here so sending waits for nothing (`drawn`).
 */
export interface Ready {
  readonly data: string | null
  readonly picture: Picture & { readonly digest: string }
  readonly src: string
  readonly marks?: ReadonlyArray<Mark>
  /** The image with its marks drawn into it, as it will be sent: null while it is drawn. Present as long as there are marks. */
  readonly drawn?: Reading | null
}

/** A file or folder waiting in a thread's draft. */
export interface WaitingFile {
  readonly id: string
  readonly name: string
  /** Null while main measures it. */
  readonly ready: { readonly sent: SentFile; readonly attached: AttachedFile } | null
}

/** What adds files: main, which measures and grants each (`Host.attach`), and reads those copied in the file manager off the clipboard. */
export type Attacher = Pick<Host, 'attach' | 'attachPasted'>

/** The kinds the window reads and draws as images; any other file goes as a file. */
const PICTURE_TYPES: ReadonlyArray<string> = ['image/png', 'image/jpeg', 'image/gif', 'image/webp']

export interface Attachments {
  /** What the composer takes, for the agent the message would go to. */
  readonly props: (receiver: Receiver) => {
    readonly images: ReadonlyArray<ComposerImage>
    readonly files: ReadonlyArray<ComposerFile>
    readonly onAddFiles: (files: ReadonlyArray<File>, how?: AddedBy) => void
    readonly onRemoveImage: (id: string) => void
    readonly onMarkUp: (id: string, marks: ReadonlyArray<Mark>) => void
    readonly onRemoveFile: (id: string) => void
    readonly fileNote?: string
  }
  /** What goes with a message now; null where it can't go yet, with the composer saying why. */
  readonly take: (receiver: Receiver, readingCrop?: boolean) => Outgoing | null
  /** Takes every image and file off, once its message is sent, and forgets what Undo would have put back. */
  readonly clear: () => void
  /** Puts back what went with a message Althar didn't take, before any added since, bytes and all, to send again. */
  readonly giveBack: (outgoing: Outgoing) => void
  /** Whether a queued message's images and files fit beside those waiting, to take it back to edit; saying why not where they don't. */
  readonly fits: (said: Said) => boolean
  /**
   * Puts back the images and files of a message taken back from the queue, after any already there; returns how to take
   * exactly those off again, leaving any added or removed since as they are, as where the lead had the message already.
   */
  readonly restore: (said: Said) => () => void
}

/** A file main measured and granted, as it waits to go and as the window's copy of its message shows it. */
const readyOf = (attached: Extract<Attached, { ok: true }>): NonNullable<WaitingFile['ready']> => ({
  sent: { grant: attached.grant },
  attached: {
    id: attached.grant,
    name: attached.name,
    kind: attached.kind,
    mediaType: null,
    bytes: attached.bytes,
    entries: attached.entries,
    // Where its copy will be is the runtime's to say.
    path: '',
  },
})

/*
 * What each image or file added came to as its reading ended: read, or null where it failed. One taken off while it was
 * read comes back with Undo as its reading came to (`takeOff`). Held by the one it was for, it goes with it.
 */
const readAs = new WeakMap<Waiting | WaitingFile, Waiting | WaitingFile | null>()

/**
 * Takes one off a draft's list, as a step Undo puts back where it was, as it was (`draftHistory`). The step holds it, so
 * it goes once the history does: as its message is sent, or the step falls past those kept.
 */
const takeOff = <T extends Waiting | WaitingFile>(
  key: string,
  list: () => ReadonlyArray<T>,
  set: (change: (now: ReadonlyArray<T>) => ReadonlyArray<T>) => void,
  id: string,
) => {
  const now = list()
  const at = now.findIndex((one) => one.id === id)
  const one = now[at]
  if (one === undefined) return
  // Those before it, for it to come back after, whatever else comes and goes meanwhile.
  const before = now.slice(0, at).map((x) => x.id)
  let gone: T = one
  const off = () => {
    const there = list().find((x) => x.id === id)
    if (there === undefined) return false
    gone = there
    set((all) => all.filter((x) => x.id !== id))
    return true
  }
  off()
  draftHistory(key).push({
    undo: () => {
      // Still read as it went: it comes back as read, or not at all where its reading failed since.
      const back = gone.ready === null && readAs.has(gone) ? (readAs.get(gone) as T | null) : gone
      if (back === null) return false
      set((all) => putBack(all, back, before))
      return true
    },
    redo: off,
  })
}

/** Whether two sets of marks are the same, as drawn. */
const sameMarks = (a: ReadonlyArray<Mark>, b: ReadonlyArray<Mark>) => JSON.stringify(a) === JSON.stringify(b)

/** An image with these marks on it, or as it was added where there are none. */
const markedAs = (ready: Ready, marks: ReadonlyArray<Mark>): Ready => {
  const { marks: _marks, drawn: _drawn, ...original } = ready
  return marks.length === 0 ? original : { ...original, marks, drawn: null }
}

/** The marks an image has, none where it has none. */
const marksOf = (ready: Ready | null): ReadonlyArray<Mark> => ready?.marks ?? []

/* The marks being drawn into each image right now (by its draft and id), so one set is drawn once however many times it is asked for. */
const drawing = new Map<string, ReadonlyArray<Mark>>()

/*
 * Draws an image's marks into it, behind the press that made them, so the person can go on: its result is kept with the
 * image, which is held back from sending until it is there. An answer for marks the image has since changed, or for an
 * image taken off meanwhile, is dropped: it is drawn again where the image comes back (`useAttachments`).
 */
const draw = (key: string, id: string, name: string, ready: Ready, shrink: Shrink, flatten: Flatten) => {
  const { marks } = ready
  const at = `${key}:${id}`
  if (marks === undefined || ready.data === null || drawing.get(at) === marks) return
  drawing.set(at, marks)
  void afterPaint()
    .then(() => readMarked({ name, data: ready.data as string }, marks, shrink, flatten))
    .then((drawn) => {
      if (drawing.get(at) === marks) drawing.delete(at)
      setDraftImages<Waiting>(key, (now) =>
        now.map((one) => (one.id === id && one.ready?.marks === marks ? { ...one, ready: { ...one.ready, drawn } } : one)),
      )
    })
}

/** The kind of a stored image's bytes, drawn as an image waiting. */
const waitingFrom = (kept: KeptImage): Waiting => ({
  id: next(),
  name: kept.name,
  ready: {
    data: kept.data,
    picture: {
      digest: kept.digest,
      mediaType: kept.mediaType,
      bytes: kept.bytes,
      width: kept.width,
      height: kept.height,
      name: kept.name,
      unkept: null,
    },
    src: `data:${kept.mediaType};base64,${kept.data}`,
    ...(kept.marks.length === 0 ? {} : { marks: kept.marks, drawn: null }),
  },
})

const keptFrom = (waiting: ReadonlyArray<Waiting>): ReadonlyArray<KeptImage> =>
  waiting.flatMap((one) =>
    one.ready === null || one.ready.data === null
      ? []
      : [
          {
            name: one.name,
            mediaType: one.ready.picture.mediaType,
            data: one.ready.data,
            digest: one.ready.picture.digest,
            bytes: one.ready.picture.bytes,
            width: one.ready.picture.width,
            height: one.ready.picture.height,
            marks: marksOf(one.ready),
          },
        ],
  )

/* What each draft's kept images were last written as, so one drawn or read again isn't written over itself. */
const written = new Map<string, string>()

/** Keeps a draft's images in the window's profile, where they differ from what was kept last. */
const keep = (key: string, kept: ReadonlyArray<KeptImage>) => {
  const as = JSON.stringify(kept.map((one) => [one.name, one.digest, one.marks]))
  if (written.get(key) === as) return
  written.set(key, as)
  void draftImages.write(key, kept).catch(() => written.delete(key))
}

/** How long a message waits for the images its draft kept to be read, at most. */
const KEPT_WAIT = 2000

/* The drafts whose kept images this window has read (or found none of): until then what it holds isn't written over them. */
const loaded = new Set<string>()

/** The images and files waiting in the draft kept under `key` (`drafts.ts`). */
export function useAttachments(
  key: string,
  host: Attacher,
  shrink: Shrink = shrinkInWindow,
  flatten: Flatten = flattenInWindow,
): Attachments {
  // Not the words: a screen with its images isn't drawn again for each one typed.
  const { images: waiting, files: waitingFiles, dictated } = useDraftAttached<Waiting, WaitingFile>(key)
  const setWaiting = (change: (now: ReadonlyArray<Waiting>) => ReadonlyArray<Waiting>) => setDraftImages(key, change)
  const setFiles = (change: (now: ReadonlyArray<WaitingFile>) => ReadonlyArray<WaitingFile>) => setDraftFiles(key, change)
  const [note, setNote] = useState<string | null>(null)
  // Until the images kept with the draft are read, a message can't go: they are part of it.
  const [, setLoading] = useState(!loaded.has(key))

  // The images the draft held when the window last closed, with their marks: back once, as the window first shows the draft.
  // What was added while they were read goes after them, and none is lost to the other.
  useEffect(() => {
    if (loaded.has(key)) return
    // Nothing waits on storage that doesn't answer: after a while the draft goes without what it kept.
    let timer: ReturnType<typeof setTimeout> | undefined
    const gone = new Promise<ReadonlyArray<KeptImage>>((resolve) => (timer = setTimeout(() => resolve([]), KEPT_WAIT)))
    void Promise.race([draftImages.read(key).catch(() => []), gone]).then((kept) => {
      clearTimeout(timer)
      loaded.add(key)
      const back = kept.slice(0, Math.max(0, MESSAGE_IMAGES.count - draftOf(key).images.length)).map(waitingFrom)
      if (back.length > 0) setWaiting((now) => [...back, ...now])
      else if (draftOf(key).images.length > 0) keep(key, keptFrom(draftOf<Waiting>(key).images))
      setLoading(false)
    })
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once for a draft, whatever else changes
  }, [key])
  // Images with marks that no drawing is on its way to (kept from before, or put back by Undo after their drawing was dropped): drawn.
  useEffect(() => {
    for (const one of waiting)
      if (one.ready !== null && one.ready.marks !== undefined && one.ready.drawn === null)
        draw(key, one.id, one.name, one.ready, shrink, flatten)
    // eslint-disable-next-line react-hooks/exhaustive-deps -- as the images change
  }, [key, waiting])
  // What the draft holds is kept as it changes, once what was kept is read.
  useEffect(() => {
    if (loaded.has(key)) keep(key, keptFrom(waiting))
  }, [key, waiting])

  const addImages = (files: ReadonlyArray<File>) => {
    // Clipboard reads can finish after another paste or drop has added attachments.
    const room = Math.max(0, MESSAGE_IMAGES.count - draftOf(key).images.length)
    if (files.length > room) setNote(text.tooMany)
    const reading = files.slice(0, room).map((file) => {
      const waiting: Waiting = { id: next(), name: file.name.trim() === '' ? text.pasted : file.name, ready: null }
      return { file, waiting }
    })
    setWaiting((now) => [...now, ...reading.map(({ waiting }) => waiting)])
    for (const { file, waiting } of reading)
      void readImage(file, shrink).then((read) => {
        const { id } = waiting
        if (!read.ok) {
          setNote(read.note)
          readAs.set(waiting, null)
          return setWaiting((now) => now.filter((one) => one.id !== id))
        }
        const { image } = read
        const ready: Waiting = {
          id,
          name: image.name,
          ready: { data: image.data, picture: { ...pictureOf(image), digest: image.digest }, src: image.src },
        }
        readAs.set(waiting, ready)
        setWaiting((now) => now.map((one) => (one.id === id ? ready : one)))
      })
  }

  /** Files main is asked of, each shown as it is measured; one it refuses goes, and the line says why: `unread`, where it has no file behind it. */
  const addFiles = (
    asked: ReadonlyArray<{ readonly name: string; readonly read: () => Promise<Attached | null>; readonly unread?: string }>,
  ) => {
    const room = Math.max(0, MESSAGE_FILES.count - draftOf(key).files.length)
    if (asked.length > room) setNote(filesText.tooMany)
    const reading = asked.slice(0, room).map((one) => {
      const waiting: WaitingFile = { id: next(), name: one.name, ready: null }
      return { ...one, waiting }
    })
    setFiles((now) => [...now, ...reading.map(({ waiting }) => waiting)])
    for (const { waiting, name, read, unread } of reading)
      void read()
        .catch(() => null)
        .then((attached) => {
          const { id } = waiting
          if (attached === null || !attached.ok) {
            setNote(attached === null ? (unread ?? filesText.unreadable(name)) : refusedText(attached))
            readAs.set(waiting, null)
            return setFiles((now) => now.filter((one) => one.id !== id))
          }
          const ready: WaitingFile = { id, name: attached.name, ready: readyOf(attached) }
          readAs.set(waiting, ready)
          setFiles((now) => now.map((one) => (one.id === id ? ready : one)))
        })
  }

  const add = async (files: ReadonlyArray<File>, receiver: Receiver, how: AddedBy) => {
    setNote(null)
    // Copied in the file manager and pasted: the clipboard names the files, which go as dropped, whatever picture of them the page has.
    if (how === 'paste') {
      const copied = await host.attachPasted().catch(() => [])
      if (copied.length > 0) {
        // A picture among them is an image, read from its own bytes, for an agent that takes them; anything else, a file.
        const images = receiver.takes === false ? [] : copied.flatMap((one) => (one.ok && one.picture !== undefined ? [one] : []))
        if (images.length > 0)
          addImages(images.map((one) => new File([new Uint8Array(one.picture?.data ?? [])], one.name, { type: one.picture?.type ?? '' })))
        const rest = copied.filter((one) => !images.some((image) => image === one))
        if (rest.length > 0) addFiles(rest.map((attached) => ({ name: attached.name, read: () => Promise.resolve(attached) })))
        return
      }
    }
    const pictured = (file: File) => PICTURE_TYPES.includes(file.type)
    // An image for an agent that doesn't take them goes as a file, where there is one behind it.
    const asImages = receiver.takes === false ? [] : files.filter(pictured)
    const asFiles = files.filter((file) => !asImages.includes(file))
    if (asImages.length > 0) addImages(asImages)
    if (asFiles.length === 0) return
    addFiles(
      asFiles.map((file) => ({
        name: file.name.trim() === '' && pictured(file) ? text.pasted : file.name,
        read: () => host.attach(file),
        // A picture with nothing behind it, as a pasted screenshot, can't go as a file to an agent that doesn't take images.
        ...(pictured(file) ? { unread: text.refused(receiver.name) } : {}),
      })),
    )
  }

  /** Gives an image these marks, or takes them all off: at once, with its picture drawn behind. False where it can't be marked. */
  const setMarks = (id: string, marks: ReadonlyArray<Mark>): boolean => {
    const one = draftOf<Waiting>(key).images.find((image) => image.id === id)
    if (one?.ready == null || one.ready.data === null) return false
    const ready = markedAs(one.ready, marks)
    setWaiting((now) => now.map((image) => (image.id === id ? { ...image, ready } : image)))
    setNote(null)
    draw(key, id, one.name, ready, shrink, flatten)
    return true
  }

  /** The marks an image ended up with: a step Undo takes back to the image as it was, without them. */
  const marking = (id: string, marks: ReadonlyArray<Mark>) => {
    const was = marksOf(draftOf<Waiting>(key).images.find((image) => image.id === id)?.ready ?? null)
    if (sameMarks(was, marks) || !setMarks(id, marks)) return
    draftHistory(key).push({ undo: () => setMarks(id, was), redo: () => setMarks(id, marks) })
  }

  const props = (receiver: Receiver) => {
    // Waiting for an agent that doesn't take them, images hold the message back, and say so before it is sent.
    const shown = waiting.length > 0 && receiver.takes === false ? text.blocked(receiver.name) : note
    return {
      images: waiting.map((one): ComposerImage => ({
        id: one.id,
        name: one.name,
        ...(one.ready === null
          ? { reading: true }
          : {
              src: one.ready.src,
              ...(one.ready.picture.width === null || one.ready.picture.height === null
                ? {}
                : { width: one.ready.picture.width, height: one.ready.picture.height }),
              ...(one.ready.marks === undefined ? {} : { marks: one.ready.marks }),
              // Marks are drawn over its own bytes: one the window holds none of, as a queued message's, can't have them.
              ...(one.ready.data === null ? { markable: false } : {}),
            }),
      })),
      files: waitingFiles.map((one): ComposerFile => ({
        id: one.id,
        name: one.name,
        ...(one.ready === null
          ? { reading: true }
          : { meta: metaOf(one.ready.attached), ...(one.ready.attached.kind === 'folder' ? { folder: true } : {}) }),
      })),
      onAddFiles: (files: ReadonlyArray<File>, how: AddedBy = 'drop') => void add(files, receiver, how),
      onRemoveImage: (id: string) => {
        setNote(null)
        takeOff(key, () => draftOf<Waiting>(key).images, setWaiting, id)
      },
      onMarkUp: marking,
      onRemoveFile: (id: string) => {
        setNote(null)
        takeOff(key, () => draftOf<unknown, WaitingFile>(key).files, setFiles, id)
      },
      ...(shown === null ? {} : { fileNote: shown }),
    }
  }

  const take = (receiver: Receiver, readingCrop = false): Outgoing | null => {
    if (waiting.length > 0 && receiver.takes === false) return null
    if (!loaded.has(key)) {
      setNote(text.stillReading)
      return null
    }
    // More than a message carries, as after one given back beside others added meanwhile: none is dropped, and the person picks.
    if (waiting.length > MESSAGE_IMAGES.count) {
      setNote(text.tooMany)
      return null
    }
    if (waitingFiles.length > MESSAGE_FILES.count) {
      setNote(filesText.tooMany)
      return null
    }
    if (readingCrop || waiting.some((one) => one.ready === null)) {
      setNote(text.stillReading)
      return null
    }
    if (waitingFiles.some((one) => one.ready === null)) {
      setNote(filesText.stillReading)
      return null
    }
    // Marks are drawn into the pixels as it goes: not before they are, and not where they couldn't be.
    for (const one of waiting) {
      const drawn = one.ready?.marks === undefined ? undefined : one.ready.drawn
      if (drawn === null) {
        setNote(text.stillReading)
        return null
      }
      if (drawn !== undefined && !drawn.ok) {
        setNote(drawn.note)
        return null
      }
    }
    // Each by the name it shows under, which its picture carries too; one marked up as it is with its marks drawn in.
    const ready = waiting.flatMap((one) => {
      if (one.ready === null) return []
      const { drawn } = one.ready
      if (drawn?.ok === true) {
        const { image } = drawn
        return [{ data: image.data, picture: { ...pictureOf(image), digest: image.digest, name: one.name }, src: image.src }]
      }
      return [{ ...one.ready, picture: { ...one.ready.picture, name: one.name } }]
    })
    const files = waitingFiles.flatMap((one) => (one.ready === null ? [] : [one.ready]))
    // Drawn from its own bytes in the thread, the moment it is sent.
    for (const one of ready) if (one.data !== null) remember(one.picture.digest, one.src)
    const notes = notesText(
      waiting.flatMap((one) => (one.ready === null ? [] : [{ marks: marksOf(one.ready) }])),
      text.image,
    )
    return {
      sent: ready.map((one) => sentOf({ data: one.data, digest: one.picture.digest, name: one.picture.name })),
      pictures: ready.map((one) => one.picture),
      files: files.map((one) => one.sent),
      attached: files.map((one) => one.attached),
      ...(notes === '' ? {} : { notes }),
      ...(ready.length === 0 ? {} : { held: waiting.filter((one) => one.ready !== null) }),
      ...(dictated ? { dictated: true } : {}),
    }
  }

  return {
    props,
    take,
    clear: () => {
      setNote(null)
      setWaiting(() => [])
      setFiles(() => [])
      // Sent: what was taken off before can't come back into the next message.
      draftHistory(key).clear()
    },
    giveBack: (outgoing) => {
      // As they waited, original and marks: the message goes again from the same draft.
      const held = outgoing.held?.map((one): Waiting => ({ ...one, id: next() }))
      const given =
        (held ?? []).length > 0
          ? (held ?? [])
          : outgoing.pictures.flatMap((picture, index): ReadonlyArray<Waiting> => {
              const sent = outgoing.sent[index]
              if (picture.digest === null || sent === undefined) return []
              const data = 'data' in sent ? sent.data : null
              const src =
                data === null ? (previewOf(picture.digest) ?? pictureUrl(picture.digest, true)) : `data:${picture.mediaType};base64,${data}`
              return [
                { id: next(), name: picture.name ?? text.pasted, ready: { data, picture: { ...picture, digest: picture.digest }, src } },
              ]
            })
      setWaiting((now) => [...given, ...now])
      const files = outgoing.attached.flatMap((attached, index): ReadonlyArray<WaitingFile> => {
        const sent = outgoing.files[index]
        return sent === undefined ? [] : [{ id: next(), name: attached.name, ready: { sent, attached } }]
      })
      setFiles((now) => [...files, ...now])
      // Its words came back in the composer: so did their being dictated.
      if (outgoing.dictated === true) setDraftDictated(key, true)
    },
    fits: (said) => {
      const kept = said.pictures.filter((picture) => picture.digest !== null).length
      if (waiting.length + kept > MESSAGE_IMAGES.count) {
        setNote(text.noRoom)
        return false
      }
      if (waitingFiles.length + said.files.length > MESSAGE_FILES.count) {
        setNote(filesText.noRoom)
        return false
      }
      return true
    },
    restore: (said) => {
      // Kept by the store, they go again by their digests; the files by the copies Althar made of them.
      const kept = said.pictures.flatMap((picture) => (picture.digest === null ? [] : [{ ...picture, digest: picture.digest }]))
      const pictures = kept.map((picture, index) => ({
        id: next(),
        name: picture.name ?? text.image(index + 1),
        ready: { data: null, picture, src: previewOf(picture.digest) ?? pictureUrl(picture.digest, true) },
      }))
      const files = said.files.map((attached) => ({ id: next(), name: attached.name, ready: { sent: { kept: attached.id }, attached } }))
      setWaiting((now) => [...now, ...pictures])
      setFiles((now) => [...now, ...files])
      const put = new Set([...pictures, ...files].map((one) => one.id))
      return () => {
        setWaiting((now) => now.filter((one) => !put.has(one.id)))
        setFiles((now) => now.filter((one) => !put.has(one.id)))
      }
    },
  }
}
