import { describe, expect, it } from 'vitest'

import { clean } from '../../../src/thread/Markdown/drawDiagram'

const svg = (inner: string, viewBox?: string) =>
  `<svg xmlns="http://www.w3.org/2000/svg"${viewBox === undefined ? '' : ` viewBox="${viewBox}"`}>${inner}</svg>`

describe('a diagram kept to what it drew', () => {
  it('sizes it from its view box, and drops anything that would fetch', () => {
    const drawn = clean(
      svg(
        '<rect marker-end="url(#here)" href="https://evil.example/x"/><style>@import "http://evil.example/a.css"; .a { background: url(http://evil.example/b.png); image-set(url(http://evil.example/c.png) 1x); content: "\\\\"; }</style>',
        '0 0 10.2 20.8',
      ),
    )
    expect(drawn.width).toBe(11)
    expect(drawn.height).toBe(21)
    expect(drawn.svg).toContain('url(#here)')
    expect(drawn.svg).not.toContain('evil.example')
    expect(drawn.svg).not.toContain('@import')

    const plain = clean(svg('<rect width="1" height="1"/>'))
    expect(plain).toMatchObject({ width: 320, height: 160 })
    expect(clean(svg('<rect/>', '0,0,4,5'))).toMatchObject({ width: 4, height: 5 })
    expect(clean(svg('<rect/>', '0 0'))).toMatchObject({ width: 320, height: 160 })
  })

  it('says so where the drawing is not a diagram', () => {
    expect(() => clean('<div></div>')).toThrow('Mermaid drew nothing')
    expect(() => clean('')).toThrow('Mermaid drew nothing')
  })
})
