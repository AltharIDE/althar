import { useState } from 'react'

import { Problem } from '@althar/ui/primitives'
import { BrowserPreferences } from '@althar/ui/setup'

import { useServices } from '../../../data/Services'
import { usePreferences } from '../../../shared/window/usePreferences'
import s from '../setting/Settings.module.css'
import { text } from '../setting/text'

/*
 * The pages beside conversations (ADR-100), as rows on their section's panel: where a thread's links open, how long
 * pages keep cookies, and clearing what every page kept, at once. What each does beyond its line is under its ⓘ.
 */

export function BrowserSection() {
  const { preferences, set, failed } = usePreferences()
  const pages = useServices().host.pages
  const [clearing, setClearing] = useState<'no' | 'clearing' | 'cleared'>('no')
  return (
    <>
      <BrowserPreferences
        links={preferences.browserLinks}
        onLinks={(links) => set('browserLinks', links)}
        keep={preferences.browserCookies}
        onKeep={(keep) => set('browserCookies', keep)}
        onClear={() => {
          if (pages === undefined) return
          setClearing('clearing')
          void pages.clearAll().then(
            () => setClearing('cleared'),
            () => setClearing('no'),
          )
        }}
        clearing={clearing === 'clearing'}
        cleared={clearing === 'cleared'}
      />
      {failed && <Problem className={s.failed}>{text.failed}</Problem>}
    </>
  )
}
