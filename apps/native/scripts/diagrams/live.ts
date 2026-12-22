/*
 * What the web helper's page that draws the app's diagrams runs (crates/web/src/diagrams.rs), once as it opens: an empty
 * page, given the kit's own faces, that reaches nothing. Each diagram is then one call, in the colours the window says.
 */

import { type DiagramColours, drawDiagram } from '../../../../packages/ui/src/thread/Markdown/drawDiagram'
import { type NativeDiagram, split } from './split'

/** The family the kit's faces go by here. */
const FAMILY = 'Inter Variable'

interface Face {
  readonly weight: number
  /** A TrueType file, in base64. */
  readonly file: string
}

const bytes = (base64: string) => Uint8Array.from(atob(base64), (char) => char.charCodeAt(0))

/** Has the page draw words in the kit's faces, and fetch nothing whatever a drawing asks for. */
const prepare = async (faces: readonly Face[]) => {
  const policy = document.createElement('meta')
  policy.httpEquiv = 'Content-Security-Policy'
  policy.content = "default-src 'none'; style-src 'unsafe-inline'"
  document.head.append(policy)
  for (const { weight, file } of faces) {
    const face = new FontFace(FAMILY, bytes(file), { weight: String(weight) })
    document.fonts.add(await face.load())
  }
  document.documentElement.style.fontFamily = `'${FAMILY}', sans-serif`
}

/** The diagram `source` says in these colours, or mermaid's error where it isn't one. */
const draw = async (source: string, colours: Omit<DiagramColours, 'font'>): Promise<NativeDiagram | { error: string }> => {
  try {
    return split(await drawDiagram(source, { ...colours, font: `'${FAMILY}', sans-serif` }))
  } catch (error) {
    return { error: (error instanceof Error ? error.message : String(error)).trim() }
  }
}

/** The drawing itself, whole, as a diagram downloads: its words in the page's own markup, as the window's panel has them. */
const whole = async (source: string, colours: Omit<DiagramColours, 'font'>): Promise<{ svg: string } | { error: string }> => {
  try {
    const { svg } = await drawDiagram(source, { ...colours, font: `'${FAMILY}', sans-serif` })
    // Read as the panel reads it, and written as XML, which a file of its own has to be.
    const held = document.createElement('template')
    held.innerHTML = svg
    const drawn = held.content.querySelector('svg')
    if (drawn === null) throw new Error('Nothing was drawn.')
    return { svg: new XMLSerializer().serializeToString(drawn) }
  } catch (error) {
    return { error: (error instanceof Error ? error.message : String(error)).trim() }
  }
}

Object.assign(window, { altharDiagrams: { prepare, draw, whole } })
