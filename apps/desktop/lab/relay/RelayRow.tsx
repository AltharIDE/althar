import { HalftoneMark, Icon } from '@althar/ui/foundations'
import { Button, CopyButton, LinkButton, Problem, Spinner } from '@althar/ui/primitives'
import { SettingRow, SettingSwitch } from '@althar/ui/setup'

import { minutes, type RelayModel } from './relay'
import s from './parts.module.css'
import { words } from './words'

/*
 * The relay's one setting, wherever a direction keeps it: Reach this Mac from anywhere, on or off, and what it says
 * under its name as it stands. Signed out, one line and Sign in, and the code in its place. Turned on: connecting, then
 * on. What went wrong says what still works (its own network) and the one way on: sign in again, or a new key.
 */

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

const GLYPH = <Icon name="globe" size={15} />

/** A phone tried from away and couldn't: said once, beside the switch that would have let it. */
function Tried() {
  return (
    <span className={s.tried}>
      <Icon name="phone" size={12} />
      {words.tried}
    </span>
  )
}

/** `tried`: says a phone's try from away under it; left off where the phone's own row says it just below. */
export function RelayRow({ model, tried: sayTried = true }: { model: RelayModel; tried?: boolean }) {
  const { account, why, relay, tried } = model.state
  if (account !== 'in') {
    const waiting = account === 'code' || account === 'ranOut'
    const note = why === 'lapsed' ? words.lapsed : why === 'removed' ? words.removed : words.free
    return (
      <SettingRow
        title={words.title}
        note={note}
        glyph={GLYPH}
        className={s.relayRow}
        {...(waiting ? { under: <CodePanel model={model} title /> } : {})}
      >
        {() =>
          waiting ? null : (
            <Button size="small" icon="external" onClick={model.signIn}>
              {why === 'chose' ? words.signIn : words.signInAgain}
            </Button>
          )
        }
      </SettingRow>
    )
  }
  const note =
    relay === 'connecting' ? (
      <span className={s.connecting}>
        <Spinner size="small" />
        {words.connecting}
      </span>
    ) : (
      words.note
    )
  const under =
    relay === 'copied' ? (
      <Problem
        as="div"
        size="small"
        className={s.rowProblem}
        action={
          <Button size="small" onClick={model.newKey}>
            {words.newKey}
          </Button>
        }
      >
        {words.copied} <span className={s.safe}>{words.copiedSafe}</span>
      </Problem>
    ) : sayTried && tried && relay === 'off' ? (
      <Tried />
    ) : undefined
  return (
    <SettingSwitch
      title={words.title}
      note={note}
      glyph={GLYPH}
      checked={relay !== 'off'}
      onChange={model.setRelay}
      {...(under === undefined ? {} : { under })}
    />
  )
}
