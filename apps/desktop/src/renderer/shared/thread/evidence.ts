import type { Evidence, ShownPicture } from '@althar/contracts'
import { EvidenceKind, unreachable } from '@althar/ui/foundations'
import { type EvidencePiece, type GalleryShot } from '@althar/ui/thread'

import { pictureUrl } from '../../../main/places/pictureAddress'
import { bytesText, linesOf, text as handedText } from '../items/handed'

/*
 * What a lead showed of its change working, as the kit's Evidence draws it
 * (the lead's finish_step): a screenshot by its digest, as a picture an
 * agent hands back is shown; a command, a test run, a response or a log as
 * what it printed, its end first; a note as it was said.
 */

const kindOf = (kind: Evidence['kind']): EvidenceKind => {
  switch (kind) {
    case 'screenshot':
      return EvidenceKind.Screenshot
    case 'recording':
      return EvidenceKind.Recording
    case 'command':
      return EvidenceKind.Command
    case 'test_run':
      return EvidenceKind.TestRun
    case 'response':
      return EvidenceKind.Response
    case 'log':
      return EvidenceKind.Log
    case 'note':
      return EvidenceKind.Note
    default:
      return unreachable(kind)
  }
}

/** One piece, as the kit draws it, by an id of its item and place. */
export const pieceOf = (evidence: Evidence, id: string): EvidencePiece => {
  const base = { id, kind: kindOf(evidence.kind), caption: evidence.caption }
  const { picture } = evidence
  if (picture !== null) {
    const facts = [
      ...(picture.width === null || picture.height === null ? [] : [handedText.size(picture.width, picture.height)]),
      bytesText(picture.bytes),
    ]
    return {
      ...base,
      form: 'picture',
      shot: {
        name: picture.name ?? evidence.caption,
        alt: evidence.caption,
        ...(picture.mediaType === 'image/gif' ? { animated: true } : {}),
        ...(picture.digest === null
          ? { status: 'failed' as const, meta: handedText.unkept[picture.unkept ?? 'unkept'] }
          : { src: pictureUrl(picture.digest), thumb: pictureUrl(picture.digest, true), meta: facts.join(' · ') }),
        ...(picture.width === null ? {} : { width: picture.width }),
        ...(picture.height === null ? {} : { height: picture.height }),
      },
    }
  }
  // What ran, or what was printed or answered, opens to it; a note is said as it is.
  if (evidence.command !== null || (evidence.kind !== 'note' && evidence.text !== null)) {
    const { lines, earlier } = linesOf(evidence.text ?? '')
    return {
      ...base,
      form: 'output',
      lines: [...lines],
      ...(earlier.length === 0 ? {} : { earlier: [...earlier] }),
      ...(evidence.dropped === 0 ? {} : { omitted: evidence.dropped }),
      ...(evidence.command === null ? {} : { command: evidence.command }),
      ...(evidence.exit === null ? {} : { exit: evidence.exit }),
    }
  }
  return { ...base, form: 'note', ...(evidence.text === null ? {} : { text: evidence.text }) }
}

/** A step result's evidence, as the kit draws it. */
export const piecesOf = (itemId: string, evidence: ReadonlyArray<Evidence>): EvidencePiece[] =>
  evidence.map((piece, index) => pieceOf(piece, `${itemId}:${index}`))

/** Pictures an agent showed the person (show_pictures), as the kit's Gallery draws them: as a step's screenshots are. */
export const shotsOf = (itemId: string, pictures: ReadonlyArray<ShownPicture>): GalleryShot[] =>
  pictures.flatMap((shown, index) => {
    const piece = pieceOf(
      { kind: 'screenshot', caption: shown.caption, picture: shown.picture, command: null, exit: null, text: null, dropped: 0 },
      `${itemId}:${index}`,
    )
    return piece.form === 'picture' ? [{ ...piece.shot, id: piece.id, caption: piece.caption }] : []
  })
