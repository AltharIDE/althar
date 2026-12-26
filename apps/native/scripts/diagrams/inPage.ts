/*
 * What the page that draws the gallery's diagrams runs (../diagrams.ts), in the Storybook, for its fonts and tokens.
 */

import { diagram } from '../../../../packages/ui/src/thread/Markdown/drawing'
import { type NativeDiagram, split } from './split'

export type { NativeDiagram } from './split'

/** The diagram `source` says, in the page's theme; it fails with mermaid's error where the source isn't one. */
export const drawNative = async (source: string, theme: 'light' | 'dark'): Promise<NativeDiagram> => split(await diagram(source, theme))

Object.assign(window, { drawNative })
