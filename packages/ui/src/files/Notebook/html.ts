import DOMPurify from 'dompurify'

/*
 * An output saved as HTML, with nothing in it that runs, fetches, or reaches past its own cell: no script, frame, form
 * or style of its own, and no picture but one it carries. What is left is its table, its words and their emphasis,
 * drawn in the viewer's own style.
 */
const TAGS = [
  'table',
  'thead',
  'tbody',
  'tfoot',
  'tr',
  'th',
  'td',
  'caption',
  'p',
  'div',
  'span',
  'br',
  'hr',
  'b',
  'i',
  'u',
  's',
  'em',
  'strong',
  'code',
  'pre',
  'sub',
  'sup',
  'small',
  'ul',
  'ol',
  'li',
  'dl',
  'dt',
  'dd',
  'h1',
  'h2',
  'h3',
  'h4',
  'h5',
  'h6',
  'img',
  'details',
  'summary',
  'blockquote',
  'a',
]

const purify = DOMPurify(window)
purify.addHook('afterSanitizeAttributes', (node) => {
  const src = node.getAttribute('src')
  if (src !== null && !/^data:image\//i.test(src.trim())) node.removeAttribute('src')
  const href = node.getAttribute('href')
  if (href !== null && !/^https?:/i.test(href.trim())) node.removeAttribute('href')
})

export const cleanOutput = (html: string): string =>
  purify.sanitize(html, {
    ALLOWED_TAGS: TAGS,
    ALLOWED_ATTR: ['colspan', 'rowspan', 'src', 'alt', 'href', 'title', 'open', 'dir'],
    ALLOW_DATA_ATTR: false,
  })
