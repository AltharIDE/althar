import { createHash } from 'node:crypto'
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
  `${XML}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="svg" ContentType="image/svg+xml"/>${Object.entries(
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

/** A picture in a file: its bytes, and how large it is shown, in pixels. */
export interface Picture {
  readonly kind: 'png' | 'svg'
  readonly bytes: Uint8Array | string
  readonly width: number
  readonly height: number
}

/** Pixels in the units Office places things by. */
const emu = (pixels: number) => Math.round(pixels * 9525)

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
  /** Is the next of a numbered list. */
  readonly numbered?: true
  /** Stands after its words, in their line. */
  readonly picture?: Picture
}

/** A Word document of these paragraphs, with a table after them where it has `rows`, and words at the top and foot of each page. */
export const docx = (
  paragraphs: ReadonlyArray<string | WordParagraph>,
  rows: ReadonlyArray<ReadonlyArray<string>> = [],
  { header, footer }: { readonly header?: string; readonly footer?: string } = {},
): Uint8Array<ArrayBuffer> => {
  const links: Array<{ readonly id: string; readonly kind: string; readonly to: string; readonly out?: true }> = []
  const parts: Record<string, string | Uint8Array> = {}
  const overrides: Record<string, string> = {}
  const body = paragraphs.map((one, index) => {
    const said: WordParagraph = typeof one === 'string' ? { text: one } : one
    const look = [
      said.font === undefined
        ? ''
        : `<w:rFonts w:ascii="${said.font}" w:hAnsi="${said.font}" w:eastAsia="${said.font}" w:cs="${said.font}"/>`,
      said.heading === undefined ? '' : '<w:b/><w:sz w:val="40"/>',
    ].join('')
    let run = `<w:r>${look === '' ? '' : `<w:rPr>${look}</w:rPr>`}<w:t xml:space="preserve">${escaped(said.text)}</w:t></w:r>`
    if (said.picture !== undefined) {
      const { kind, bytes, width, height } = said.picture
      const id = `rId${index + 1000}`
      links.push({ id, kind: 'image', to: `media/image${index}.${kind}` })
      parts[`word/media/image${index}.${kind}`] = bytes
      const size = `cx="${emu(width)}" cy="${emu(height)}"`
      run += `<w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><wp:extent ${size}/><wp:docPr id="${index + 1}" name="Picture"/><a:graphic xmlns:a="${DRAWING}"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="${index + 1}" name="Picture"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="${id}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext ${size}/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>`
    }
    let shown = run
    if (said.link?.startsWith('#') === true) shown = `<w:hyperlink w:anchor="${said.link.slice(1)}">${run}</w:hyperlink>`
    else if (said.link !== undefined) {
      links.push({ id: `rId${index + 10}`, kind: 'hyperlink', to: said.link, out: true })
      shown = `<w:hyperlink r:id="rId${index + 10}">${run}</w:hyperlink>`
    }
    if (said.bookmark !== undefined)
      shown = `<w:bookmarkStart w:id="${index}" w:name="${said.bookmark}"/>${shown}<w:bookmarkEnd w:id="${index}"/>`
    const stands = [
      said.newPage === undefined ? '' : '<w:pageBreakBefore/>',
      said.numbered === undefined ? '' : '<w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>',
    ].join('')
    return `<w:p>${stands === '' ? '' : `<w:pPr>${stands}</w:pPr>`}${shown}</w:p>`
  })
  const spaces = `xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="${OFFICE}"`
  const around = Object.entries({ header, footer }).flatMap(([name, text]) => {
    if (text === undefined) return []
    links.push({ id: `rId-${name}`, kind: name, to: `${name}1.xml` })
    overrides[`/word/${name}1.xml`] = `wordprocessingml.${name}`
    const root = name === 'header' ? 'w:hdr' : 'w:ftr'
    parts[`word/${name}1.xml`] = `${XML}<${root} ${spaces}><w:p><w:r><w:t>${escaped(text)}</w:t></w:r></w:p></${root}>`
    return [`<w:${name}Reference w:type="default" r:id="rId-${name}"/>`]
  })
  if (paragraphs.some((one) => typeof one !== 'string' && one.numbered !== undefined)) {
    links.push({ id: 'rId-numbering', kind: 'numbering', to: 'numbering.xml' })
    overrides['/word/numbering.xml'] = 'wordprocessingml.numbering'
    parts['word/numbering.xml'] =
      `${XML}<w:numbering ${spaces}><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>`
  }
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
    '[Content_Types].xml': types({ '/word/document.xml': 'wordprocessingml.document.main', ...overrides }),
    '_rels/.rels': relations([{ id: 'rId1', kind: 'officeDocument', to: 'word/document.xml' }]),
    'word/_rels/document.xml.rels': relations(links),
    'word/document.xml': `${XML}<w:document ${spaces}><w:body>${body.join('')}${table}<w:sectPr>${around.join('')}<w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>`,
    ...parts,
  })
}

