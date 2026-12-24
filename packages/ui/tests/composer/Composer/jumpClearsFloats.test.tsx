import { render } from '@testing-library/react'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { Composer } from '../../../src/composer/Composer/Composer'

/*
 * The Latest pill rests above the composer's pill row by one variable: the
 * composer tells its face how tall what floats on its edge is, and the pill's
 * rule reads it. Layout is a browser's, so the real clearance is in the
 * TaskFace stories (browser only); here the two ends are kept joined.
 */
const host = (above?: React.ReactNode) =>
  render(
    <div data-floats-host data-testid="host">
      <Composer value="" onChange={() => {}} onSubmit={() => {}} placeholder="Tell the lead" above={above} />
    </div>,
  )

afterEach(() => vi.restoreAllMocks())

describe('the composer’s field, measured as its words change', () => {
  it('holds its room meanwhile, so the thread over it is no taller for that moment and stays at its end', () => {
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(150)
    const measured: string[] = []
    vi.spyOn(HTMLTextAreaElement.prototype, 'scrollHeight', 'get').mockImplementation(function read(this: HTMLTextAreaElement) {
      if (this.style.height === 'auto') measured.push(this.parentElement!.style.minHeight)
      return 140
    })
    const { container, rerender } = render(
      <Composer value="> Quoted" onChange={() => {}} onSubmit={() => {}} placeholder="Tell the lead" />,
    )
    rerender(<Composer value="> Quoted, and more" onChange={() => {}} onSubmit={() => {}} placeholder="Tell the lead" />)
    expect(measured.length).toBeGreaterThan(1)
    expect(new Set(measured)).toEqual(new Set(['150px']))
    const field = container.querySelector('textarea')!
    expect(field.style.height).toBe('140px')
    expect(field.parentElement!.style.minHeight).toBe('')
  })
})

describe('the Latest pill and the composer’s pill row', () => {
  it('publishes the height of what floats on the edge, and withdraws it with the row', () => {
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(26)
    const { getByTestId, rerender } = host(<button>PR #317</button>)
    expect(getByTestId('host').style.getPropertyValue('--composer-floats')).toBe('26px')
    rerender(
      <div data-floats-host data-testid="host">
        <Composer value="" onChange={() => {}} onSubmit={() => {}} placeholder="Tell the lead" />
      </div>,
    )
    expect(getByTestId('host').style.getPropertyValue('--composer-floats')).toBe('')
  })

  it('has the pill rest above it, and keep its 12px place when nothing floats', () => {
    const css = readFileSync(resolve(process.cwd(), 'src/thread/TaskFace/TaskFace.module.css'), 'utf8')
    const rule = /\.jump\s*\{[^}]*\}/.exec(css)?.[0] ?? ''
    expect(rule).toMatch(/bottom:\s*calc\(var\(--composer-floats,\s*0px\)\s*\+\s*12px\)/)
  })
})
