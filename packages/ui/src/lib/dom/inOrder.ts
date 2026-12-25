import { createElement, Fragment, type ReactNode } from 'react'

/**
 * A sentence's parts as one node, for a locale's sentence that places elements: a name in bold, a link, a command.
 * React is given them one by one rather than as a list, so none needs a key; their order is the sentence's and doesn't
 * change while it is shown.
 */
export const inOrder = (parts: ReadonlyArray<ReactNode>): ReactNode => createElement(Fragment, null, ...parts)