/** A cell: words, a number, or a formula with what it last came to. */
export type SheetCell = string | number | null | { readonly formula: string; readonly value: number }

const columnOf = (index: number): string =>
  (index < 26 ? '' : columnOf(Math.floor(index / 26) - 1)) + String.fromCharCode(65 + (index % 26))

/** How a sheet stands, beside its cells. */
export interface SheetLook {
  /** The cells joined into one, such as `A1:C1`. */
  readonly merged?: ReadonlyArray<string>
  /** Rows by their numbers and columns by theirs, both from 1, nobody sees. */
  readonly hiddenRows?: ReadonlyArray<number>
  readonly hiddenColumns?: ReadonlyArray<number>
  /** How many rows at its top and columns at its left stay as it scrolls. */
  readonly frozen?: { readonly rows: number; readonly columns: number }
  /** Where cells lead: an address, or, starting with `#`, a cell of a sheet, such as `#Two!B3`. */
  readonly links?: Readonly<Record<string, string>>
  /** Nobody sees it. */
  readonly hidden?: true
  /** How wide its columns are, in characters. */
  readonly width?: number
  /** A chart of bars by their names, from the cell D2 to J15. */
  readonly bars?: Readonly<Record<string, number>>
}

/** A workbook of these sheets, each its rows of cells, in order, with how they stand by their names, open on the one named. */
export const xlsx = (
  sheets: Readonly<Record<string, ReadonlyArray<ReadonlyArray<SheetCell>>>>,
  looks: Readonly<Record<string, SheetLook>> = {},
  open?: string,
): Uint8Array<ArrayBuffer> => {
  const names = Object.keys(sheets)
  const parts: Record<string, string> = {}
  const overrides: Record<string, string> = {}
  const sheetOf = (name: string, index: number) => {
    const { merged = [], hiddenRows = [], hiddenColumns = [], frozen, links = {}, width, bars } = looks[name] ?? {}
    const n = index + 1
    const goes = Object.entries(links).map(([ref, to], at) => ({ ref, to, id: `rId${at + 10}`, inside: to.startsWith('#') }))
    const related: Array<{ id: string; kind: string; to: string; out?: true }> = goes.flatMap(({ id, to, inside }) =>
      inside ? [] : [{ id, kind: 'hyperlink', to, out: true as const }],
    )
    if (bars !== undefined) {
      related.push({ id: 'rId1', kind: 'drawing', to: `../drawings/drawing${n}.xml` })
      overrides[`/xl/drawings/drawing${n}.xml`] = 'drawing'
      overrides[`/xl/charts/chart${n}.xml`] = 'drawingml.chart'
      parts[`xl/drawings/_rels/drawing${n}.xml.rels`] = relations([{ id: 'rId1', kind: 'chart', to: `../charts/chart${n}.xml` }])
      parts[`xl/drawings/drawing${n}.xml`] =
        `${XML}<xdr:wsDr xmlns:xdr="${DRAWING.replace('/main', '/spreadsheetDrawing')}" xmlns:a="${DRAWING}"><xdr:twoCellAnchor><xdr:from><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>9</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>14</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:graphicFrame><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Chart"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="${CHART}"><c:chart xmlns:c="${CHART}" xmlns:r="${OFFICE}" r:id="rId1"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>`
      parts[`xl/charts/chart${n}.xml`] = chartOf(bars)
    }
    if (related.length > 0) parts[`xl/worksheets/_rels/sheet${n}.xml.rels`] = relations(related)
    const pane =
      frozen === undefined
        ? ''
        : `<sheetViews><sheetView workbookViewId="0"><pane${frozen.columns === 0 ? '' : ` xSplit="${frozen.columns}"`}${frozen.rows === 0 ? '' : ` ySplit="${frozen.rows}"`} topLeftCell="${columnOf(frozen.columns)}${frozen.rows + 1}" state="frozen"/></sheetView></sheetViews>`
    // The hidden ones, and, where the rest are of a width, those between them.
    const edges = [0, ...hiddenColumns, 16_385]
    const columns = edges.slice(1).map((column, at) => {
      const from = (edges[at] ?? 0) + 1
      const between =
        width === undefined || from === column ? '' : `<col min="${from}" max="${column - 1}" width="${width}" customWidth="1"/>`
      return column > 16_384 ? between : `${between}<col min="${column}" max="${column}" width="0" hidden="1"/>`
    })
    const rows = [...(sheets[name] ?? [])]
    while (rows.length < Math.max(0, ...hiddenRows)) rows.push([])
    const after = [
      merged.length === 0
        ? ''
        : `<mergeCells count="${merged.length}">${merged.map((ref) => `<mergeCell ref="${ref}"/>`).join('')}</mergeCells>`,
      goes.length === 0
        ? ''
        : `<hyperlinks>${goes.map(({ ref, id, to, inside }) => `<hyperlink ref="${ref}" ${inside ? `location="${escaped(to.slice(1))}"` : `r:id="${id}"`}/>`).join('')}</hyperlinks>`,
      bars === undefined ? '' : '<drawing r:id="rId1"/>',
    ].join('')
    const space = after === '' ? '' : ` xmlns:r="${OFFICE}"`
    return `${XML}<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"${space}>${pane}${columns.join('') === '' ? '' : `<cols>${columns.join('')}</cols>`}<sheetData>${rows
      .map(
        (row, down) =>
          `<row r="${down + 1}"${hiddenRows.includes(down + 1) ? ' hidden="1"' : ''}>${row.map((cell, across) => cellOf(cell, `${columnOf(across)}${down + 1}`)).join('')}</row>`,
      )
      .join('')}</sheetData>${after}</worksheet>`
  }
  const cellOf = (cell: SheetCell, at: string) => {
    if (cell === null) return ''
    if (typeof cell === 'number') return `<c r="${at}"><v>${cell}</v></c>`
    if (typeof cell === 'string') return `<c r="${at}" t="inlineStr"><is><t>${escaped(cell)}</t></is></c>`
    return `<c r="${at}"><f>${escaped(cell.formula)}</f><v>${cell.value}</v></c>`
  }
  const written = Object.fromEntries(names.map((name, index) => [`xl/worksheets/sheet${index + 1}.xml`, sheetOf(name, index)]))
  const first = open === undefined ? '' : `<bookViews><workbookView activeTab="${names.indexOf(open)}"/></bookViews>`
  return zip({
    '[Content_Types].xml': types({
      '/xl/workbook.xml': 'spreadsheetml.sheet.main',
      ...Object.fromEntries(names.map((_, index) => [`/xl/worksheets/sheet${index + 1}.xml`, 'spreadsheetml.worksheet'])),
      ...overrides,
    }),
    '_rels/.rels': relations([{ id: 'rId1', kind: 'officeDocument', to: 'xl/workbook.xml' }]),
    'xl/_rels/workbook.xml.rels': relations(
      names.map((_, index) => ({ id: `rId${index + 1}`, kind: 'worksheet', to: `worksheets/sheet${index + 1}.xml` })),
    ),
    'xl/workbook.xml': `${XML}<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="${OFFICE}">${first}<sheets>${names
      .map(
        (name, index) =>
          `<sheet name="${escaped(name)}" sheetId="${index + 1}"${looks[name]?.hidden === undefined ? '' : ' state="hidden"'} r:id="rId${index + 1}"/>`,
      )
      .join('')}</sheets></workbook>`,
    ...written,
    ...parts,
  })
}

