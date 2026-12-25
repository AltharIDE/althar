import { defineRule } from 'vite-plus/lint/plugins'

/*
 * Nothing Althar shows on every system says it as a Mac does (DESIGN.md: no Mac-only words, no ⌘-only hints). This
 * fails on a string, a template or JSX's text that names a Mac or something only a Mac has (Finder, the Dock, the menu
 * bar, System Settings, the keychain, Spotlight), or draws a Mac's key (⌘ ⌥ ⇧ ⌃ ↵ ⏎ ⌫ ⎋). This computer's name and its
 * places come from `device` (@althar/ui's foundations/device.ts, `thisDevice` in the runtime), its keys from `keys`,
 * `chord` and `modKey` (foundations/keys.ts).
 *
 * What only a Mac reads is let go where the code says so: under a property named `mac` or `darwin`, or where a test of
 * `darwin` or `isMac` leads to it. So is a platform's name on its own (macOS). Anything else says why on its line, with
 * `oxlint-disable-next-line althar/mac-only -- why`.
 */

const MAC = [
  /\bMac(s|Book|Books)?\b/,
  /\bmacOS\b/,
  /\bFinder\b/,
  /\bDock\b/,
  /\bmenu bar\b/i,
  /\bSystem (Settings|Preferences)\b/,
  /\bkeychain\b/i,
  /\bSpotlight\b/,
  /[⌘⌥⇧⌃↵⏎⌫⎋]/u,
]

/** A platform's name on its own, as a list of systems says it. */
const PLATFORM = /^(macOS|Mac OS X)$/

/** One word that is code's own, never shown: a path, a switch or a span's name (`Finder.app`, `use-mock-keychain`, `keychain`). */
const NAME = /^(?=\S+$)(?:.*[./_-].*|[a-z]\w*)$/

const macIn = (value) => {
  const said = value.trim()
  if (PLATFORM.test(said)) return undefined
  // macOS beside Windows or Linux is a list of systems, not this computer.
  const listed = /\b(Windows|Linux)\b/.test(said)
  for (const pattern of MAC) {
    const found = pattern.exec(said)
    if (found === null || (found[0] === 'macOS' && listed)) continue
    // A key's glyph is shown wherever it stands.
    if (NAME.test(said) && /^\w/.test(found[0])) continue
    return found[0]
  }
  return undefined
}

/** A comment that turns a rule off: oxlint honours ESLint's spelling too. */
const DISABLES = /^(oxlint|eslint)-disable/

const isDarwin = (node) => node?.type === 'Literal' && node.value === 'darwin'

/** Whether a condition holding means the system is a Mac. */
const meansMac = (test) => {
  if (test === null || test === undefined) return false
  if (test.type === 'Identifier') return test.name === 'isMac'
  if (test.type === 'BinaryExpression') return test.operator === '===' && (isDarwin(test.left) || isDarwin(test.right))
  if (test.type === 'LogicalExpression' && test.operator === '&&') return meansMac(test.left) || meansMac(test.right)
  return false
}

/** Whether a condition failing means the system is a Mac. */
const meansNotMac = (test) => {
  if (test?.type === 'UnaryExpression' && test.operator === '!') return meansMac(test.argument)
  return test?.type === 'BinaryExpression' && test.operator === '!==' && (isDarwin(test.left) || isDarwin(test.right))
}

const keyName = (property) => (property.key.type === 'Identifier' ? property.key.name : property.key.value)

/** Whether only a Mac reads it: under a `mac` or `darwin` name, or past a test that the system is a Mac. */
const onlyOnAMac = (node) => {
  for (let child = node, parent = node.parent; parent !== null && parent !== undefined; child = parent, parent = parent.parent) {
    if (parent.type === 'Property' && parent.value === child && ['mac', 'darwin'].includes(keyName(parent))) return true
    if (parent.type === 'ConditionalExpression' || parent.type === 'IfStatement') {
      if (parent.consequent === child && meansMac(parent.test)) return true
      if (parent.alternate === child && meansNotMac(parent.test)) return true
    }
    if (parent.type === 'LogicalExpression' && parent.operator === '&&' && parent.right === child && meansMac(parent.left)) return true
  }
  return false
}

/** Where a string is code's own, never shown: a module's address, a type. */
const isCode = (node) =>
  ['ImportDeclaration', 'ExportAllDeclaration', 'ExportNamedDeclaration', 'ImportExpression', 'TSLiteralType'].includes(node.parent?.type)

export const macOnly = defineRule({
  meta: {
    type: 'problem',
    messages: {
      mac: '“{{found}}” is a Mac’s, and this is read on Linux and Windows too. Name this computer and its places through `device` or `thisDevice`, its keys through `keys`, `chord` or `modKey`; where only a Mac reads it, say why with `oxlint-disable-next-line althar/mac-only -- why`.',
      why: 'An exception to althar/mac-only says why, after `--`, on its line.',
    },
  },
  create(context) {
    const check = (node, value) => {
      const found = macIn(value)
      if (found === undefined || isCode(node) || onlyOnAMac(node)) return
      context.report({ node, messageId: 'mac', data: { found } })
    }
    return {
      Program() {
        for (const comment of context.sourceCode.getAllComments()) {
          const directive = comment.value.trim()
          if (DISABLES.test(directive) && directive.includes('althar/mac-only') && !/\s--\s+\S/.test(directive))
            context.report({ loc: comment.loc, messageId: 'why' })
        }
      },
      Literal(node) {
        if (typeof node.value === 'string') check(node, node.value)
      },
      TemplateLiteral(node) {
        check(node, node.quasis.map((part) => part.value.cooked ?? part.value.raw).join(' '))
      },
      JSXText(node) {
        check(node, node.value)
      },
    }
  },
})
