/* @althar/ui/browser. */

/** A web page beside the conversation: the browser's bar. */
interface PagePanelText {
  /** The panel's name, for assistive technology. */
  label: string
  back: string
  forward: string
  reload: string
  stop: string
  address: string
  session: string
  viewport: string
  /** The Viewport button's name while a size is chosen: the menu's name, then the size's. */
  viewportChosen: (viewport: string, size: string) => string
  comment: string
  outside: string
  tab: string
  beside: string
  close: string
  /** The session's facts, in its popover. */
  sessionTitle: string
  sessionApart: string
  sessionKept: (keep: string) => string
  change: string
  sessionNever: string
  sessionSignIns: string
  clear: string
}

const pagePanel: PagePanelText = {
  label: 'Page',
  back: 'Back',
  forward: 'Forward',
  reload: 'Reload',
  stop: 'Stop loading',
  address: 'Address',
  session: 'Its own session',
  viewport: 'Viewport',
  viewportChosen: (viewport, size) => `${viewport}: ${size}`,
  comment: 'Comment',
  outside: 'Open in your browser',
  tab: 'Open as a tab',
  beside: 'Back beside the conversation',
  close: 'Close',
  sessionTitle: 'This task’s own session',
  sessionApart: 'Cookies and storage of its own, apart from Althar, your browser and other tasks.',
  sessionKept: (keep) => `Cookies kept ${keep}.`,
  change: 'Change',
  sessionNever: 'Never the camera, microphone, location or notifications.',
  sessionSignIns: 'Sign-ins open in your browser.',
  clear: 'Clear its cookies and storage',
}

/** The quiet line under the browser's bar. */
const pageLine = { dismiss: 'Dismiss' }

/** A comment written on an element of the page. */
interface CommentBoxText {
  /** The box's name, for assistive technology. */
  label: (element: string) => string
  placeholder: string
  add: string
  save: string
  cancel: string
  remove: string
}

const commentBox: CommentBoxText = {
  label: (element) => `Comment on ${element}`,
  placeholder: 'What should change here?',
  add: 'Comment',
  save: 'Save',
  cancel: 'Cancel',
  remove: 'Remove',
}

/** A dialog the page shows (`alert`, `confirm`, `prompt`), drawn over it by the window until it is answered. */
interface PageDialogText {
  /** The dialog's name, for assistive technology: what kind it is. */
  label: (kind: 'alert' | 'confirm' | 'prompt') => string
  ok: string
  cancel: string
}

const pageDialog: PageDialogText = {
  label: (kind) => (kind === 'alert' ? 'The page says' : kind === 'confirm' ? 'The page asks' : 'The page asks for words'),
  ok: 'OK',
  cancel: 'Cancel',
}

export const browser = { pagePanel, pageLine, commentBox, pageDialog }
