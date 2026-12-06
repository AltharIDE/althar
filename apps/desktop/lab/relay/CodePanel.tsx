import { HalftoneMark, Icon } from '@althar/ui/foundations'
import { Button, CopyButton, LinkButton, Problem, Spinner } from '@althar/ui/primitives'

import { minutes, type RelayModel } from './relay'
import s from './parts.module.css'
import { words } from './words'

/* The sign-in's code, wherever the relay asks for one: the app shows it, the browser confirms it. */

/** The code as it waits, or once it ran out: in mono, to read against the browser's. */
export function CodePanel({ model, title = false }: { model: RelayModel; title?: boolean }) {
  const out = model.state.account === 'ranOut'
  return (
    <div className={s.codePanel}>
      {title && (
        <span className={s.codeHead}>
          <HalftoneMark size={16} rise={false} />
          <span>
            <span className={s.codeTitle}>{words.finish}</span> <span className={s.codeLine}>{words.finishLine}</span>
          </span>
        </span>
      )}
      <span className={s.codeRow}>
        <span className={[s.codeTile, out && s.codeOut].filter(Boolean).join(' ')}>
          <span className={s.code} aria-label={`Code ${model.code.split('').join(' ')}`}>
            {model.code}
          </span>
          {!out && <CopyButton value={model.code} ghost text={{ copy: words.copy }} />}
        </span>
        {out ? (
          <Problem
            as="span"
            size="small"
            action={
              <Button size="small" onClick={model.signIn}>
                {words.newCode}
              </Button>
            }
          >
            {words.ranOut}
          </Problem>
        ) : (
          <span className={s.codeSide}>
            <span className={s.waiting} aria-live="polite">
              <Spinner size="small" />
              <span>{words.waiting}</span>
              <span className={s.left}>{minutes(model.left)}</span>
            </span>
            <span className={s.codeWays}>
              <LinkButton onClick={() => {}}>
                <Icon name="external" size={12} /> {words.openAgain}
              </LinkButton>
              <LinkButton onClick={model.cancelSignIn}>{words.cancel}</LinkButton>
            </span>
          </span>
        )}
      </span>
    </div>
  )
}
