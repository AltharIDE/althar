import { crc32 } from 'node:zlib'

/*
 * Small files of each kind, made as their apps write them, for the tests that open one: this package's, and the desktop
 * app's end-to-end run. Each says what it is told to, so a test reads back its own words.
 */

const bytesOf = (text: string) => new TextEncoder().encode(text)

/** A ZIP of these parts, stored as they are. */
export const zip = (parts: Readonly<Record<string, string | Uint8Array>>): Uint8Array<ArrayBuffer> => {
  const local: Array<Buffer> = []
  const central: Array<Buffer> = []
  let at = 0
  for (const [name, content] of Object.entries(parts)) {
    const path = Buffer.from(name)
    const data = typeof content === 'string' ? Buffer.from(content) : Buffer.from(content)
    const head = Buffer.alloc(30)
    head.writeUInt32LE(0x04034b50, 0)
    head.writeUInt16LE(20, 4)
    head.writeUInt32LE(crc32(data), 14)
    head.writeUInt32LE(data.length, 18)
    head.writeUInt32LE(data.length, 22)
    head.writeUInt16LE(path.length, 26)
    const entry = Buffer.alloc(46)
    entry.writeUInt32LE(0x02014b50, 0)
    entry.writeUInt16LE(20, 4)
    entry.writeUInt16LE(20, 6)
    head.copy(entry, 16, 14, 28)
    entry.writeUInt32LE(at, 42)
    local.push(head, path, data)
    central.push(entry, path)
    at += head.length + path.length + data.length
  }
  const listed = Buffer.concat(central)
  const end = Buffer.alloc(22)
  end.writeUInt32LE(0x06054b50, 0)
  end.writeUInt16LE(central.length / 2, 8)
  end.writeUInt16LE(central.length / 2, 10)
  end.writeUInt32LE(listed.length, 12)
  end.writeUInt32LE(at, 16)
  return new Uint8Array(Buffer.concat([...local, listed, end]))
}

const escaped = (text: string) => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('"', '&quot;')

const XML = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
const OFFICE = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
const RELATIONS = 'http://schemas.openxmlformats.org/package/2006/relationships'
const DRAWING = 'http://schemas.openxmlformats.org/drawingml/2006/main'

const types = (overrides: Readonly<Record<string, string>>) =>
  `${XML}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/>${Object.entries(
    overrides,
  )
    .map(([part, type]) => `<Override PartName="${part}" ContentType="application/vnd.openxmlformats-officedocument.${type}+xml"/>`)
    .join('')}</Types>`

/** A part's relations: each a kind and what it goes to; `out`, an address outside the file. */
const relations = (all: ReadonlyArray<{ readonly id: string; readonly kind: string; readonly to: string; readonly out?: true }>) =>
  `${XML}<Relationships xmlns="${RELATIONS}">${all
    .map(
      ({ id, kind, to, out }) =>
        `<Relationship Id="${id}" Type="${OFFICE}/${kind}" Target="${escaped(to)}"${out === undefined ? '' : ' TargetMode="External"'}/>`,
    )
    .join('')}</Relationships>`

/** A paragraph of a Word document: words alone, or with how they stand. */
export interface WordParagraph {
  readonly text: string
  readonly heading?: true
  /** Goes to this address, or, starting with `#`, to a bookmark. */
  readonly link?: string
  /** Is this bookmark. */
  readonly bookmark?: string
  /** Starts a page. */
  readonly newPage?: true
  readonly font?: string
}

