import { DocumentError } from '../worker/failure'

/*
 * A Jupyter notebook as it was saved: its cells and the outputs kept in it. Nothing in it runs. An output is kept in
 * several forms at once, and the one read is the richest that shows without running anything.
 */

export type NotebookOutput =
  /** What a cell printed, or a result as words. */
  | { readonly kind: 'text'; readonly text: string; readonly stream: 'stdout' | 'stderr' | 'result' }
  /** A picture, as a data address. */
  | { readonly kind: 'picture'; readonly url: string; readonly alt: string }
  /** HTML, as a table of a data frame is: cleaned before it is shown. */
  | { readonly kind: 'html'; readonly html: string }
  | { readonly kind: 'markdown'; readonly text: string }
  | { readonly kind: 'error'; readonly name: string; readonly message: string; readonly trace: string }

export type NotebookCell =
  | { readonly kind: 'markdown'; readonly text: string }
  | { readonly kind: 'raw'; readonly text: string }
  | {
      readonly kind: 'code'
      readonly text: string
      /** The number it was last run as, or null where it wasn't. */
      readonly count: number | null
      readonly outputs: ReadonlyArray<NotebookOutput>
    }

export interface Notebook {
  /** What its code is written in, as a name a highlighter knows. */
  readonly language: string
  readonly cells: ReadonlyArray<NotebookCell>
}

type Json = Readonly<Record<string, unknown>>

const isJson = (value: unknown): value is Json => typeof value === 'object' && value !== null && !Array.isArray(value)
const record = (value: unknown): Json => (isJson(value) ? value : {})
const list = (value: unknown): ReadonlyArray<unknown> => (Array.isArray(value) ? value : [])
/** A text it keeps as one, or as its lines. */
const words = (value: unknown): string =>
  typeof value === 'string'
    ? value
    : list(value)
        .filter((line) => typeof line === 'string')
        .join('')

/** A terminal's colours and moves, which a text in a page has no use for. */
// oxlint-disable-next-line no-control-regex -- it is the control characters that are taken out
const ANSI = /\u001B(?:\[[0-?]*[ -/]*[@-~]|\][^\u0007\u001B]*(?:\u0007|\u001B\\)|[@-Z\\-_])/g

/** Text as a terminal would leave it: a line written over again, as a progress bar's, is its last. */
export const plain = (text: string): string =>
  text
    .replace(ANSI, '')
    .replace(/\r\n/g, '\n')
    .split('\n')
    .map((line) => line.replace(/\r+$/, '').split('\r').at(-1) ?? '')
    .join('\n')

const PICTURES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'] as const

/** A script or a style, to its own closing tag, as the other's in it is only its text, or to the end where it has none. */
const UNSAID = /<script\b[\s\S]*?(?:<\/script\b[^>]*>|$)|<style\b[\s\S]*?(?:<\/style\b[^>]*>|$)/i

/** Whether HTML says anything outside its tags, its scripts and its styles. It is only asked: what shows is cleaned as it is drawn. */
const says = (html: string): boolean => html.split(UNSAID).some((part) => /(?:^|>)[^<]*[^<\s]/.test(part))

/** The richest form a result was kept in that shows without running anything. */
const resultOf = (data: Json): NotebookOutput | null => {
  const alt = words(data['text/plain'])
  for (const type of PICTURES) {
    const body = words(data[type]).replace(/\s+/g, '')
    if (body !== '') return { kind: 'picture', url: `data:${type};base64,${body}`, alt }
  }
  const svg = words(data['image/svg+xml'])
  if (svg !== '') return { kind: 'picture', url: `data:image/svg+xml,${encodeURIComponent(svg)}`, alt }
  const html = words(data['text/html'])
  // A chart that is only a script has nothing to show without running it: its words stand for it.
  if (says(html)) return { kind: 'html', html }
  const markdown = words(data['text/markdown'])
  if (markdown !== '') return { kind: 'markdown', text: markdown }
  const latex = words(data['text/latex'])
  if (latex !== '') return { kind: 'markdown', text: latex }
  if (alt !== '') return { kind: 'text', text: plain(alt), stream: 'result' }
  return data['application/json'] === undefined
    ? null
    : { kind: 'text', text: JSON.stringify(data['application/json'], null, 2), stream: 'result' }
}

