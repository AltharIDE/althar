import { Icon } from '@althar/ui/foundations'
import { useState } from 'react'

import { LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import { Head, Join } from './Community'
import x from './Community.module.css'
import h from './Hours.module.css'

/*
 * PROTOTYPE (heroLab): the community as twenty minutes with the two who make
 * Althar (E): the office hours as a booking card, its days to pick from and
 * a day's times, each time booked on Cal.com; the Discord beside it, for
 * the rest. The days and times are drawn, not read from the calendar.
 */

const DAYS = [
  { day: 'Mon', date: 14, times: ['15:00', '16:30'] },
  { day: 'Tue', date: 15, times: ['10:00', '10:30', '14:00', '17:00'] },
  { day: 'Wed', date: 16, times: ['11:00', '16:00', '16:30'] },
  { day: 'Thu', date: 17, times: ['09:30', '13:00', '15:30', '17:30'] },
  { day: 'Fri', date: 18, times: ['10:00', '12:00'] },
] as const

function Card() {
  const [on, setOn] = useState(1)
  return (
    <div className={h.card}>
      <div className={h.top}>
        <span className={h.faces} aria-hidden="true">
          <i style={{ background: '#3442ff' }}>B</i>
          <i style={{ background: '#e0592f' }}>N</i>
        </span>
        <div>
          <b>Office hours</b>
          <span>Balázs and Niko, who make Althar</span>
        </div>
        <span className={h.long}>
          <Icon name="clock" size={14} />
          20 min
        </span>
      </div>
      <p className={h.month}>December</p>
      <div className={h.days}>
        {DAYS.map((d, i) => (
          <button key={d.date} type="button" aria-pressed={i === on} onClick={() => setOn(i)}>
            <small>{d.day}</small>
            <b>{d.date}</b>
          </button>
        ))}
      </div>
      <div className={h.times}>
        {(DAYS[on] ?? DAYS[0]).times.map((t) => (
          <a key={t} href={LINKS.officeHours}>
            {t}
          </a>
        ))}
      </div>
      <p className={h.zone}>
        <Icon name="globe" size={13} />
        Times in London · video call
      </p>
    </div>
  )
}

export function Hours() {
  return (
    <div className={cx(x.split, h.hours)}>
      <Head
        title={
          <>
            Talk to the people <em>who make it.</em>
          </>
        }
        line="Twenty minutes on a call with Balázs and Niko. Bring your setup, a question, or whatever got in your way. For the rest, there’s the Discord."
      >
        <Join />
      </Head>
      <Card />
    </div>
  )
}
