import s from './fixtures.module.css'

/** A partner dashboard, drawn for the screenshots the agent sends. */
export function Dash({ after }: { after?: boolean }) {
  return (
    <span className={s.dash}>
      <span className={s.bar}>
        <i />
        Acme<span>Refunds</span>
      </span>
      <span className={s.body}>
        <span className={s.h}>Refunds</span>
        <span className={s.row}>
          <b>re_3Pq · order 88213</b>
          <span>€42.00</span>
          <span>just now</span>
        </span>
        <span className={s.row}>
          <b>re_3Pp · order 88207</b>
          <span>€18.50</span>
          <span>1 min ago</span>
        </span>
        {after ? (
          <span className={s.note}>
            <b>Too many refunds right now.</b> Sent again automatically in 12 s.
          </span>
        ) : (
          <span className={s.toast}>Something went wrong. Try again.</span>
        )}
      </span>
    </span>
  )
}