/** A slide: its title, its lines, and what is said under it. */
export interface Slide {
  readonly title: string
  readonly lines?: ReadonlyArray<string>
  readonly notes?: string
  readonly hidden?: true
  /** Where its title goes as it is pressed: an address, or another slide, from 1. */
  readonly link?: string | number
  /** How its title stands: in this font, bold, and turned about its middle, in degrees. */
  readonly font?: string
  /** By its own words, or by the style of the box they are in. */
  readonly bold?: true | 'box'
  readonly turned?: number
  readonly table?: ReadonlyArray<ReadonlyArray<string>>
  /** A chart of bars, by their names. */
  readonly bars?: Readonly<Record<string, number>>
  /** Under its title, at its left: as it is, or filling a box of its size over and over, with a shadow where it says so, as many times over as it says. */
  readonly picture?: Picture & { readonly repeated?: true; readonly shadow?: true | number }
}

/** What all of a deck's slides look like: the fonts of its theme, and the one its master gives to titles. */
export interface DeckLook {
  readonly heading?: string
  readonly body?: string
  readonly titles?: { readonly font: string; readonly bold?: true }
}

const shapeOf = (
  id: number,
  name: string,
  y: number,
  height: number,
  size: number,
  lines: ReadonlyArray<string>,
  { link = '', font, bold, turned }: { readonly link?: string } & Pick<Slide, 'font' | 'bold' | 'turned'> = {},
) =>
  `<p:sp><p:nvSpPr><p:cNvPr id="${id}" name="${name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm${turned === undefined ? '' : ` rot="${turned * 60_000}"`}><a:off x="609600" y="${y}"/><a:ext cx="10972800" cy="${height}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/>${bold === 'box' ? '<a:lstStyle><a:lvl1pPr><a:defRPr b="1"/></a:lvl1pPr></a:lstStyle>' : '<a:lstStyle/>'}${lines
    .map(
      (line) =>
        `<a:p><a:r><a:rPr lang="en-US" sz="${size}"${bold === true ? ' b="1"' : ''}>${font === undefined ? '' : `<a:latin typeface="${escaped(font)}"/>`}${link}</a:rPr><a:t>${escaped(line)}</a:t></a:r></a:p>`,
    )
    .join('')}</p:txBody></p:sp>`

