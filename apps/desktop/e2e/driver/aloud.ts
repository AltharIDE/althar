import type { Page } from '@playwright/test'

/*
 * What a screen reader is given of a window, in the order it reads it, a line each: Chromium's own accessibility tree of
 * Electron's page, and the tree GPUI hands the system of the native app's (`aloud`, apps/native/crates/app/src/hooks).
 * Both are put in the same words, so one list holds them both: what is a box and says nothing is left out, what a
 * control's name says already isn't said again, and words side by side are one line.
 */

interface Said {
  readonly depth: number
  readonly role: string
  readonly name: string
  readonly value: string
  readonly states: ReadonlyArray<string>
  /** What is said besides, which only a whole reading has ([Reading]). */
  readonly more?: ReadonlyArray<string>
}

/** Boxes, and what only says how words are set: nothing of them is read. */
const BOXES = new Set([
  'generic',
  'none',
  'paragraph',
  'LabelText',
  'RootWebArea',
  'time',
  'code',
  'mark',
  'strong',
  'emphasis',
  'Abbr',
  'InlineTextBox',
  'ListMarker',
  'LineBreak',
  'ruby',
  'subscript',
  'superscript',
  'blockquote',
  'caption',
  'Legend',
  'GenericContainer',
  'Unknown',
  'Window',
  'Paragraph',
  'Pane',
  'ScrollView',
  'Code',
  'Figcaption',
  'IgnoredRole',
])
/** What each app calls one thing. */
const ROLES: Readonly<Record<string, string>> = {
  StaticText: 'text',
  Label: 'text',
  GenericContainer: 'generic',
  TextRun: 'box',
  DefaultButton: 'button',
  DisclosureTriangle: 'button',
  RadioButton: 'radio',
  CheckBox: 'checkbox',
  ListBox: 'listbox',
  ListBoxOption: 'option',
  ListItem: 'listitem',
  MenuItemCheckBox: 'menuitemcheckbox',
  MenuItemRadio: 'menuitemradio',
  TextInput: 'textbox',
  Splitter: 'separator',
  MultilineTextInput: 'textbox',
  SearchInput: 'searchbox',
  EditableComboBox: 'combobox',
  ContentInfo: 'contentinfo',
  ProgressIndicator: 'progressbar',
  SpinButton: 'spinbutton',
  Image: 'image',
  img: 'image',
  RadioGroup: 'radiogroup',
  SectionHeader: 'section',
  SectionFooter: 'section',
  sectionheader: 'section',
  sectionfooter: 'section',
  Header: 'section',
  Footer: 'section',
  header: 'section',
  footer: 'section',
  Group: 'group',
  Banner: 'banner',
}
/** Named by what they hold, or read by their value: the words in them that they say themselves aren't read again. */
const SAYS_ITS_WORDS = new Set([
  'button',
  'link',
  'heading',
  'radio',
  'checkbox',
  'switch',
  'tab',
  'option',
  'menuitem',
  'menuitemcheckbox',
  'menuitemradio',
  'treeitem',
  'tooltip',
  'image',
  'textbox',
  'searchbox',
  'combobox',
  'slider',
  'spinbutton',
])
/** Read by their value, which is said with them. */
const FIELDS = new Set(['textbox', 'searchbox', 'combobox', 'slider', 'spinbutton'])
/** Said only where they have a name: one without is a box. */
const ONLY_NAMED = new Set(['section', 'group', 'region', 'form', 'banner', 'contentinfo', 'main', 'navigation', 'complementary'])

/**
 * What differs from one run to the next, put as one word. (Names are said in small letters: Chromium gives those CSS draws
 * in capitals so.)
 */