/** A Word document of these paragraphs, with a table after them where it has `rows`. */
export const docx = (
  paragraphs: ReadonlyArray<string | WordParagraph>,
  rows: ReadonlyArray<ReadonlyArray<string>> = [],
): Uint8Array<ArrayBuffer> => {
  const links: Array<{ readonly id: string; readonly kind: string; readonly to: string; readonly out: true }> = []
  const body = paragraphs.map((one, index) => {
    const said: WordParagraph = typeof one === 'string' ? { text: one } : one
    const look = [
      said.font === undefined
        ? ''
        : `<w:rFonts w:ascii="${said.font}" w:hAnsi="${said.font}" w:eastAsia="${said.font}" w:cs="${said.font}"/>`,
      said.heading === undefined ? '' : '<w:b/><w:sz w:val="40"/>',
    ].join('')
    const run = `<w:r>${look === '' ? '' : `<w:rPr>${look}</w:rPr>`}<w:t xml:space="preserve">${escaped(said.text)}</w:t></w:r>`
    let shown = run
    if (said.link?.startsWith('#') === true) shown = `<w:hyperlink w:anchor="${said.link.slice(1)}">${run}</w:hyperlink>`
    else if (said.link !== undefined) {
      links.push({ id: `rId${index + 10}`, kind: 'hyperlink', to: said.link, out: true })
      shown = `<w:hyperlink r:id="rId${index + 10}">${run}</w:hyperlink>`
    }
    if (said.bookmark !== undefined)
      shown = `<w:bookmarkStart w:id="${index}" w:name="${said.bookmark}"/>${shown}<w:bookmarkEnd w:id="${index}"/>`
    return `<w:p>${said.newPage === undefined ? '' : '<w:pPr><w:pageBreakBefore/></w:pPr>'}${shown}</w:p>`
  })
  const table =
    rows.length === 0
      ? ''
      : `<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid>${(rows[0] ?? []).map(() => '<w:gridCol w:w="2400"/>').join('')}</w:tblGrid>${rows
          .map(
            (row) =>
              `<w:tr>${row.map((cell) => `<w:tc><w:tcPr><w:tcW w:w="2400" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>${escaped(cell)}</w:t></w:r></w:p></w:tc>`).join('')}</w:tr>`,
          )
          .join('')}</w:tbl>`
  return zip({
    '[Content_Types].xml': types({ '/word/document.xml': 'wordprocessingml.document.main' }),
    '_rels/.rels': relations([{ id: 'rId1', kind: 'officeDocument', to: 'word/document.xml' }]),
    'word/_rels/document.xml.rels': relations(links),
    'word/document.xml': `${XML}<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="${OFFICE}"><w:body>${body.join('')}${table}<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>`,
  })
}

/** A cell: words, a number, or a formula with what it last came to. */
export type SheetCell = string | number | null | { readonly formula: string; readonly value: number }

const columnOf = (index: number): string =>
  (index < 26 ? '' : columnOf(Math.floor(index / 26) - 1)) + String.fromCharCode(65 + (index % 26))

/** A workbook of these sheets, each its rows of cells, in order. */
export const xlsx = (sheets: Readonly<Record<string, ReadonlyArray<ReadonlyArray<SheetCell>>>>): Uint8Array<ArrayBuffer> => {
  const names = Object.keys(sheets)
  const cellOf = (cell: SheetCell, at: string) => {
    if (cell === null) return ''
    if (typeof cell === 'number') return `<c r="${at}"><v>${cell}</v></c>`
    if (typeof cell === 'string') return `<c r="${at}" t="inlineStr"><is><t>${escaped(cell)}</t></is></c>`
    return `<c r="${at}"><f>${escaped(cell.formula)}</f><v>${cell.value}</v></c>`
  }
  return zip({
    '[Content_Types].xml': types({
      '/xl/workbook.xml': 'spreadsheetml.sheet.main',
      ...Object.fromEntries(names.map((_, index) => [`/xl/worksheets/sheet${index + 1}.xml`, 'spreadsheetml.worksheet'])),
    }),
    '_rels/.rels': relations([{ id: 'rId1', kind: 'officeDocument', to: 'xl/workbook.xml' }]),
    'xl/_rels/workbook.xml.rels': relations(
      names.map((_, index) => ({ id: `rId${index + 1}`, kind: 'worksheet', to: `worksheets/sheet${index + 1}.xml` })),
    ),
    'xl/workbook.xml': `${XML}<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="${OFFICE}"><sheets>${names
      .map((name, index) => `<sheet name="${escaped(name)}" sheetId="${index + 1}" r:id="rId${index + 1}"/>`)
      .join('')}</sheets></workbook>`,
    ...Object.fromEntries(
      names.map((name, index) => [
        `xl/worksheets/sheet${index + 1}.xml`,
        `${XML}<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>${(sheets[name] ?? [])
          .map(
            (row, down) =>
              `<row r="${down + 1}">${row.map((cell, across) => cellOf(cell, `${columnOf(across)}${down + 1}`)).join('')}</row>`,
          )
          .join('')}</sheetData></worksheet>`,
      ]),
    ),
  })
}