const TOP = 1900000

const pictureOf = ({ width, height, repeated, shadow }: NonNullable<Slide['picture']>) => {
  const box = `<a:xfrm><a:off x="609600" y="${TOP}"/><a:ext cx="${emu(width)}" cy="${emu(height)}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>`
  const under =
    shadow === undefined
      ? ''
      : '<a:effectLst><a:outerShdw blurRad="635000" dist="127000" dir="2700000"><a:srgbClr val="000000"/></a:outerShdw></a:effectLst>'
  const one =
    repeated === undefined
      ? `<p:pic><p:nvPicPr><p:cNvPr id="4" name="Picture"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId4"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>${box}${under}</p:spPr></p:pic>`
      : `<p:sp><p:nvSpPr><p:cNvPr id="4" name="Fill"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>${box}<a:blipFill><a:blip r:embed="rId4"/><a:tile tx="0" ty="0" sx="100000" sy="100000" flip="none" algn="tl"/></a:blipFill>${under}</p:spPr></p:sp>`
  return one.repeat(typeof shadow === 'number' ? shadow : 1)
}

const frameOf = (id: number, uri: string, content: string) =>
  `<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="${id}" name="Frame ${id}"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="609600" y="${TOP}"/><a:ext cx="6096000" cy="3429000"/></p:xfrm><a:graphic><a:graphicData uri="${uri}">${content}</a:graphicData></a:graphic></p:graphicFrame>`

const tableOf = (rows: ReadonlyArray<ReadonlyArray<string>>) =>
  frameOf(
    5,
    `${DRAWING.replace('/main', '/table')}`,
    `<a:tbl><a:tblPr/><a:tblGrid>${(rows[0] ?? []).map(() => '<a:gridCol w="2032000"/>').join('')}</a:tblGrid>${rows
      .map(
        (row) =>
          `<a:tr h="457200">${row.map((cell) => `<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1800"/><a:t>${escaped(cell)}</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>`).join('')}</a:tr>`,
      )
      .join('')}</a:tbl>`,
  )

