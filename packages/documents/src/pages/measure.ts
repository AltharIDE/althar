import { LAYER_FONT, LINE_HEIGHT, type TextSpan } from './pages'

/** Measures text in the layer's font, at a font size of 1. */
export interface TextMeasure {
  readonly width: (text: string) => number
  readonly ascent: number
  readonly descent: number
}

/** Measures it on a canvas of its own, or undefined where there is none. */
export const layerMeasure = (): TextMeasure | undefined => {
  const context = new OffscreenCanvas(1, 1).getContext('2d')
  if (context === null) return undefined
  // Measured large and scaled down, so rounding stays well under a pixel at any zoom.
  const size = 100
  context.font = `${size}px ${LAYER_FONT}`
  const metrics = context.measureText('Hg')
  return {
    width: (text) => context.measureText(text).width / size,
    ascent: metrics.fontBoundingBoxAscent / size,
    descent: metrics.fontBoundingBoxDescent / size,
  }
}

/** How far the layer's baseline is under its line's top, in ems. */
export const baselineOf = (measure: TextMeasure) => (LINE_HEIGHT + measure.ascent - measure.descent) / 2

/** A run as painted: where its baseline starts, how wide it is and which way it runs, in the page's pixels. */
export interface PaintedRun {
  readonly text: string
  readonly x: number
  readonly baseline: number
  readonly width: number
  readonly size: number
  /** In radians, clockwise about the baseline's start. */
  readonly angle: number
  readonly dir: 'ltr' | 'rtl'
}

/** The layer's span over a painted run. */
export const spanOver = (run: PaintedRun, page: { readonly width: number; readonly height: number }, measure: TextMeasure): TextSpan => {
  const natural = measure.width(run.text)
  const stretch = natural > 0 && run.width > 0 ? run.width / (natural * run.size) : 1
  const above = baselineOf(measure)
  // It turns about its baseline's start, which the layer's own top left is `above` over.
  const turn = run.angle === 0 ? '' : `translateY(${above}em) rotate(${run.angle}rad) translateY(${-above}em) `
  return {
    text: run.text,
    left: run.x / page.width,
    top: (run.baseline - run.size * above) / page.height,
    size: run.size / page.width,
    transform: `${turn}scaleX(${stretch})`,
    dir: run.dir,
  }
}