/** A slide: its title, its lines, and what is said under it. */
export interface Slide {
  readonly title: string
  readonly lines?: ReadonlyArray<string>
  readonly notes?: string
  readonly hidden?: true
  /** Where its title goes as it is pressed. */
  readonly link?: string
}

const shapeOf = (id: number, name: string, y: number, height: number, size: number, lines: ReadonlyArray<string>, link = '') =>
  `<p:sp><p:nvSpPr><p:cNvPr id="${id}" name="${name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="609600" y="${y}"/><a:ext cx="10972800" cy="${height}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>${lines
    .map((line) => `<a:p><a:r><a:rPr lang="en-US" sz="${size}">${link}</a:rPr><a:t>${escaped(line)}</a:t></a:r></a:p>`)
    .join('')}</p:txBody></p:sp>`

const GROUP =
  '<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>'

const THEME = `${XML}<a:theme xmlns:a="${DRAWING}" name="Plain"><a:themeElements><a:clrScheme name="Plain">${Object.entries({
  dk1: '1F1C16',
  lt1: 'FFFFFF',
  dk2: '44403A',
  lt2: 'F4F2EC',
  accent1: '7A3FF0',
  accent2: '2F7D4F',
  accent3: 'C2410C',
  accent4: '0369A1',
  accent5: 'B45309',
  accent6: 'BE185D',
  hlink: '0369A1',
  folHlink: '6D28D9',
})
  .map(([name, colour]) => `<a:${name}><a:srgbClr val="${colour}"/></a:${name}>`)
  .join(
    '',
  )}</a:clrScheme><a:fontScheme name="Plain"><a:majorFont><a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="Plain"><a:fillStyleLst>${'<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>'.repeat(3)}</a:fillStyleLst><a:lnStyleLst>${'<a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>'.repeat(3)}</a:lnStyleLst><a:effectStyleLst>${'<a:effectStyle><a:effectLst/></a:effectStyle>'.repeat(3)}</a:effectStyleLst><a:bgFillStyleLst>${'<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>'.repeat(3)}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>`

