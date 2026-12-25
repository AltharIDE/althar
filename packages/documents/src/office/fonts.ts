// Adapted from T3 Code and opencode (MIT): credits/t3code.txt, credits/opencode.txt.
import type { BundledFontProvider } from '@betteroffice/docx/layout'
import {
  configureFontCdn,
  loadBundledFontBytes,
  resolveBundledFamilyFace,
  resolveLastResortFace,
  resolveMetricCompatFace,
  resolveScriptFallbackFace,
  type BundledFontFace,
} from '@betteroffice/fonts'

import { cjkMetrics } from './cjkMetrics'

// Every face loads from the app's own files, so no font request leaves the machine. The Chinese, Japanese and Korean
// ones, 27 MB, aren't among them: such text is laid out by its widths alone and painted with the system's (cjkMetrics).
configureFontCdn({ baseUrl: false })

export const isCjk = (face: BundledFontFace | undefined): boolean => face?.script?.startsWith('cjk-') === true

/** A family's own face, where the app has one: a Chinese, Japanese or Korean family's Latin letters fall to the last resort. */
const held = (face: BundledFontFace | undefined) => (isCjk(face) ? undefined : face)

/** The faces Word substitutes for a document's fonts: metric-compatible ones first, then Word's own fallbacks. */
export function wordFonts(): BundledFontProvider {
  const loader = (face: BundledFontFace | undefined) => (face ? () => loadFace(face) : undefined)

  return {
    resolve: (family, bold, italic) => loader(held(resolveMetricCompatFace(family, bold, italic))),
    resolveFamily: (family, bold, italic) => loader(held(resolveBundledFamilyFace(family, bold, italic))),
    resolveScriptFallback: (script, bold, italic) => loader(resolveScriptFallbackFace(script, bold, italic)),
    resolveLastResort: (family, bold, italic) => () => loadFace(resolveLastResortFace(family, bold, italic, 'word')),
  }
}

/** The face PowerPoint draws a family with: its metric-compatible or bundled face, else PowerPoint's substitute. */
export function presentationFace(family: string, bold: boolean, italic: boolean): BundledFontFace {
  return (
    held(resolveMetricCompatFace(family, bold, italic)) ??
    held(resolveBundledFamilyFace(family, bold, italic)) ??
    resolveLastResortFace(family, bold, italic, 'powerpoint')
  )
}

/** The face Excel's cells draw a family with when it is missing: its metric-compatible or bundled face, if any. */
export function sheetFace(family: string, bold: boolean, italic: boolean) {
  return held(
    resolveMetricCompatFace(family, bold, italic) ??
      resolveBundledFamilyFace(family, bold, italic) ??
      resolveBundledFamilyFace(family, bold, false) ??
      resolveBundledFamilyFace(family, false, false),
  )
}

/**
 * A bundled face's bytes. The font package caches them per worker, so a face loads once per open file; the browser's
 * caches, which every worker shares, serve the files to the next.
 */
export function loadFace(face: BundledFontFace): Promise<ArrayBuffer> {
  return isCjk(face) ? Promise.resolve(cjkMetrics()) : loadBundledFontBytes(face)
}