/** The names format 3 keeps an output's forms under, beside the types format 4 names them by. */
const OLDER: Record<string, string> = {
  png: 'image/png',
  jpeg: 'image/jpeg',
  svg: 'image/svg+xml',
  html: 'text/html',
  text: 'text/plain',
  latex: 'text/latex',
  json: 'application/json',
}

const outputOf = (value: unknown): NotebookOutput | null => {
  const output = record(value)
  switch (output['output_type']) {
    case 'stream':
      return {
        kind: 'text',
        text: plain(words(output['text'])),
        stream: (output['name'] ?? output['stream']) === 'stderr' ? 'stderr' : 'stdout',
      }
    case 'error':
    case 'pyerr': {
      const trace = plain(list(output['traceback']).map(words).join('\n'))
      return { kind: 'error', name: words(output['ename']), message: plain(words(output['evalue'])), trace }
    }
    case 'display_data':
    case 'execute_result':
    case 'pyout':
      return resultOf(
        isJson(output['data'])
          ? output['data']
          : Object.fromEntries(Object.entries(output).flatMap(([key, body]) => (OLDER[key] === undefined ? [] : [[OLDER[key], body]]))),
      )
    default:
      return null
  }
}

/** Text a kernel sent in pieces is one text, as it was printed. */
const joined = (outputs: ReadonlyArray<NotebookOutput>): ReadonlyArray<NotebookOutput> =>
  outputs.reduce<Array<NotebookOutput>>((kept, output) => {
    const last = kept.at(-1)
    if (output.kind === 'text' && last?.kind === 'text' && output.stream !== 'result' && last.stream === output.stream) {
      kept[kept.length - 1] = { ...last, text: last.text + output.text }
    } else if (output.kind !== 'text' || output.text !== '') kept.push(output)
    return kept
  }, [])

/** A picture pasted into a cell of words is kept beside them, and named in them by `attachment:`. */
const attached = (text: string, attachments: unknown): string =>
  Object.entries(record(attachments)).reduce((said, [name, forms]) => {
    const [type, body] = Object.entries(record(forms)).find(([key]) => (PICTURES as ReadonlyArray<string>).includes(key)) ?? []
    return type === undefined ? said : said.replaceAll(`attachment:${name}`, `data:${type};base64,${words(body).replace(/\s+/g, '')}`)
  }, text)

const cellOf = (value: unknown): NotebookCell | null => {
  const cell = record(value)
  const text = words(cell['source'] ?? cell['input'])
  switch (cell['cell_type']) {
    case 'markdown':
      return { kind: 'markdown', text: attached(text, cell['attachments']) }
    case 'heading':
      return { kind: 'markdown', text: `${'#'.repeat(Math.min(6, Math.max(1, Number(cell['level']) || 1)))} ${text}` }
    case 'code': {
      const count = cell['execution_count'] ?? cell['prompt_number']
      return {
        kind: 'code',
        text,
        count: typeof count === 'number' ? count : null,
        outputs: joined(list(cell['outputs']).flatMap((output) => outputOf(output) ?? [])),
      }
    }
    case 'raw':
      return { kind: 'raw', text }
    default:
      return null
  }
}

export const readNotebook = (text: string): Notebook => {
  let parsed: unknown
  try {
    parsed = JSON.parse(text)
  } catch {
    throw new DocumentError('damaged')
  }
  const notebook = record(parsed)
  // Format 3 keeps its cells in a worksheet.
  const cells = notebook['cells'] ?? record(list(notebook['worksheets'])[0])['cells']
  if (!Array.isArray(cells)) throw new DocumentError('damaged')
  const metadata = record(notebook['metadata'])
  const language = record(metadata['language_info'])['name'] ?? record(metadata['kernelspec'])['language']
  return {
    language: typeof language === 'string' ? language.toLowerCase() : 'python',
    cells: cells.flatMap((cell) => cellOf(cell) ?? []),
  }
}
