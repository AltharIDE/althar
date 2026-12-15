import type { ComponentProps } from 'react'

import { CanvasPagePlace as KitCanvasPagePlace } from '@althar/ui/thread'

import { CanvasPage } from '../CanvasPage'

/** The kit's thread parts, as the app's canvas host takes them, with a page's place drawing the page itself. */
export * from '@althar/ui/thread'

export function CanvasPagePlace(props: ComponentProps<typeof KitCanvasPagePlace>) {
  return (
    <KitCanvasPagePlace {...props}>
      <CanvasPage canvas={props.canvas} />
      {props.children}
    </KitCanvasPagePlace>
  )
}