const CHART = DRAWING.replace('/main', '/chart')

const chartOf = (bars: Readonly<Record<string, number>>) => {
  const points = (values: ReadonlyArray<string | number>) =>
    `<c:ptCount val="${values.length}"/>${values.map((value, at) => `<c:pt idx="${at}"><c:v>${escaped(String(value))}</c:v></c:pt>`).join('')}`
  return `${XML}<c:chartSpace xmlns:c="${CHART}" xmlns:a="${DRAWING}" xmlns:r="${OFFICE}"><c:chart><c:plotArea><c:layout/><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:f>Sheet1!$A$1</c:f><c:strCache>${points(Object.keys(bars))}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>Sheet1!$B$1</c:f><c:numCache>${points(Object.values(bars))}</c:numCache></c:numRef></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:scaling/><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling/><c:delete val="0"/><c:axPos val="l"/><c:crossAx val="1"/></c:valAx></c:plotArea></c:chart></c:chartSpace>`
}

const GROUP =
  '<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>'

const themeOf = ({ heading = 'Arial', body = 'Arial' }: DeckLook) =>
  `${XML}<a:theme xmlns:a="${DRAWING}" name="Plain"><a:themeElements><a:clrScheme name="Plain">${Object.entries({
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
    )}</a:clrScheme><a:fontScheme name="Plain"><a:majorFont><a:latin typeface="${escaped(heading)}"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="${escaped(body)}"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="Plain"><a:fillStyleLst>${'<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>'.repeat(3)}</a:fillStyleLst><a:lnStyleLst>${'<a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>'.repeat(3)}</a:lnStyleLst><a:effectStyleLst>${'<a:effectStyle><a:effectLst/></a:effectStyle>'.repeat(3)}</a:effectStyleLst><a:bgFillStyleLst>${'<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>'.repeat(3)}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>`