/** A presentation of these slides. */
export const pptx = (slides: ReadonlyArray<Slide>): Uint8Array<ArrayBuffer> => {
  const spaces = `xmlns:a="${DRAWING}" xmlns:r="${OFFICE}" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"`
  const parts: Record<string, string> = {}
  const overrides: Record<string, string> = {
    '/ppt/presentation.xml': 'presentationml.presentation.main',
    '/ppt/slideMasters/slideMaster1.xml': 'presentationml.slideMaster',
    '/ppt/slideLayouts/slideLayout1.xml': 'presentationml.slideLayout',
    '/ppt/theme/theme1.xml': 'theme',
  }
  slides.forEach((slide, index) => {
    const n = index + 1
    const links: Array<{ id: string; kind: string; to: string; out?: true }> = [
      { id: 'rId1', kind: 'slideLayout', to: '../slideLayouts/slideLayout1.xml' },
    ]
    if (slide.link !== undefined) links.push({ id: 'rId2', kind: 'hyperlink', to: slide.link, out: true })
    if (slide.notes !== undefined) {
      links.push({ id: 'rId3', kind: 'notesSlide', to: `../notesSlides/notesSlide${n}.xml` })
      overrides[`/ppt/notesSlides/notesSlide${n}.xml`] = 'presentationml.notesSlide'
      parts[`ppt/notesSlides/notesSlide${n}.xml`] =
        `${XML}<p:notes ${spaces}><p:cSld><p:spTree>${GROUP}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Notes"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>${escaped(slide.notes)}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:notes>`
      parts[`ppt/notesSlides/_rels/notesSlide${n}.xml.rels`] = relations([{ id: 'rId1', kind: 'slide', to: `../slides/slide${n}.xml` }])
    }
    overrides[`/ppt/slides/slide${n}.xml`] = 'presentationml.slide'
    parts[`ppt/slides/slide${n}.xml`] =
      `${XML}<p:sld ${spaces}${slide.hidden === undefined ? '' : ' show="0"'}><p:cSld><p:spTree>${GROUP}${shapeOf(2, 'Title', 457200, 1200000, 4400, [slide.title], slide.link === undefined ? '' : '<a:hlinkClick r:id="rId2"/>')}${
        slide.lines === undefined ? '' : shapeOf(3, 'Body', 1900000, 4000000, 2400, slide.lines)
      }</p:spTree></p:cSld></p:sld>`
    parts[`ppt/slides/_rels/slide${n}.xml.rels`] = relations(links)
  })
  const colours =
    '<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>'
  return zip({
    '[Content_Types].xml': types(overrides),
    '_rels/.rels': relations([{ id: 'rId1', kind: 'officeDocument', to: 'ppt/presentation.xml' }]),
    'ppt/presentation.xml': `${XML}<p:presentation ${spaces}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>${slides
      .map((_, index) => `<p:sldId id="${256 + index}" r:id="rId${index + 10}"/>`)
      .join('')}</p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>`,
    'ppt/_rels/presentation.xml.rels': relations([
      { id: 'rId1', kind: 'slideMaster', to: 'slideMasters/slideMaster1.xml' },
      ...slides.map((_, index) => ({ id: `rId${index + 10}`, kind: 'slide', to: `slides/slide${index + 1}.xml` })),
    ]),
    'ppt/slideMasters/slideMaster1.xml': `${XML}<p:sldMaster ${spaces}><p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>${GROUP}</p:spTree></p:cSld>${colours}<p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>`,
    'ppt/slideMasters/_rels/slideMaster1.xml.rels': relations([
      { id: 'rId1', kind: 'slideLayout', to: '../slideLayouts/slideLayout1.xml' },
      { id: 'rId2', kind: 'theme', to: '../theme/theme1.xml' },
    ]),
    'ppt/slideLayouts/slideLayout1.xml': `${XML}<p:sldLayout ${spaces} type="blank"><p:cSld><p:spTree>${GROUP}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>`,
    'ppt/slideLayouts/_rels/slideLayout1.xml.rels': relations([
      { id: 'rId1', kind: 'slideMaster', to: '../slideMasters/slideMaster1.xml' },
    ]),
    'ppt/theme/theme1.xml': THEME,
    ...parts,
  })
}

/** A PDF page: its lines from the top, each 24 points under the last, and where its first line goes. */
export interface PdfPage {
  readonly lines: ReadonlyArray<string>
  /** An address, or another page of it, from 1. */
  readonly link?: string | number
}

