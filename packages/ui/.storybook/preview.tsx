// oxlint-disable-next-line typescript/triple-slash-reference -- the pre-commit hook checks staged files from the root, where env.d.ts is out of view
/// <reference path="./env.d.ts" />
// The language first: a story's `?althar-locale=` puts its words in use before any story's modules load.
import './locale'
import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '../src/styles/global.css'

import type { Preview } from '@storybook/react-vite'

import { theme } from './theme'

/**
 * Blurs what has focus, and keeps a dialog it was in from taking it back before the person does anything: a dialog's
 * focus scope focuses itself again when nodes are taken out of it with nothing focused, as code taking its colours or a
 * diagram being drawn does, so whether a story rested focused would turn on which came first.
 */
const putFocusDown = () => {
  const focused = document.activeElement
  if (!(focused instanceof HTMLElement)) return
  const dialog = focused.closest<HTMLElement>('[role="dialog"], [role="alertdialog"]')
  focused.blur()
  if (dialog === null) return
  // Defined on it, not assigned: an assignment goes to the setter Storybook's user-event puts on the prototype.
  Object.defineProperty(dialog, 'focus', { configurable: true, value: () => {} })
  const acted = new AbortController()
  const free = () => {
    Reflect.deleteProperty(dialog, 'focus')
    acted.abort()
  }
  for (const event of ['pointerdown', 'keydown']) window.addEventListener(event, free, { capture: true, signal: acted.signal })
}

const preview: Preview = {
  parameters: {
    layout: 'padded',
    // In the theme's own shades, so they follow the toolbar's Light and Dark.
    backgrounds: {
      options: {
        page: { name: 'Page', value: 'var(--n-2)' },
        raised: { name: 'Raised', value: 'var(--n-1)' },
      },
    },
    a11y: { test: 'error' },
    controls: { expanded: true },
    /* Snippets show the story as written. Storybook's default prints the rendered tree instead,
       which for a States grid of whole components (a DocPanel and its document) never finishes. */
    docs: { theme, source: { type: 'code' } },
    options: {
      storySort: {
        order: [
          'Introduction',
          'Principles',
          'Foundations',
          'Primitives',
          'Chrome',
          'Thread',
          'Coordinator',
          'Board',
          'Dock',
          'Outputs',
          'Setup',
          'Composer',
          'Screens',
          ['Welcome', 'Opening', 'Start', 'NewProject', 'ProjectRules'],
          'Task',
          'Workbench',
        ],
      },
    },
  },
  // Light or dark, from the toolbar: the kit's tokens follow the root's data-theme (styles/dark.css).
  globalTypes: {
    theme: {
      description: 'Light or dark',
      toolbar: {
        title: 'Theme',
        icon: 'mirror',
        items: [
          { value: 'light', title: 'Light', icon: 'sun' },
          { value: 'dark', title: 'Dark', icon: 'moon' },
        ],
        dynamicTitle: true,
      },
    },
  },
  initialGlobals: { backgrounds: { value: 'page' }, theme: 'light' },
  /* A play drives a story the way a person would and leaves focus where it ended.
     Put it down afterwards, so the story shows at rest and not focused. */
  afterEach: () => putFocusDown(),
  decorators: [
    (Story, { globals }) => {
      document.documentElement.dataset.theme = globals.theme === 'dark' ? 'dark' : 'light'
      return (
        <div className="ch-root">
          <Story />
        </div>
      )
    },
  ],
}
export default preview