/** A presentation of these slides. */
export const pptx = (slides: ReadonlyArray<Slide>, look: DeckLook = {}): Uint8Array<ArrayBuffer> => {
  const spaces = `xmlns:a="${DRAWING}" xmlns:r="${OFFICE}" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"`
  const parts: Record<string, string | Uint8Array> = {}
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
    if (typeof slide.link === 'number') links.push({ id: 'rId2', kind: 'slide', to: `slide${slide.link}.xml` })
    else if (slide.link !== undefined) links.push({ id: 'rId2', kind: 'hyperlink', to: slide.link, out: true })
    if (slide.picture !== undefined) {
      links.push({ id: 'rId4', kind: 'image', to: `../media/image${n}.${slide.picture.kind}` })
      parts[`ppt/media/image${n}.${slide.picture.kind}`] = slide.picture.bytes
    }
    if (slide.bars !== undefined) {
      links.push({ id: 'rId5', kind: 'chart', to: `../charts/chart${n}.xml` })
      overrides[`/ppt/charts/chart${n}.xml`] = 'drawingml.chart'
      parts[`ppt/charts/chart${n}.xml`] = chartOf(slide.bars)
    }
    if (slide.notes !== undefined) {
      links.push({ id: 'rId3', kind: 'notesSlide', to: `../notesSlides/notesSlide${n}.xml` })
      overrides[`/ppt/notesSlides/notesSlide${n}.xml`] = 'presentationml.notesSlide'
      parts[`ppt/notesSlides/notesSlide${n}.xml`] =
        `${XML}<p:notes ${spaces}><p:cSld><p:spTree>${GROUP}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Notes"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>${escaped(slide.notes)}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:notes>`
      parts[`ppt/notesSlides/_rels/notesSlide${n}.xml.rels`] = relations([{ id: 'rId1', kind: 'slide', to: `../slides/slide${n}.xml` }])
    }
    overrides[`/ppt/slides/slide${n}.xml`] = 'presentationml.slide'
    parts[`ppt/slides/slide${n}.xml`] =
      `${XML}<p:sld ${spaces}${slide.hidden === undefined ? '' : ' show="0"'}><p:cSld><p:spTree>${GROUP}${shapeOf(
        2,
        'Title',
        457200,
        1200000,
        4400,
        [slide.title],
        {
          ...slide,
          link:
            slide.link === undefined
              ? ''
              : `<a:hlinkClick r:id="rId2"${typeof slide.link === 'number' ? ' action="ppaction://hlinksldjump"' : ''}/>`,
        },
      )}${slide.lines === undefined ? '' : shapeOf(3, 'Body', TOP, 4000000, 2400, slide.lines)}${
        slide.picture === undefined ? '' : pictureOf(slide.picture)
      }${slide.table === undefined ? '' : tableOf(slide.table)}${
        slide.bars === undefined ? '' : frameOf(6, CHART, `<c:chart xmlns:c="${CHART}" r:id="rId5"/>`)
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
    'ppt/slideMasters/slideMaster1.xml': `${XML}<p:sldMaster ${spaces}><p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>${GROUP}</p:spTree></p:cSld>${colours}<p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst>${
      look.titles === undefined
        ? ''
        : `<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr${look.titles.bold === undefined ? '' : ' b="1"'}><a:latin typeface="${escaped(look.titles.font)}"/></a:defRPr></a:lvl1pPr></p:titleStyle></p:txStyles>`
    }</p:sldMaster>`,
    'ppt/slideMasters/_rels/slideMaster1.xml.rels': relations([
      { id: 'rId1', kind: 'slideLayout', to: '../slideLayouts/slideLayout1.xml' },
      { id: 'rId2', kind: 'theme', to: '../theme/theme1.xml' },
    ]),
    'ppt/slideLayouts/slideLayout1.xml': `${XML}<p:sldLayout ${spaces} type="blank"><p:cSld><p:spTree>${GROUP}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>`,
    'ppt/slideLayouts/_rels/slideLayout1.xml.rels': relations([
      { id: 'rId1', kind: 'slideMaster', to: '../slideMasters/slideMaster1.xml' },
    ]),
    'ppt/theme/theme1.xml': themeOf(look),
    ...parts,
  })
}

/** A PDF page: its lines from the top, each 24 points under the last, and where its first line goes. */
export interface PdfPage {
  readonly lines: ReadonlyArray<string>
  /** An address, another page of it, from 1, or, starting with `#`, the page of that name. */
  readonly link?: string | number
  /** Is the page links name so. */
  readonly name?: string
  /** A script its link runs, rather than going anywhere. */
  readonly script?: string
  /** Its width and height, in points. */
  readonly size?: readonly [number, number]
  /** How far it is turned as it is shown, in degrees. */
  readonly turned?: 90 | 180 | 270
  /** One of the fonts every reader has, such as Symbol. */
  readonly font?: string
}

/** What a locked PDF's password is filled up with. */
const FILL = Buffer.from('28bf4e5e4e758a4164004e56fffa01082e2e00b6d0683e802f0ca9fe6453697a', 'hex')

const md5 = (...parts: ReadonlyArray<Uint8Array>) => createHash('md5').update(Buffer.concat(parts)).digest()

const rc4 = (key: Uint8Array, data: Uint8Array) => {
  const state = Uint8Array.from({ length: 256 }, (_, at) => at)
  const swap = (a: number, b: number) => {
    ;[state[a], state[b]] = [state[b]!, state[a]!]
  }
  for (let i = 0, j = 0; i < 256; i += 1) {
    j = (j + state[i]! + key[i % key.length]!) % 256
    swap(i, j)
  }
  let j = 0
  return Buffer.from(
    data.map((byte, at) => {
      const i = (at + 1) % 256
      j = (j + state[i]!) % 256
      swap(i, j)
      return byte ^ state[(state[i]! + state[j]!) % 256]!
    }),
  )
}

