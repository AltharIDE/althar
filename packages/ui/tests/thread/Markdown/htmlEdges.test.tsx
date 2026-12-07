import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { drawHtml, tagOf, type HtmlParts } from '../../../src/thread/Markdown/html'

const parts = (dark: boolean): HtmlParts => ({
  dark,
  link: (href, title, children) => (
    <a href={href} title={title}>
      {children}
    </a>
  ),
  image: (src, alt, title, width) => <img src={src} alt={alt} title={title} data-width={width ?? ''} />,
  heading: (depth, children, style) => {
    const Tag = `h${depth}` as 'h1'
    return <Tag style={style}>{children}</Tag>
  },
})

const drawn = (html: string, dark = false) => {
  const node = drawHtml(html, parts(dark))
  return render(<div>{node}</div>)
}

describe('HTML a markdown file is written with', () => {
  it('reads a tag as opening, closing or standing alone, and leaves what is not a tag', () => {
    expect(tagOf('<div>')).toEqual({ name: 'div', kind: 'open' })
    expect(tagOf('  </Div>  ')).toEqual({ name: 'div', kind: 'close' })
    expect(tagOf('<br/>')).toEqual({ name: 'br', kind: 'alone' })
    expect(tagOf('<img src="a.png">')).toEqual({ name: 'img', kind: 'alone' })
    expect(tagOf('<wbr>')).toEqual({ name: 'wbr', kind: 'alone' })
    expect(tagOf('<custom-el>')).toEqual({ name: 'custom-el', kind: 'open' })
    expect(tagOf('not a tag')).toBeNull()
    expect(tagOf('<')).toBeNull()
  })

  it('draws the allow-list, and drops a comment, a script and a picture with nothing to show', () => {
    expect(drawHtml('<!-- note --><script>no</script><picture></picture><img alt="none">', parts(false))).toBeNull()
    expect(drawHtml('', parts(false))).toBeNull()
  })

  it('keeps the shape GitHub keeps: spans, alignment, a dark picture, and words as written in pre', () => {
    const view = drawn(
      [
        '<center>mid</center>',
        '<h2 align="right">Head</h2>',
        '<p align="nope" valign="bottom">  many   spaces </p>',
        '<details open><summary>More</summary></details>',
        '<ol start="4"><li>fourth</li></ol>',
        '<ol start="1"><li>ignored</li></ol>',
        '<abbr title="Integrated development environment">IDE</abbr>',
        '<pre>keep   spaces</pre>',
        '<blink>unwrapped</blink>',
        '<a>no address</a>',
        '<a href="">empty</a>',
        '<table><tr><td colspan="2" rowspan="3" align="justify" valign="middle" width="10em">A</td>',
        '<th colspan="1" rowspan="nope" valign="nope" align="nope" width="wide">B</th>',
        '<td valign="top" width="12">C</td></tr></table>',
      ].join(''),
    )
    expect(screen.getByText('mid').tagName).toBe('DIV')
    expect(screen.getByText('mid').style.textAlign).toBe('center')
    expect(screen.getByRole('heading', { name: 'Head' }).style.textAlign).toBe('right')
    expect(screen.getByText('many spaces').style.verticalAlign).toBe('bottom')
    expect(screen.getByText('More').closest('details')).toHaveProperty('open', true)
    expect(screen.getAllByRole('list')[0]).toHaveProperty('start', 4)
    expect(screen.getByTitle('Integrated development environment').textContent).toBe('IDE')
    expect(screen.getByText('keep   spaces', { collapseWhitespace: false, trim: false }).tagName).toBe('PRE')
    // A tag the allow-list doesn't know is dropped, and its words stay as words.
    expect(view.container.textContent).toContain('unwrapped')
    expect(view.container.querySelector('blink')).toBeNull()
    const cell = screen.getByRole('cell', { name: 'A' })
    expect(cell).toHaveProperty('colSpan', 2)
    expect(cell).toHaveProperty('rowSpan', 3)
    expect(cell.style.textAlign).toBe('justify')
    expect(cell.style.verticalAlign).toBe('middle')
    expect(cell.style.width).toBe('10em')
    expect(screen.getByRole('columnheader', { name: 'B' }).style.width).toBe('')
    expect(screen.getByRole('cell', { name: 'C' }).style.width).toBe('12px')
  })

  it('uses a picture’s dark source when the window is dark, and its own otherwise', () => {
    const html =
      '<picture><source media="(prefers-color-scheme: light)" srcset="skip.png" /><source media="(prefers-color-scheme: dark)" srcset="night.png 2x, other.png" /><img src="day.png" alt="Banner" title="mark" width="2.5" /></picture>'
    drawn(html, true)
    expect(screen.getByRole('img', { name: 'Banner' }).getAttribute('src')).toBe('night.png')
    expect(screen.getByRole('img', { name: 'Banner' }).getAttribute('data-width')).toBe('2.5px')
    drawn(html, false)
    expect(screen.getAllByRole('img', { name: 'Banner' })[1]?.getAttribute('src')).toBe('day.png')
    drawn(
      '<picture><source media="(prefers-color-scheme: dark)" srcset="  " /><img src="day.png" alt="Plain" width="bogus" /></picture>',
      true,
    )
    expect(screen.getByRole('img', { name: 'Plain' }).getAttribute('src')).toBe('day.png')
    expect(screen.getByRole('img', { name: 'Plain' }).getAttribute('data-width')).toBe('')
  })
})
