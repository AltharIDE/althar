import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { docx, ipynb, pdf, pptx, wav, xlsx } from '@althar/documents/testing'

/*
 * The files the live test shows in the viewer (tests/live.rs), small and made as their apps write them:
 * `bun crates/web-helper/scripts/files.ts` writes them again.
 */
const files: Readonly<Record<string, string | Uint8Array>> = {
  'paper.pdf': pdf([{ lines: ['Refunds on paper', 'The first page'] }, { lines: ['The second page'] }]),
  'letter.docx': docx([{ text: 'Refunds in a letter', heading: true }, { text: 'Dear reader' }]),
  'deck.pptx': pptx([{ title: 'Refunds on a slide', lines: ['One line'] }]),
  'book.xlsx': xlsx({
    Refunds: [
      ['Order', 'Amount'],
      ['A-1', 12],
    ],
  }),
  'notes.ipynb': ipynb([{ words: '# Refunds in a notebook' }, { code: 'print(1)', ran: 1, printed: 'printed 1' }]),
  'table.csv': 'Order,Amount\nA-1,Refunds in a table\n',
  'tone.wav': wav(0.2),
}
for (const [name, content] of Object.entries(files)) writeFileSync(join(import.meta.dirname, '../tests/files', name), content)