/** Locks a PDF as its first format did: what each object of it says, locked, and what it says of its lock. */
const lockOf = (password: string) => {
  const filled = Buffer.concat([Buffer.from(password, 'latin1'), FILL]).subarray(0, 32)
  const id = Buffer.from('althar-test-file')
  const owner = rc4(md5(filled).subarray(0, 5), filled)
  const key = md5(filled, owner, Buffer.from([0xfc, 0xff, 0xff, 0xff]), id).subarray(0, 5)
  return {
    said: `<< /Filter /Standard /V 1 /R 2 /P -4 /O <${owner.toString('hex')}> /U <${rc4(key, FILL).toString('hex')}> >>`,
    id: `[<${id.toString('hex')}> <${id.toString('hex')}>]`,
    of: (object: number, text: string) =>
      rc4(md5(key, Buffer.from([object & 0xff, object >> 8, 0, 0, 0])).subarray(0, 10), Buffer.from(text, 'latin1')),
  }
}

/** A PDF of these pages, letter size, in Helvetica, opened by a password where it is given one. */
export const pdf = (pages: ReadonlyArray<PdfPage>, password?: string): Uint8Array<ArrayBuffer> => {
  const objects: Array<string> = []
  const pageAt = (index: number) => 4 + index * 3
  const lock = password === undefined ? undefined : lockOf(password)
  const wordsIn = (object: number, text: string) => (lock === undefined ? `(${text})` : `<${lock.of(object, text).toString('hex')}>`)
  const named = pages.flatMap(({ name }, index) => (name === undefined ? [] : [`/${name} [${pageAt(index)} 0 R /XYZ 0 396 null]`]))
  objects[1] = `<< /Type /Catalog /Pages 2 0 R${named.length === 0 ? '' : ` /Dests << ${named.join(' ')} >>`} >>`
  objects[2] = `<< /Type /Pages /Count ${pages.length} /Kids [${pages.map((_, index) => `${pageAt(index)} 0 R`).join(' ')}] >>`
  objects[3] = '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>'
  pages.forEach(({ lines, link, script, size: [width, height] = [612, 792], turned, font }, index) => {
    const at = pageAt(index)
    const drawn = `BT /F1 18 Tf 72 ${height - 92} Td ${lines.map((line) => `(${line.replace(/[()\\]/g, '\\$&')}) Tj 0 -24 Td`).join(' ')} ET`
    const face = font === undefined ? '3 0 R' : `<< /Type /Font /Subtype /Type1 /BaseFont /${font} >>`
    objects[at] =
      `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${width} ${height}]${turned === undefined ? '' : ` /Rotate ${turned}`} /Resources << /Font << /F1 ${face} >> >> /Contents ${at + 1} 0 R${link === undefined && script === undefined ? '' : ` /Annots [${at + 2} 0 R]`} >>`
    const held = lock === undefined ? drawn : lock.of(at + 1, drawn).toString('latin1')
    objects[at + 1] = `<< /Length ${held.length} >>\nstream\n${held}\nendstream`
    const goes =
      typeof link === 'number'
        ? `/Dest [${pageAt(link - 1)} 0 R /XYZ 0 720 null]`
        : script !== undefined
          ? `/A << /S /JavaScript /JS ${wordsIn(at + 2, script)} >>`
          : link?.startsWith('#') === true
            ? `/Dest /${link.slice(1)}`
            : `/A << /S /URI /URI ${wordsIn(at + 2, link ?? 'https://example.com/')} >>`
    objects[at + 2] = `<< /Type /Annot /Subtype /Link /Rect [72 ${height - 98} 300 ${height - 74}] /Border [0 0 0] ${goes} >>`
  })
  if (lock !== undefined) objects.push(lock.said)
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
    .join(
      '',
    )}trailer\n<< /Size ${objects.length} /Root 1 0 R${lock === undefined ? '' : ` /Encrypt ${objects.length - 1} 0 R /ID ${lock.id}`} >>\nstartxref\n${table}\n%%EOF\n`
  return new Uint8Array(lock === undefined ? bytesOf(file) : Buffer.from(file, 'latin1'))
}

/** A notebook: markdown cells as words, code cells with what they printed and the picture they drew. */
export const ipynb = (
  cells: ReadonlyArray<
    | { readonly words: string }
    | { readonly code: string; readonly ran?: number; readonly printed?: string; readonly png?: string; readonly html?: string }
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
              ...(cell.html === undefined ? [] : [{ output_type: 'display_data', metadata: {}, data: { 'text/html': cell.html } }]),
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
