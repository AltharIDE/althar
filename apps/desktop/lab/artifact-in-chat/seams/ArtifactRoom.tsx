import { type ComponentProps, useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'

import { ArtifactRoom as AppArtifactRoom } from '../../../src/renderer/features/canvases/ArtifactRoom'
import { nowOf, TITLE } from '../data'
import { Drawing } from '../looks/Drawing'
import { moving, useLab } from '../state'

export * from '../../../src/renderer/features/canvases/ArtifactRoom'

/*
 * The app's own room, with the lab's drawing look in its empty canvas while
 * the artifact's chat draws the first version: the room finds its pane
 * (".drawing", "Drawing the first version") and the look is drawn into it,
 * the pane's own line hidden. Everything else is the app's.
 */
export function ArtifactRoom(props: ComponentProps<typeof AppArtifactRoom>) {
  const s = useLab()
  const host = useRef<HTMLDivElement>(null)
  const [pane, setPane] = useState<HTMLElement | null>(null)
  useEffect(() => {
    const root = host.current
    if (root === null) return
    const find = () => {
      const found = root.querySelector<HTMLElement>('[aria-busy="true"][class*="ArtifactRoom"][class*="__drawing"]')
      if (found !== null) found.dataset.labDrawing = ''
      setPane((was) => (was === found ? was : found))
    }
    find()
    const watching = new MutationObserver(find)
    watching.observe(root, { childList: true, subtree: true })
    return () => watching.disconnect()
  }, [])
  return (
    <div ref={host} style={{ display: 'contents' }}>
      <AppArtifactRoom {...props} />
      {pane !== null &&
        createPortal(
          <Drawing key={`${s.look}${s.dark}${s.narrow}`} look={s.look} scale="room" still={!moving(s)} title={TITLE} now={nowOf(s).now} />,
          pane,
        )}
    </div>
  )
}
