import { DocumentError } from '../worker/failure'

/*
 * What an Office file says of itself before an engine has it. It is a zip, so a few kilobytes can unpack to more than
 * there is memory for: its directory says how much each part unpacks to, and one past what an engine can hold isn't
 * opened. One locked by a password is another format altogether, an OLE file around the encrypted zip.
 */

/** The largest an engine can hold: WebAssembly's memory ends at 4 GB, and reading a file takes about twice its parts. */
export const UNPACKED = 1.5 * 1024 ** 3

const END = 0x06054b50
const ENTRY = 0x02014b50

export const checkOfficePackage = (buffer: ArrayBuffer): void => {
  const view = new DataView(buffer)
  if (view.byteLength > 8 && view.getUint32(0) === 0xd0cf11e0) {
    // The old binary formats are OLE too, and none of those is named .docx, .xlsx or .pptx by what writes them.
    throw new DocumentError('password')
  }
  // Its directory ends with a record of 22 bytes and a comment of up to 64 KB.
  let end = view.byteLength - 22
  const least = Math.max(0, end - 0xffff)
  while (end >= least && view.getUint32(end, true) !== END) end -= 1
  if (end < least || end < 0) throw new DocumentError('damaged')
  const count = view.getUint16(end + 10, true)
  let at = view.getUint32(end + 16, true)
  let unpacked = 0
  for (let index = 0; index < count; index += 1) {
    if (at + 46 > view.byteLength || view.getUint32(at, true) !== ENTRY) throw new DocumentError('damaged')
    unpacked += view.getUint32(at + 24, true)
    if (unpacked > UNPACKED) throw new DocumentError('too-large')
    at += 46 + view.getUint16(at + 28, true) + view.getUint16(at + 30, true) + view.getUint16(at + 32, true)
  }
}
