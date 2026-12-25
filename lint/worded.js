import { defineRule } from 'vite-plus/lint/plugins'

/*
 * Every word the desktop app and the kit show comes from the locale files (packages/words), so a language is added in
 * one place and a screen is never half translated. This fails on words written where they are shown: JSX's text and the
 * strings among its children, what a visible attribute says (title, placeholder, aria-label and the like), those same
 * names on an object (a menu item's label, a notification's body), and a `text` or `words` object written out with
 * words of its own. Words are `words.<group>.<area>…` from @althar/words. A product's own name (GitHub, Claude Code) is
 * no word, and is let go; a line that must write one out says why with `oxlint-disable-next-line althar/worded`.
 */

/** The attributes and props whose value a person reads or hears. */
const SHOWN = new Set([
  'alt',
  'aria-description',
  'aria-label',
  'aria-placeholder',
  'aria-roledescription',
  'aria-valuetext',
  'caption',
  'description',
  'heading',
  'hint',
  'kicker',
  'label',
  'note',
  'placeholder',
  'title',
  'tooltip',
])

/** The same names on an object, and those a notification, a dialog or a menu says. */
const SHOWN_KEYS = new Set([...SHOWN].filter((name) => !name.startsWith('aria-')).concat('body', 'buttonLabel', 'message', 'detail'))

/** Names a product goes by, the same in every language. */
const NAMES = new Set(
  [
    'Althar',
    'Claude',
    'Claude Code',
    'Codex',
    'Copilot',
    'OpenCode',
    'GitHub',
    'GitHub Enterprise',
    'GitHub Enterprise Server',
    'GitLab',
    'Bitbucket',
    'Bitbucket Cloud',
    'Linear',
    'Jira',
    'Trello',
    'Asana',
    'Azure DevOps',
    'macOS',
    'Windows',
    'Linux',
    'Markdown',
    'JSON',
  ].map((name) => name.toLowerCase()),
)

/** An object that holds words by its name: `text`, `stuckText`, `WORDS`, `copy`. */
const WORDS_OBJECT = /^(?:[a-z]\w*(?:Text|Words|Copy)|text|words|copy|TEXT|WORDS|COPY|\w+_(?:TEXT|WORDS|COPY))$/

/** Sides a tooltip or a popover opens to, which share their prop's name with what it says. */
const SIDES = new Set(['above', 'below', 'top', 'bottom', 'left', 'right', 'start', 'end'])

/** Two letters in a row make a word; a name of a product alone doesn't. */
const isWords = (value) => /\p{L}{2}/u.test(value) && !NAMES.has(value.trim().toLowerCase())

/** What reads as something to say, not a key: a space in it, or a capital to start it. */
const reads = (value) => isWords(value) && (/\p{L}[\s’]+\p{L}/u.test(value) || /^\p{Lu}\p{Ll}/u.test(value.trim()) || value.includes('…'))

/** The strings an expression can come to, through a condition, a fallback, a join and `as`. */
const stringsOf = (node, found = []) => {
  if (node === null || node === undefined) return found
  if (node.type === 'Literal') {
    if (typeof node.value === 'string') found.push({ node, value: node.value })
  } else if (node.type === 'TemplateLiteral') {
    found.push({ node, value: node.quasis.map((part) => part.value.cooked ?? part.value.raw).join(' ') })
    for (const part of node.expressions) stringsOf(part, found)
  } else if (node.type === 'ConditionalExpression') {
    stringsOf(node.consequent, found)
    stringsOf(node.alternate, found)
  } else if (node.type === 'LogicalExpression') {
    if (node.operator !== '&&') stringsOf(node.left, found)
    stringsOf(node.right, found)
  } else if (node.type === 'BinaryExpression' && node.operator === '+') {
    stringsOf(node.left, found)
    stringsOf(node.right, found)
  } else if (node.type === 'TSAsExpression' || node.type === 'TSSatisfiesExpression') stringsOf(node.expression, found)
  return found
}

const keyOf = (node) => (node.computed ? undefined : node.key.type === 'Identifier' ? node.key.name : node.key.value)

export const worded = defineRule({
  meta: {
    type: 'problem',
    messages: {
      word: '“{{value}}” is written here. Every word Althar shows is read from the locale files: add it to packages/words/src/en and read it from `words` (packages/words/README.md).',
    },
  },
  create(context) {
    const said = new Set()
    const report = (node, value) => {
      if (said.has(node.start ?? node.range?.[0])) return
      said.add(node.start ?? node.range?.[0])
      context.report({ node, messageId: 'word', data: { value: value.trim().replace(/\s+/g, ' ').slice(0, 60) } })
    }
    const check = (expression, test) => {
      for (const { node, value } of stringsOf(expression)) if (test(value)) report(node, value)
    }
    return {
      JSXText(node) {
        if (isWords(node.value)) report(node, node.value)
      },
      JSXExpressionContainer(node) {
        if (node.parent.type === 'JSXElement' || node.parent.type === 'JSXFragment') check(node.expression, isWords)
      },
      JSXAttribute(node) {
        const name = node.name.type === 'JSXIdentifier' ? node.name.name : undefined
        if (name === undefined || !SHOWN.has(name) || node.value === null) return
        check(
          node.value.type === 'JSXExpressionContainer' ? node.value.expression : node.value,
          (value) => isWords(value) && !SIDES.has(value),
        )
      },
      Property(node) {
        if (node.parent.type === 'ObjectExpression' && SHOWN_KEYS.has(keyOf(node))) check(node.value, reads)
      },
      VariableDeclarator(node) {
        if (node.id.type !== 'Identifier' || !WORDS_OBJECT.test(node.id.name)) return
        let init = node.init
        while (init?.type === 'TSAsExpression' || init?.type === 'TSSatisfiesExpression') init = init.expression
        if (init?.type !== 'ObjectExpression') return
        const look = (object) => {
          for (const property of object.properties) {
            if (property.type !== 'Property') continue
            const value = property.value
            if (value.type === 'ObjectExpression') look(value)
            else if (value.type === 'ArrowFunctionExpression' && value.body.type !== 'BlockStatement') check(value.body, isWords)
            else check(value, reads)
          }
        }
        look(init)
      },
    }
  },
})