/** A PDF of these pages, letter size, in Helvetica. */
export const pdf = (pages: ReadonlyArray<PdfPage>): Uint8Array<ArrayBuffer> => {
  const objects: Array<string> = []
  const pageAt = (index: number) => 4 + index * 3
  objects[1] = '<< /Type /Catalog /Pages 2 0 R >>'
  objects[2] = `<< /Type /Pages /Count ${pages.length} /Kids [${pages.map((_, index) => `${pageAt(index)} 0 R`).join(' ')}] >>`
  objects[3] = '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>'
  pages.forEach(({ lines, link }, index) => {
    const at = pageAt(index)
    const drawn = `BT /F1 18 Tf 72 700 Td ${lines.map((line) => `(${line.replace(/[()\\]/g, '\\$&')}) Tj 0 -24 Td`).join(' ')} ET`
    objects[at] =
      `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents ${at + 1} 0 R${link === undefined ? '' : ` /Annots [${at + 2} 0 R]`} >>`
    objects[at + 1] = `<< /Length ${drawn.length} >>\nstream\n${drawn}\nendstream`
    const goes =
      typeof link === 'number'
        ? `/Dest [${pageAt(link - 1)} 0 R /XYZ 0 720 null]`
        : `/A << /S /URI /URI (${link ?? 'https://example.com/'}) >>`
    objects[at + 2] = `<< /Type /Annot /Subtype /Link /Rect [72 694 300 718] /Border [0 0 0] ${goes} >>`
  })
  let file = '%PDF-1.7\n'
  const starts: Array<number> = []
  for (let id = 1; id < objects.length; id += 1) {
    starts[id] = file.length
    file += `${id} 0 obj\n${objects[id]}\nendobj\n`
  }
  const table = file.length
  file += `xref\n0 ${objects.length}\n0000000000 65535 f \n${starts
    .slice(1)
    .map((start) => `${String(start).padStart(10, '0')} 00000 n \n`)
    .join('')}trailer\n<< /Size ${objects.length} /Root 1 0 R >>\nstartxref\n${table}\n%%EOF\n`
  return new Uint8Array(bytesOf(file))
}

/** A notebook: markdown cells as words, code cells with what they printed and the picture they drew. */
export const ipynb = (
  cells: ReadonlyArray<
    { readonly words: string } | { readonly code: string; readonly ran?: number; readonly printed?: string; readonly png?: string }
  >,
  language = 'python',
): string =>
  JSON.stringify({
    nbformat: 4,
    nbformat_minor: 5,
    metadata: { language_info: { name: language } },
    cells: cells.map((cell) =>
      'words' in cell
        ? { cell_type: 'markdown', metadata: {}, source: cell.words }
        : {
            cell_type: 'code',
            metadata: {},
            execution_count: cell.ran ?? null,
            source: cell.code,
            outputs: [
              ...(cell.printed === undefined ? [] : [{ output_type: 'stream', name: 'stdout', text: cell.printed }]),
              ...(cell.png === undefined ? [] : [{ output_type: 'display_data', metadata: {}, data: { 'image/png': cell.png } }]),
            ],
          },
    ),
  })

/** A second of a tone, as a WAV. */
export const wav = (seconds = 1, pitch = 440): Uint8Array<ArrayBuffer> => {
  const rate = 8000
  const samples = Math.round(rate * seconds)
  const file = Buffer.alloc(44 + samples * 2)
  file.write('RIFF', 0)
  file.writeUInt32LE(36 + samples * 2, 4)
  file.write('WAVEfmt ', 8)
  file.writeUInt32LE(16, 16)
  file.writeUInt16LE(1, 20)
  file.writeUInt16LE(1, 22)
  file.writeUInt32LE(rate, 24)
  file.writeUInt32LE(rate * 2, 28)
  file.writeUInt16LE(2, 32)
  file.writeUInt16LE(16, 34)
  file.write('data', 36)
  file.writeUInt32LE(samples * 2, 40)
  for (let i = 0; i < samples; i += 1) file.writeInt16LE(Math.round(Math.sin((i / rate) * 2 * Math.PI * pitch) * 12_000), 44 + i * 2)
  return new Uint8Array(file)
}

/** A drawing of one colour. */
export const svg = (colour: string, width = 240, height = 160): string =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}"><rect width="${width}" height="${height}" rx="16" fill="${colour}"/></svg>\n`
