/*
 * The roles both sides' accessibility trees are read in: the ARIA names the conformance README lists. Chromium's
 * DevTools protocol reports ARIA names for most roles and its own for the rest (`StaticText`, `image`,
 * `MenuListOption`); GPUI reports AccessKit's `Role` (`CheckBox`, `ProgressIndicator`, `MultilineTextInput`), as its
 * Debug name or, through serde, in camel case. Each is read here into one name, so a node is the same node on both
 * sides whichever engine named it.
 */

/** The roles a meaningful node may have (README, "Roles kept"). */
export const keptRoles: ReadonlySet<string> = new Set([
  'alert',
  'alertdialog',
  'article',
  'banner',
  'button',
  'checkbox',
  'columnheader',
  'combobox',
  'complementary',
  'contentinfo',
  'dialog',
  'figure',
  'form',
  'grid',
  'gridcell',
  'group',
  'heading',
  'img',
  'link',
  'list',
  'listbox',
  'listitem',
  'log',
  'main',
  'menu',
  'menubar',
  'menuitem',
  'menuitemcheckbox',
  'menuitemradio',
  'meter',
  'navigation',
  'note',
  'option',
  'progressbar',
  'radio',
  'radiogroup',
  'region',
  'row',
  'rowheader',
  'scrollbar',
  'search',
  'searchbox',
  'separator',
  'slider',
  'spinbutton',
  'status',
  'switch',
  'tab',
  'table',
  'tablist',
  'tabpanel',
  'textbox',
  'timer',
  'toolbar',
  'tooltip',
  'tree',
  'treegrid',
  'treeitem',
])

/** Roles kept only when the node has a name: unnamed, they are wrappers, which the two engines draw differently. */
export const namedOnly: ReadonlySet<string> = new Set(['group', 'region', 'img', 'figure', 'form'])

/** Roles whose value is kept: a field's text, a range's position. Elsewhere Chromium's value is noise (a link's URL). */
export const valued: ReadonlySet<string> = new Set([
  'combobox',
  'meter',
  'progressbar',
  'scrollbar',
  'searchbox',
  'slider',
  'spinbutton',
  'textbox',
])

/** Roles that are ranges: their position is also in `props`, as valuemin, valuemax and valuenow. */
export const ranged: ReadonlySet<string> = new Set(['meter', 'progressbar', 'scrollbar', 'slider', 'spinbutton'])

/** The props a node may have (README, "Node"), only where present. */
export const props = ['current', 'haspopup', 'live', 'valuemin', 'valuemax', 'valuenow'] as const

/** The states a node may have (README, "Node"), in the order they're listed. */
export const states = [
  'checked',
  'mixed',
  'expanded',
  'collapsed',
  'selected',
  'disabled',
  'pressed',
  'focused',
  'readonly',
  'required',
  'invalid',
  'busy',
  'modal',
  'multiline',
] as const

export type State = (typeof states)[number]

/*
 * Names that aren't already ARIA's, by their letters lower-cased (so `MenuItemCheckBox`, `menuItemCheckBox` and
 * `menuitemcheckbox` are one key). An ARIA name maps to itself and needs no entry.
 */
const toAria: Readonly<Record<string, string>> = {
  // Chromium's own names
  image: 'img',
  menulistoption: 'option',
  disclosuretriangle: 'button',
  togglebutton: 'button',
  popupbutton: 'combobox',
  comboboxselect: 'combobox',
  comboboxmenubutton: 'combobox',
  textfieldwithcombobox: 'combobox',
  textfield: 'textbox',
  // AccessKit's (accesskit 0.24, `Role`)
  defaultbutton: 'button',
  radiobutton: 'radio',
  textinput: 'textbox',
  multilinetextinput: 'textbox',
  emailinput: 'textbox',
  passwordinput: 'textbox',
  phonenumberinput: 'textbox',
  urlinput: 'textbox',
  dateinput: 'textbox',
  datetimeinput: 'textbox',
  weekinput: 'textbox',
  monthinput: 'textbox',
  timeinput: 'textbox',
  searchinput: 'searchbox',
  numberinput: 'spinbutton',
  editablecombobox: 'combobox',
  listboxoption: 'option',
  progressindicator: 'progressbar',
  splitter: 'separator',
}

/** States a role says by itself on one side and by a state on the other: AccessKit has no multiline state. */
const impliedByRole: Readonly<Record<string, readonly State[]>> = {
  multilinetextinput: ['multiline'],
}

const keyOf = (role: string) => role.toLowerCase().replace(/[^a-z]/g, '')

/** A role as either engine names it, in ARIA's name; one this file doesn't know comes back lower-cased. */
export const ariaRole = (role: string): string => {
  const key = keyOf(role)
  return toAria[key] ?? key
}

/** The states a role carries in its name (AccessKit's `MultilineTextInput` is a multiline textbox). */
export const impliedStates = (role: string): readonly State[] => impliedByRole[keyOf(role)] ?? []

/** Whether a node of this role and name is one the README keeps. A separator is kept only when it can be focused. */
export const meaningful = (role: string, name: string, focusable = true): boolean =>
  keptRoles.has(role) && (!namedOnly.has(role) || name !== '') && (role !== 'separator' || focusable)
