import { Segmented } from '@althar/ui/primitives'
import { type ReactNode, useState } from 'react'

import { SCREENS } from '../bodies/desktop/screens/list'
import { Actions } from './Actions'
import { COPY, Title } from './Title'
import light from './light.webp'
import { KM } from '../story/Altitude'
import s from './HeroC.module.css'

/*
 * PROTOTYPE (heroLab), direction C, "Desk": the headline on the left, the
 * line and the buttons on the right, on one row; under them the app's
 * window standing in Aurora, the light the app opens in (the brand pack's
 * wallpaper), as it would on your own desk. Under the window, the kit's own
 * segmented control picks which of the app's real screens it shows; nothing
 * turns by itself.
 */

const FILES = import.meta.glob<string>('../bodies/desktop/screens/*-whole-{1,2}x.webp', { eager: true, query: '?url', import: 'default' })
const file = (name: string, x: 1 | 2) => FILES[`../bodies/desktop/screens/${name}-whole-${x}x.webp`] ?? ''

/** The screens it can show, by their names in the app, each a real screenshot (the brand pack's). */
const SHOWN = [
  { value: 'project-home', label: 'Project' },
  { value: 'review-code', label: 'Review' },
  { value: 'browser', label: 'Browser' },
  { value: 'canvas', label: 'Canvas' },
  { value: 'home', label: 'Home' },
] as const
type Shown = (typeof SHOWN)[number]['value']

export function HeroC({ nav }: { nav?: ReactNode }) {
  const [on, setOn] = useState<Shown>('project-home')
  const screen = SCREENS.find((x) => x.file === on)!
  return (
    <header className={s.hero} data-km={KM.hero}>
      {nav}
      <div className={s.inner}>
        <div className={s.top}>
          <Title className={s.title} />
          <div className={s.side}>
            <p className={s.line}>{COPY.line}</p>
            <Actions className={s.actions} />
          </div>
        </div>
        <div className={s.desk} style={{ backgroundImage: `url(${light})` }}>
          <div className={s.window}>
            {SHOWN.map((x) => (
              <img
                key={x.value}
                src={file(x.value, 1)}
                srcSet={`${file(x.value, 1)} 1x, ${file(x.value, 2)} 2x`}
                alt={x.value === on ? screen.alt : ''}
                aria-hidden={x.value === on ? undefined : true}
                data-on={x.value === on || undefined}
                loading={x.value === 'project-home' ? 'eager' : 'lazy'}
              />
            ))}
          </div>
        </div>
        <div className={s.pick}>
          <div className="ch-root">
            <Segmented label="Screen" options={SHOWN} value={on} onChange={setOn} />
          </div>
          <p className={s.caption}>{screen.line}</p>
        </div>
      </div>
    </header>
  )
}
