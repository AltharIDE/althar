import { Icon } from '../../src/foundations/Icon/Icon'
import { Logo } from '../../src/foundations/Logo/Logo'
import { Button } from '../../src/primitives/Button/Button'
import s from './lab.module.css'

/**
 * What the browser shows once the person has signed in there, drawn small beside the code: the cloud's own
 * confirmation page (althar.ai/device), with the same code to check. Drawn only, never pressed.
 */
export function BrowserPeek({ code, device = 'Mara’s MacBook Pro' }: { code: string; device?: string }) {
  return (
    <figure className={s.peekFigure} aria-hidden="true">
      <div className={s.peek}>
        <div className={s.peekBar}>
          <span className={s.peekDots}>
            <i />
            <i />
            <i />
          </span>
          <span className={s.peekAddress}>
            <Icon name="lock" size={10} /> althar.ai/device
          </span>
        </div>
        <div className={s.peekBody}>
          <Logo size={14} />
          <b>Sign in to Althar on {device}?</b>
          <span>Check that your app shows this code.</span>
          <span className={s.peekCode}>{code}</span>
          <Button size="small" variant="signal" tabIndex={-1}>
            Continue
          </Button>
          <span className={s.peekStop}>The code doesn’t match. Stop.</span>
        </div>
      </div>
      <figcaption className={s.peekCaption}>In your browser</figcaption>
    </figure>
  )
}