const settled = (words: string) =>
  words
    .replaceAll(/\s+/g, ' ')
    .replaceAll(/\/[^\s'"“”]*?althar-e2e-\w+/g, 'HOME')
    .replaceAll(/\balthar-e2e-(?:\w+-)?\w{6}\b/g, 'HOME')
    .replaceAll(/\b(?:Clay|Ochre|Sand|Olive|Moss|Teal|Slate|Indigo|Plum|Rose|Brick|Umber)(?:, kestrel’s)?(?!\w)/g, 'COLOUR')
    .replaceAll(/\b(?:just now|\d+[smhd] ago)\b/g, 'WHEN')
    .replaceAll(/\bsince [A-Z][a-z]{2}\b/g, 'since MONTH')
    .replaceAll(/\d+(?:[.,:]\d+)*/g, '0')
    // A computer's swap is said only where it has some, which is the machine's the spec runs on and neither app's.
    .replaceAll(/ swap 0 [mg]b of 0 [mg]b\b/gi, '')
    .trim()

const plain = (words: string) =>
  words
    .toLowerCase()
    .replaceAll(/[^\p{L}\p{N}]+/gu, ' ')
    .trim()

const lines = (all: ReadonlyArray<Said>, whole: boolean): ReadonlyArray<string> => {
  const out: Array<{ role: string; name: string; states: ReadonlyArray<string> }> = []
  const around: Array<{ depth: number; says: ReadonlySet<string>; field: boolean }> = []
  for (const one of all) {
    while (around.length > 0 && around.at(-1)!.depth >= one.depth) around.pop()
    const role = ROLES[one.role] ?? one.role.toLowerCase()
    const name = settled(one.name)
    if (role === 'text') {
      // By the word: one app has a line in pieces, by what matched in it, where the other has it whole.
      const words = around.some((held) => held.field)
        ? []
        : plain(name)
            .split(' ')
            .filter((word) => word !== '' && !around.some((held) => held.says.has(word)))
      if (words.length === 0) continue
      const last = out.at(-1)
      if (last?.role === 'text') last.name = `${last.name} ${words.join(' ')}`
      else out.push({ role, name: words.join(' '), states: [] })
      continue
    }
    if (role === 'box' || BOXES.has(one.role) || (ONLY_NAMED.has(role) && name === '')) continue
    const field = FIELDS.has(role)
    around.push({ depth: one.depth, says: new Set(SAYS_ITS_WORDS.has(role) ? plain(name).split(' ') : []), field })
    const value = field ? settled(one.value) : ''
    // Which of its colours a project is given is by chance, as is which example Home has.
    const facts = name === 'COLOUR' ? [] : one.states
    const said = name.replace(/^Ask Althar to .*/, 'Ask Althar to EXAMPLE')
    out.push({
      role,
      name: said,
      states: [...(value === '' ? [] : [`value=${JSON.stringify(value)}`]), ...facts, ...(whole ? (one.more ?? []) : [])],
    })
  }
  // The words of a computer's swap, left over where its button's name says none of it (`settled`).
  const kept = out.filter(({ role, name }) => role !== 'text' || !/^swap( [mg]b)*$/.test(name))
  return kept.map(({ role, name, states }) => [role, ...(name === '' ? [] : [JSON.stringify(name.toLowerCase())]), ...states].join(' '))
}

/** What is said of a part beside its name, in one order. */
const states = (given: Readonly<Record<string, string | boolean | null | undefined>>) =>
  Object.entries(given).flatMap(([name, value]) =>
    value === undefined || value === null || value === false || value === '' ? [] : [value === true ? name : `${name}=${value}`],
  )

/** A value of Chromium's, as it is said. */
const words = (value: unknown) => (typeof value === 'string' || typeof value === 'number' || typeof value === 'boolean' ? `${value}` : '')

interface Ax {
  readonly nodeId: string
  readonly ignored: boolean
  readonly role?: { readonly value?: string }
  readonly name?: { readonly value?: string }
  readonly description?: { readonly value?: string }
  readonly value?: { readonly value?: unknown }
  readonly properties?: ReadonlyArray<{ readonly name: string; readonly value: { readonly value?: unknown } }>
  readonly childIds?: ReadonlyArray<string>
}

const ofElectron = async (page: Page): Promise<ReadonlyArray<Said>> => {
  const devtools = await page.context().newCDPSession(page)
  const { nodes } = (await devtools.send('Accessibility.getFullAXTree')) as unknown as { nodes: ReadonlyArray<Ax> }
  await devtools.detach()
  const byId = new Map(nodes.map((node) => [node.nodeId, node]))
  const said: Said[] = []
  const read = (node: Ax, depth: number) => {
    const role = node.role?.value ?? 'none'
    // Still a box, which what came before it isn't around.
    if (node.ignored) said.push({ depth, role: 'none', name: '', value: '', states: [] })
    else {
      const facts = new Map((node.properties ?? []).map((one) => [one.name, one.value.value]))
      const flag = (name: string) => facts.get(name) === true || facts.get(name) === 'true'
      const toggled = facts.get('checked') ?? facts.get('pressed')
      const popup = facts.get('hasPopup')
      said.push({
        depth,
        role,
        name: node.name?.value ?? '',
        value: words(node.value?.value),
        states: states({
          on: toggled === undefined ? undefined : words(toggled),
          selected: flag('selected'),
          expanded: facts.has('expanded') ? words(facts.get('expanded')) : undefined,
          disabled: flag('disabled'),
          invalid: flag('invalid'),
          level: role === 'heading' ? words(facts.get('level')) : undefined,
          opens: popup === undefined || popup === 'false' ? undefined : popup === 'true' ? 'menu' : words(popup),
          focused: flag('focused'),
        }),
        more: states({
          modal: flag('modal'),
          required: flag('required'),
          readonly: flag('readonly'),
          live: facts.get('live') === 'off' ? undefined : words(facts.get('live')),
          described: settled(node.description?.value ?? ''),
        }),
      })
    }
    for (const child of node.childIds ?? []) {
      const next = byId.get(child)
      if (next !== undefined) read(next, depth + 1)
    }
  }
  const root = nodes[0]
  if (root !== undefined) read(root, 0)
  return said
}

interface Aloud {
  readonly depth: number
  readonly role: string
  readonly name: string | null
  readonly value: string | null
  readonly number: number | null
  readonly toggled: string | null
  readonly selected: boolean | null
  readonly expanded: boolean | null
  readonly disabled: boolean
  readonly invalid: boolean
  readonly level: number | null
  readonly popup: string | null
  readonly focused: boolean
  readonly description: string | null
  readonly modal: boolean
  readonly required: boolean
  readonly readOnly: boolean
  readonly live: string | null
}

/** The native app's driver, asked a command (native.ts). */
type Ask = (command: string) => Promise<unknown>

const ofNative = async (ask: Ask): Promise<ReadonlyArray<Said>> => {
  const { nodes } = (await ask('aloud')) as { nodes: ReadonlyArray<Aloud> }
  // The option a field's keys are on is said as what has the focus: the field has it, as in a page. A list with no field
  // open over it gives the focus to its options themselves.
  const field = (node: Aloud) => FIELDS.has(ROLES[node.role] ?? node.role.toLowerCase()) && node.expanded === true
  const chooses = nodes.some((node) => node.focused && node.role === 'ListBoxOption') && nodes.some(field)
  const focused = (node: Aloud) => (chooses ? field(node) : node.focused && node.role !== 'Window')
  return nodes.map((node) => ({
    depth: node.depth,
    role: node.role,
    name: node.name ?? (node.role === 'Label' ? node.value : null) ?? '',
    value: node.value ?? String(node.number ?? ''),
    states: states({
      on: node.toggled,
      selected: node.selected === true,
      expanded: node.expanded === null ? undefined : String(node.expanded),
      disabled: node.disabled,
      invalid: node.invalid,
      level: node.role === 'Heading' ? String(node.level) : undefined,
      opens: node.popup,
      focused: focused(node),
    }),
    more: states({
      modal: node.modal,
      required: node.required,
      readonly: node.readOnly,
      live: node.live,
      described: settled(node.description ?? ''),
    }),
  }))
}

/**
 * What a screen reader reads of a page of Electron's, a line for each thing it stops at; `whole`, with what it says
 * besides: what describes a part, that it is said as it changes, that it must be filled in.
 */
export const aloudInPage = async (page: Page, whole = false) => lines(await ofElectron(page), whole)

/** The same of the native app's window, by its driver. */
export const aloudInNative = async (ask: Ask, whole = false) => lines(await ofNative(ask), whole)
